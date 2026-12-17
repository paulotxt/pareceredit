//! Reads media facts with ffprobe.

use std::path::Path;
use std::process::{Command, Stdio};

use ae_core::media::{AudioStream, MediaFlags, MediaInfo, VideoStream};
use ae_core::time::{Micros, Rational};
use serde::Deserialize;

use crate::error::{classify_stderr, MediaError};
use crate::platform;

#[derive(Deserialize)]
struct RawOutput {
    #[serde(default)]
    streams: Vec<RawStream>,
    format: Option<RawFormat>,
}

#[derive(Deserialize)]
struct RawFormat {
    format_name: Option<String>,
    duration: Option<String>,
    start_time: Option<String>,
    size: Option<String>,
}

#[derive(Deserialize)]
struct RawStream {
    index: u32,
    codec_type: Option<String>,
    codec_name: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    pix_fmt: Option<String>,
    r_frame_rate: Option<String>,
    avg_frame_rate: Option<String>,
    color_transfer: Option<String>,
    color_primaries: Option<String>,
    color_space: Option<String>,
    color_range: Option<String>,
    sample_rate: Option<String>,
    channels: Option<u16>,
    /// Seconds; absent in containers that record it in a tag instead (Matroska).
    duration: Option<String>,
    #[serde(default)]
    disposition: RawDisposition,
    #[serde(default)]
    tags: RawTags,
    #[serde(default)]
    side_data_list: Vec<RawSideData>,
}

#[derive(Deserialize, Default)]
struct RawDisposition {
    #[serde(default)]
    attached_pic: u8,
}

#[derive(Deserialize, Default)]
struct RawTags {
    language: Option<String>,
    /// Length of the stream as Matroska and WebM record it: `00:01:02.500000000`.
    #[serde(rename = "DURATION")]
    duration: Option<String>,
}

#[derive(Deserialize)]
struct RawSideData {
    side_data_type: Option<String>,
    rotation: Option<f64>,
}

/// Parses a decimal number of seconds, such as `44.333333`, without going
/// through floating point.
fn parse_seconds(text: &str) -> Option<Micros> {
    let text = text.trim();
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    if whole.is_empty()
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    // Exactly six fractional digits: pad with zeros or drop the excess.
    let fraction: String = fraction.chars().chain("000000".chars()).take(6).collect();
    let micros = whole
        .parse::<i64>()
        .ok()?
        .checked_mul(1_000_000)?
        .checked_add(fraction.parse().ok()?)?;
    Some(Micros(if negative { -micros } else { micros }))
}

/// Parses `HH:MM:SS.fraction`, the form of the Matroska `DURATION` tag.
fn parse_clock(text: &str) -> Option<Micros> {
    let mut parts = text.trim().split(':');
    let (hours, minutes, seconds) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let whole = hours
        .parse::<i64>()
        .ok()?
        .checked_mul(60)?
        .checked_add(minutes.parse::<i64>().ok()?)?
        .checked_mul(60)?;
    let seconds = parse_seconds(seconds)?;
    (seconds >= Micros::ZERO)
        .then(|| whole.checked_mul(1_000_000)?.checked_add(seconds.0))
        .flatten()
        .map(Micros)
}

/// Length of a stream: the field most containers fill, or the tag of the
/// ones that do not.
fn stream_duration(raw: &RawStream) -> Option<Micros> {
    raw.duration
        .as_deref()
        .and_then(parse_seconds)
        .or_else(|| raw.tags.duration.as_deref().and_then(parse_clock))
}

/// Parses `num/den`. `0/0`, which ffprobe prints for unknown rates, gives `None`.
fn parse_rate(text: &str) -> Option<Rational> {
    let (num, den) = text.split_once('/')?;
    let rate = Rational::new(num.trim().parse().ok()?, den.trim().parse().ok()?).ok()?;
    (rate.num() > 0).then_some(rate)
}

/// Clockwise rotation in quarter turns from the display matrix angle, which
/// ffprobe reports counterclockwise and possibly negative.
fn display_rotation(side_data: &[RawSideData]) -> u16 {
    let angle = side_data
        .iter()
        .find_map(|data| data.rotation)
        .unwrap_or(0.0);
    let quarter_turns = (-angle / 90.0).round() as i64;
    (quarter_turns.rem_euclid(4) * 90) as u16
}

fn video_stream(raw: &RawStream) -> Option<VideoStream> {
    Some(VideoStream {
        index: raw.index,
        codec: raw.codec_name.clone()?,
        width: raw.width?,
        height: raw.height?,
        pix_fmt: raw.pix_fmt.clone(),
        frame_rate: raw.r_frame_rate.as_deref().and_then(parse_rate),
        avg_frame_rate: raw.avg_frame_rate.as_deref().and_then(parse_rate),
        color_transfer: raw.color_transfer.clone(),
        color_primaries: raw.color_primaries.clone(),
        color_space: raw.color_space.clone(),
        color_range: raw.color_range.clone(),
        rotation: display_rotation(&raw.side_data_list),
        dolby_vision: raw.side_data_list.iter().any(|data| {
            data.side_data_type
                .as_deref()
                .is_some_and(|kind| kind.starts_with("DOVI"))
        }),
        duration: stream_duration(raw),
    })
}

fn audio_stream(raw: &RawStream) -> Option<AudioStream> {
    Some(AudioStream {
        index: raw.index,
        codec: raw.codec_name.clone()?,
        sample_rate: raw.sample_rate.as_deref()?.parse().ok()?,
        channels: raw.channels?,
        language: raw
            .tags
            .language
            .clone()
            .filter(|language| language != "und"),
    })
}

/// Turns ffprobe's JSON (`-show_streams -show_format -of json`) into a [`MediaInfo`].
pub fn parse_ffprobe_json(json: &str) -> Result<MediaInfo, MediaError> {
    let raw: RawOutput =
        serde_json::from_str(json).map_err(|error| MediaError::Probe(error.to_string()))?;
    let format = raw
        .format
        .ok_or_else(|| MediaError::Probe("no format section".into()))?;
    let is = |stream: &RawStream, kind: &str| stream.codec_type.as_deref() == Some(kind);

    // Cover art is reported as a video stream; it is not the picture.
    let video = raw
        .streams
        .iter()
        .filter(|stream| is(stream, "video") && stream.disposition.attached_pic == 0)
        .find_map(video_stream);
    let audio: Vec<AudioStream> = raw
        .streams
        .iter()
        .filter(|stream| is(stream, "audio"))
        .filter_map(audio_stream)
        .collect();
    if video.is_none() && audio.is_empty() {
        return Err(MediaError::Probe("no video or audio stream".into()));
    }

    Ok(MediaInfo {
        container: format.format_name.unwrap_or_default(),
        duration: format
            .duration
            .as_deref()
            .and_then(parse_seconds)
            .unwrap_or(Micros::ZERO),
        start_time: format
            .start_time
            .as_deref()
            .and_then(parse_seconds)
            .unwrap_or(Micros::ZERO),
        size_bytes: format.size.and_then(|size| size.parse().ok()).unwrap_or(0),
        video,
        audio,
    })
}

/// Runs ffprobe on `input`.
pub fn probe(ffprobe: &Path, input: &Path) -> Result<MediaInfo, MediaError> {
    let json = run_ffprobe(
        ffprobe,
        &[
            "-v",
            "error",
            "-show_streams",
            "-show_format",
            "-of",
            "json",
        ],
        input,
    )?;
    parse_ffprobe_json(&json)
}

/// The start timecode of `input` (`01:00:00:00`, or `01:00:00;00` when it
/// is drop frame), from the `timecode` tag of the container or of a stream;
/// `None` when the file has none. Editors match a clip by it, so an
/// interchange file that ignores it points at the wrong frames (ADR 0022,
/// item 5).
pub fn start_timecode(ffprobe: &Path, input: &Path) -> Result<Option<String>, MediaError> {
    let json = run_ffprobe(
        ffprobe,
        &[
            "-v",
            "error",
            "-show_entries",
            "format_tags=timecode:stream_tags=timecode",
            "-of",
            "json",
        ],
        input,
    )?;
    parse_timecode_json(&json)
}

/// The timecode in ffprobe's JSON for [`start_timecode`]: the container's
/// first, then the first stream that has one.
pub fn parse_timecode_json(json: &str) -> Result<Option<String>, MediaError> {
    #[derive(Deserialize)]
    struct Tags {
        timecode: Option<String>,
    }
    #[derive(Deserialize)]
    struct Tagged {
        #[serde(default)]
        tags: Option<Tags>,
    }
    #[derive(Deserialize)]
    struct Output {
        #[serde(default)]
        format: Option<Tagged>,
        #[serde(default)]
        streams: Vec<Tagged>,
    }
    let output: Output =
        serde_json::from_str(json).map_err(|error| MediaError::Probe(error.to_string()))?;
    let timecode = output
        .format
        .into_iter()
        .chain(output.streams)
        .find_map(|tagged| tagged.tags.and_then(|tags| tags.timecode))
        .map(|timecode| timecode.trim().to_owned())
        .filter(|timecode| !timecode.is_empty());
    Ok(timecode)
}

/// Runs ffprobe with `args` on `input` and returns what it prints. The
/// child is held in the job of the app, like every other.
pub fn run_ffprobe(ffprobe: &Path, args: &[&str], input: &Path) -> Result<String, MediaError> {
    let mut command = Command::new(ffprobe);
    command
        .args(args)
        .arg(input)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    crate::ffmpeg::prepare_child(&mut command);
    let mut child = command.spawn().map_err(|source| MediaError::Spawn {
        program: ffprobe.display().to_string(),
        source,
    })?;
    // ffprobe ends by itself in well under a second. The tree is held until
    // it has: dropping it ends whatever is left in it.
    let tree = match platform::kill_with_parent(&child) {
        Ok(tree) => tree,
        Err(error) => {
            // An unsupervised child could outlive the app: do not let it run.
            let _ = child.kill();
            let _ = child.wait();
            return Err(MediaError::Job(error));
        }
    };
    let output = child.wait_with_output();
    drop(tree);
    let output = output?;
    if !output.status.success() {
        let stderr_tail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(MediaError::Ffmpeg {
            kind: classify_stderr(&stderr_tail),
            code: output.status.code(),
            stderr_tail,
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Every flag of a media file: the ones derived from its streams plus where
/// the file is stored.
pub fn classify(info: &MediaInfo, path: &Path) -> MediaFlags {
    let storage = platform::storage_state(path);
    MediaFlags {
        in_onedrive: storage.in_onedrive,
        cloud_only: storage.cloud_only,
        ..info.stream_flags()
    }
}

/// True when the content of `path` is only in the cloud, so that reading it
/// (even probing it) would download the whole file.
pub fn is_cloud_only(path: &Path) -> bool {
    platform::storage_state(path).cloud_only
}

/// First line a program prints when run with `args`: how a tool reports its
/// version. `None` when the program cannot be run.
pub fn tool_version(program: &Path, args: &[&str]) -> Option<String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    crate::ffmpeg::prepare_child(&mut command);
    let mut child = command.spawn().ok()?;
    let tree = match platform::kill_with_parent(&child) {
        Ok(tree) => tree,
        Err(error) => {
            // An unsupervised child could outlive the app: do not let it run.
            let _ = child.kill();
            let _ = child.wait();
            tracing::warn!(%error, program = %program.display(), "could not supervise a version check");
            return None;
        }
    };
    let output = child.wait_with_output();
    drop(tree);
    let output = output.ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_owned)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_start_timecode_comes_from_the_container_then_a_stream() {
        let both = r#"{"format":{"tags":{"timecode":"01:00:00:00"}},
            "streams":[{"tags":{"timecode":"02:00:00:00"}}]}"#;
        assert_eq!(
            parse_timecode_json(both).unwrap().as_deref(),
            Some("01:00:00:00")
        );
        let stream = r#"{"format":{},"streams":[{},{"tags":{"timecode":"00:59:58;02"}}]}"#;
        assert_eq!(
            parse_timecode_json(stream).unwrap().as_deref(),
            Some("00:59:58;02")
        );
        let none = r#"{"format":{"tags":{}},"streams":[{}]}"#;
        assert_eq!(parse_timecode_json(none).unwrap(), None);
        assert!(parse_timecode_json("not json").is_err());
    }

    #[test]
    fn parses_seconds_exactly() {
        assert_eq!(parse_seconds("44.333333"), Some(Micros(44_333_333)));
        assert_eq!(parse_seconds("0.000000"), Some(Micros::ZERO));
        assert_eq!(parse_seconds("7"), Some(Micros(7_000_000)));
        assert_eq!(parse_seconds("1.5"), Some(Micros(1_500_000)));
        assert_eq!(parse_seconds("-0.023220"), Some(Micros(-23_220)));
        assert_eq!(parse_seconds("1.23456789"), Some(Micros(1_234_567)));
        assert_eq!(parse_seconds("N/A"), None);
        assert_eq!(parse_seconds(""), None);
    }

    #[test]
    fn parses_the_matroska_duration_tag() {
        assert_eq!(parse_clock("00:00:03.000000000"), Some(Micros(3_000_000)));
        assert_eq!(
            parse_clock("01:02:03.500000000"),
            Some(Micros(3_723_500_000))
        );
        assert_eq!(parse_clock("00:00:44.341"), Some(Micros(44_341_000)));
        assert_eq!(parse_clock("3.5"), None);
        assert_eq!(parse_clock("00:00:-1.0"), None);
        assert_eq!(parse_clock("1:2:3:4"), None);
        assert_eq!(parse_clock(""), None);
    }

    #[test]
    fn the_stream_duration_comes_from_the_field_or_from_the_tag() {
        let stream = |fields: &str| -> RawStream {
            serde_json::from_str(&format!("{{\"index\": 0, {fields}}}")).unwrap()
        };
        assert_eq!(
            stream_duration(&stream(r#""duration": "44.333333""#)),
            Some(Micros(44_333_333))
        );
        assert_eq!(
            stream_duration(&stream(r#""tags": {"DURATION": "00:00:03.000000000"}"#)),
            Some(Micros(3_000_000))
        );
        // The field wins when both are there.
        assert_eq!(
            stream_duration(&stream(
                r#""duration": "2.5", "tags": {"DURATION": "00:00:09.000000000"}"#
            )),
            Some(Micros(2_500_000))
        );
        assert_eq!(stream_duration(&stream(r#""codec_name": "h264""#)), None);
    }

    #[test]
    fn unknown_rates_are_none() {
        assert_eq!(parse_rate("0/0"), None);
        assert_eq!(parse_rate("30000/1001"), Rational::new(30_000, 1_001).ok());
    }

    #[test]
    fn rotation_is_clockwise_quarter_turns() {
        let with = |rotation| {
            vec![RawSideData {
                side_data_type: None,
                rotation: Some(rotation),
            }]
        };
        assert_eq!(display_rotation(&[]), 0);
        assert_eq!(display_rotation(&with(-90.0)), 90);
        assert_eq!(display_rotation(&with(90.0)), 270);
        assert_eq!(display_rotation(&with(180.0)), 180);
        assert_eq!(display_rotation(&with(-180.0)), 180);
    }

    #[test]
    fn parses_a_typical_phone_file() {
        let json = r#"{
          "streams": [
            {"index": 0, "codec_type": "video", "codec_name": "hevc", "width": 3840, "height": 2160,
             "pix_fmt": "yuv420p10le", "r_frame_rate": "30/1", "avg_frame_rate": "30/1",
             "color_transfer": "arib-std-b67", "color_primaries": "bt2020",
             "side_data_list": [{"side_data_type": "DOVI configuration record"},
                                {"side_data_type": "Display Matrix", "rotation": -90}]},
            {"index": 1, "codec_type": "audio", "codec_name": "aac", "sample_rate": "44100",
             "channels": 2, "tags": {"language": "und"}},
            {"index": 2, "codec_type": "video", "codec_name": "mjpeg", "width": 160, "height": 120,
             "disposition": {"attached_pic": 1}},
            {"index": 3, "codec_type": "data", "codec_name": "bin_data"}
          ],
          "format": {"format_name": "mov,mp4,m4a,3gp,3g2,mj2", "duration": "12.500000",
                     "start_time": "0.000000", "size": "1048576"}
        }"#;
        let info = parse_ffprobe_json(json).unwrap();
        let video = info.video.as_ref().unwrap();
        assert_eq!((video.index, video.codec.as_str()), (0, "hevc"));
        assert_eq!(video.rotation, 90);
        assert!(video.dolby_vision);
        assert_eq!(info.audio.len(), 1);
        assert_eq!(info.audio[0].language, None);
        assert_eq!(info.duration, Micros(12_500_000));
        assert_eq!(info.size_bytes, 1_048_576);
    }

    #[test]
    fn rejects_output_without_media() {
        assert!(matches!(
            parse_ffprobe_json("not json"),
            Err(MediaError::Probe(_))
        ));
        let empty = r#"{"streams": [], "format": {"format_name": "tty"}}"#;
        assert!(matches!(
            parse_ffprobe_json(empty),
            Err(MediaError::Probe(_))
        ));
    }
}
