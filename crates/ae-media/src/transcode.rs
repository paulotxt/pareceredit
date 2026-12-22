//! Re-encoding a source to H.264 + AAC in MP4: shared by the proxy and the export.

use std::ffi::OsString;
use std::io::Write;
use std::path::Path;
use std::process::ChildStdin;

use ae_core::media::{MediaFlags, MediaInfo, VideoStream};
use ae_core::time::{Micros, Rational};
use ae_tasks::CancelToken;

use crate::encoder::H264Encoder;
use crate::error::{FfmpegErrorKind, MediaError};
use crate::ffmpeg::RunningFfmpeg;

/// HDR (HLG or PQ) to SDR BT.709. Reference white (203 nits, BT.2408) maps to
/// SDR white, and `mobius` leaves everything below 70% untouched and rolls
/// off the highlights above it. Measured on the HLG fixture: mean luminance
/// 3% under the SDR reference, against 19% under with `hable`.
const TONEMAP: &str = "zscale=t=linear:npl=203,format=gbrpf32le,zscale=p=bt709,\
    tonemap=tonemap=mobius:param=0.7:desat=0,zscale=t=bt709:m=bt709:r=tv";

/// Constant frame rates a variable-rate source is snapped to.
const STANDARD_RATES: [(i64, i64); 8] = [
    (24_000, 1_001),
    (24, 1),
    (25, 1),
    (30_000, 1_001),
    (30, 1),
    (50, 1),
    (60_000, 1_001),
    (60, 1),
];

/// Picture of a re-encoded source: upright, SDR, constant frame rate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscodePlan {
    pub width: u32,
    pub height: u32,
    pub frame_rate: Rational,
    /// FFmpeg video filter chain that produces it.
    pub filter: String,
}

impl TranscodePlan {
    /// Number of frames in `seconds`, at least one.
    pub fn frames_in(&self, seconds: f64) -> u32 {
        (as_f64(self.frame_rate) * seconds).round().max(1.0) as u32
    }
}

fn as_f64(rate: Rational) -> f64 {
    rate.num() as f64 / rate.den() as f64
}

fn rational(num: i64, den: i64) -> Option<Rational> {
    Rational::new(num, den).ok()
}

/// Constant rate for the output: the source rate when it is constant, the
/// nearest standard rate to the average when it is variable, never above 60.
fn constant_rate(
    nominal: Option<Rational>,
    average: Option<Rational>,
    vfr: bool,
) -> Option<Rational> {
    let source = if vfr {
        average.or(nominal)
    } else {
        nominal.or(average)
    };
    let source = source.or(rational(30, 1))?;
    if !vfr && as_f64(source) <= 60.0 {
        return Some(source);
    }
    let target = as_f64(source).min(60.0);
    STANDARD_RATES
        .iter()
        .filter_map(|&(num, den)| rational(num, den))
        .min_by(|a, b| {
            (as_f64(*a) - target)
                .abs()
                .total_cmp(&(as_f64(*b) - target).abs())
        })
}

fn even(value: u32) -> u32 {
    (value.max(2) / 2) * 2
}

/// The size of the output picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frame {
    /// The source shape, at most this tall, never enlarged.
    MaxHeight(u32),
    /// The source shape, with its shorter side at most this long, never
    /// enlarged: "1080p" for landscape and portrait sources alike.
    MaxShortSide(u32),
    /// Exactly this size: the picture is scaled to cover it and the middle
    /// is kept (vertical video from a landscape source, for example).
    Fill { width: u32, height: u32 },
    /// Exactly this size, the proportions not kept: the reframing scales
    /// the whole picture so that its window has the size of the output,
    /// then crops the window (ADR 0020, item 16).
    Stretch { width: u32, height: u32 },
}

/// Plans the re-encode of a source, or `None` when it has no picture.
///
/// The output is upright (rotation applied), at most `max_height` tall, never
/// larger than the source, with even dimensions.
pub fn plan_transcode(
    info: &MediaInfo,
    flags: &MediaFlags,
    max_height: u32,
) -> Option<TranscodePlan> {
    plan_frame(info, flags, Frame::MaxHeight(max_height), None)
}

/// Like [`plan_transcode`], for any [`Frame`], and at `frame_rate` when one
/// is given instead of the source's.
pub fn plan_frame(
    info: &MediaInfo,
    flags: &MediaFlags,
    frame: Frame,
    frame_rate: Option<Rational>,
) -> Option<TranscodePlan> {
    let video = info.video.as_ref()?;
    let (display_width, display_height) = video.display_size();
    if display_width == 0 || display_height == 0 {
        return None;
    }
    let scale_to_height = |height: u32| -> Option<(u32, u32)> {
        let height = even(height);
        let scaled = u64::from(display_width) * u64::from(height) / u64::from(display_height);
        Some((even(u32::try_from(scaled).ok()?), height))
    };
    let scale_to_width = |width: u32| -> Option<(u32, u32)> {
        let width = even(width);
        let scaled = u64::from(display_height) * u64::from(width) / u64::from(display_width);
        Some((width, even(u32::try_from(scaled).ok()?)))
    };
    let (width, height, mut filter) = match frame {
        Frame::MaxHeight(max_height) => {
            let (width, height) = scale_to_height(display_height.min(max_height))?;
            (
                width,
                height,
                format!("scale={width}:{height}:flags=bicubic"),
            )
        }
        Frame::MaxShortSide(side) => {
            let (width, height) = if display_width >= display_height {
                scale_to_height(display_height.min(side))?
            } else {
                scale_to_width(display_width.min(side))?
            };
            (
                width,
                height,
                format!("scale={width}:{height}:flags=bicubic"),
            )
        }
        Frame::Fill { width, height } => {
            let (width, height) = (even(width), even(height));
            if width == 0 || height == 0 {
                return None;
            }
            (
                width,
                height,
                format!(
                    "scale={width}:{height}:force_original_aspect_ratio=increase:flags=bicubic,\
                     crop={width}:{height}"
                ),
            )
        }
        Frame::Stretch { width, height } => {
            let (width, height) = (even(width), even(height));
            if width == 0 || height == 0 {
                return None;
            }
            (
                width,
                height,
                format!("scale={width}:{height}:flags=bicubic"),
            )
        }
    };
    let frame_rate = match frame_rate {
        Some(rate) if rate.num() > 0 && rate.den() > 0 => rate,
        Some(_) => return None,
        None => constant_rate(video.frame_rate, video.avg_frame_rate, flags.vfr)?,
    };

    // Scaling comes first so the costly tone mapping runs on fewer pixels.
    if flags.hdr.is_some() {
        filter.push(',');
        filter.push_str(TONEMAP);
    }
    filter.push_str(&format!(
        ",fps={}/{},format=yuv420p,setsar=1",
        frame_rate.num(),
        frame_rate.den()
    ));
    Some(TranscodePlan {
        width,
        height,
        frame_rate,
        filter,
    })
}

/// One H.264 + AAC encode.
#[derive(Debug, Clone, Copy)]
pub struct EncodeSpec<'a> {
    pub ffmpeg: &'a Path,
    pub input: &'a Path,
    pub info: &'a MediaInfo,
    pub plan: &'a TranscodePlan,
    /// Which audio track to keep, counted among the audio tracks.
    pub voice_track: u32,
    /// Encoders to try, best first; see `available_h264_encoders`.
    pub encoders: &'a [H264Encoder],
    /// Constant quality level (lower is better), like x264's CRF.
    pub quality: u8,
    /// Bits per pixel per frame for the encoders without a quality mode.
    pub bits_per_pixel: f32,
    /// A fixed bitrate, in kbit/s, instead of the constant quality.
    pub bitrate_kbps: Option<u32>,
    /// Keyframe interval in seconds.
    pub gop_seconds: f64,
    pub b_frames: bool,
    pub audio_kbps: u32,
    /// A filter graph that replaces the plain "one picture, one sound" path:
    /// how edits (cuts, gains) reach the encoder.
    pub graph: Option<GraphArgs<'a>>,
    /// Raw frames for the graph to lay over the picture (input `1:v`).
    pub overlay: Option<OverlayInput<'a>>,
    /// Files the graph takes sound from, read in order after the source and
    /// the overlay: from input 1, or 2 when there is an overlay (the
    /// prepared voice, the effects bus).
    pub audio_inputs: &'a [&'a Path],
    /// Files the graph lays over the picture (B-roll, logo), read in order
    /// after the sound files.
    pub picture_inputs: &'a [PictureInput<'a>],
    /// Where the sound of the graph goes instead of the MP4: a WAV of 32-bit
    /// float samples at 48 kHz in stereo, for a segment of a sequence whose
    /// sound is finished after the join (ADR 0025, item 15). The MP4 then
    /// has only the picture.
    pub audio_file: Option<&'a Path>,
    /// Pads of the graph written whole and without loss (FFV1 in Matroska)
    /// to their own files, beside the MP4: the handles of a transition,
    /// mixed afterwards (ADR 0030, item 8).
    pub video_taps: &'a [VideoTap<'a>],
}

/// A pad of the graph and the file it is written to; see
/// [`EncodeSpec::video_taps`].
#[derive(Debug, Clone, Copy)]
pub struct VideoTap<'a> {
    pub label: &'a str,
    pub output: &'a Path,
}

/// Brings a picture to exactly `width` x `height` without cutting it: scaled
/// to fit, centred, with black bars on the sides left over (a segment of a
/// sequence, ADR 0025, item 14).
pub fn fit_filter(width: u32, height: u32) -> String {
    format!(
        "scale={width}:{height}:force_original_aspect_ratio=decrease:force_divisible_by=2:flags=bicubic,\
         pad={width}:{height}:(ow-iw)/2:(oh-ih)/2:color=black,setsar=1,format=yuv420p"
    )
}

/// The colour description of a segment of a sequence: that of its source
/// (`unknown` where the source says nothing), or BT.709 at the limited
/// range for an HDR source, which the export maps there. The join by copy
/// needs the same description in every segment, as the encoders write it
/// in the SPS: the colour chain marked its pixels BT.709, and a clip with
/// colour did not join a clip of the same unmarked source without (S14-A3).
/// The colour chain keeps the matrix and the range of the source, so the
/// description of the source is the one of its pixels.
pub fn segment_marks(video: &VideoStream, hdr: bool) -> String {
    let mark = |value: Option<&str>| -> String {
        match value {
            _ if hdr => "bt709".into(),
            Some(value) if !value.is_empty() && value != "unknown" && value != "reserved" => {
                value.into()
            }
            _ => "unknown".into(),
        }
    };
    let range = match video.color_range.as_deref() {
        _ if hdr => "tv",
        Some("pc" | "jpeg") => "pc",
        Some("tv" | "mpeg") => "tv",
        _ => "unknown",
    };
    format!(
        "setparams=range={range}:colorspace={}:color_primaries={}:color_trc={}",
        mark(video.color_space.as_deref()),
        mark(video.color_primaries.as_deref()),
        mark(video.color_transfer.as_deref()),
    )
}

/// From this many coded lines on, the webview reads a picture without a
/// matrix as BT.709; under it, as BT.601 (measured in Edge, ADR 0032).
pub const UNMARKED_BT709_LINES: u32 = 720;

/// The matrix and the range of the pixels of the source `video`, by the
/// names of the `scale` filter: what the preview shows it with. The preview
/// plays the proxy, whose height is the shown height of the source capped
/// at 720 lines, so an unmarked matrix follows the shown height (ADR 0032,
/// item 1). An HDR source is mapped to BT.709 by the export.
pub fn source_colour(video: &VideoStream, hdr: bool) -> (&'static str, &'static str) {
    if hdr {
        return ("bt709", "tv");
    }
    picture_colour(video, video.display_size().1)
}

/// The matrix and the range of the pixels of a video the preview plays as
/// it is (a video overlay): an unmarked matrix follows its coded height,
/// as the webview reads it (ADR 0032, item 1).
pub fn file_colour(video: &VideoStream) -> (&'static str, &'static str) {
    picture_colour(video, video.height)
}

/// The matrix and the range of `video` when the picture played is `lines`
/// high: its own marks, and the webview's reading where it has none
/// (BT.601 under [`UNMARKED_BT709_LINES`], BT.709 from there; the limited
/// range).
fn picture_colour(video: &VideoStream, lines: u32) -> (&'static str, &'static str) {
    let matrix = match video.color_space.as_deref() {
        Some("smpte170m" | "bt470bg") => "bt601",
        Some("bt2020nc" | "bt2020c") => "bt2020",
        Some("fcc") => "fcc",
        Some("smpte240m") => "smpte240m",
        Some("bt709") => "bt709",
        _ => unmarked_matrix(lines),
    };
    let range = match video.color_range.as_deref() {
        Some("pc" | "jpeg") => "pc",
        _ => "tv",
    };
    (matrix, range)
}

/// How the webview reads the matrix of a picture `lines` high that does
/// not say it.
pub fn unmarked_matrix(lines: u32) -> &'static str {
    if lines < UNMARKED_BT709_LINES {
        "bt601"
    } else {
        "bt709"
    }
}

/// A file read by the graph for its picture, with the options that go
/// before its `-i`: where to start, how long, whether a still picture
/// repeats.
#[derive(Debug, Clone)]
pub struct PictureInput<'a> {
    pub path: &'a Path,
    pub options: Vec<String>,
}

/// Writes every frame of an overlay, in order, as raw RGBA. Called once per
/// encoder attempt, on its own thread.
pub type WriteFrames<'a> = dyn Fn(&mut dyn Write) -> std::io::Result<()> + Sync + 'a;

/// Raw RGBA frames sent to FFmpeg through its standard input: the subtitles
/// burnt into the picture. The graph lays them over the video with
/// `overlay`.
#[derive(Clone, Copy)]
pub struct OverlayInput<'a> {
    pub width: u32,
    pub height: u32,
    pub frame_rate: Rational,
    pub write: &'a WriteFrames<'a>,
}

impl std::fmt::Debug for OverlayInput<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("OverlayInput")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("frame_rate", &self.frame_rate)
            .finish_non_exhaustive()
    }
}

/// A filter graph stored in a file, and what comes out of it.
#[derive(Debug, Clone, Copy)]
pub struct GraphArgs<'a> {
    /// The graph is always read from a file: a long one does not fit on the
    /// command line.
    pub file: &'a Path,
    /// Label of the pad that carries the finished picture.
    pub video_label: &'a str,
    /// Label of the pad that carries the finished sound, if there is sound.
    pub audio_label: Option<&'a str>,
    /// Length of what the graph produces, for the progress report.
    pub output_duration: Micros,
}

fn encode_args(spec: &EncodeSpec<'_>, encoder: H264Encoder, output: &Path) -> Vec<OsString> {
    let plan = spec.plan;
    let mut args: Vec<OsString> = vec!["-y".into(), "-i".into(), spec.input.into()];
    let mut push = |values: &[&str]| args.extend(values.iter().map(OsString::from));
    if let Some(overlay) = &spec.overlay {
        push(&["-f", "rawvideo", "-pix_fmt", "rgba"]);
        push(&[
            "-video_size",
            &format!("{}x{}", overlay.width, overlay.height),
        ]);
        let rate = overlay.frame_rate;
        push(&["-framerate", &format!("{}/{}", rate.num(), rate.den())]);
        push(&["-i", "pipe:0"]);
    }
    for audio_input in spec.audio_inputs {
        args.push("-i".into());
        args.push(audio_input.into());
    }
    for picture in spec.picture_inputs {
        args.extend(picture.options.iter().map(OsString::from));
        args.push("-i".into());
        args.push(picture.path.into());
    }
    let mut push = |values: &[&str]| args.extend(values.iter().map(OsString::from));

    let audio_codec = [
        "-c:a".to_owned(),
        "aac".to_owned(),
        "-ar".to_owned(),
        "48000".to_owned(),
        "-ac".to_owned(),
        "2".to_owned(),
        "-b:a".to_owned(),
        format!("{}k", spec.audio_kbps),
    ];
    let audio_codec: Vec<&str> = audio_codec.iter().map(String::as_str).collect();
    match &spec.graph {
        Some(graph) => {
            push(&["-/filter_complex"]);
            args.push(graph.file.into());
            let mut push = |values: &[&str]| args.extend(values.iter().map(OsString::from));
            push(&["-map", &format!("[{}]", graph.video_label)]);
            if let (Some(label), None) = (graph.audio_label, spec.audio_file) {
                push(&["-map", &format!("[{label}]")]);
                push(&audio_codec);
            }
            push(&["-c:v", encoder.ffmpeg_name()]);
        }
        None => {
            if let Some(video) = &spec.info.video {
                push(&["-map", &format!("0:{}", video.index)]);
            }
            if let Some(audio) = spec.info.audio.get(spec.voice_track as usize) {
                push(&["-map", &format!("0:{}", audio.index)]);
                push(&audio_codec);
            }
            push(&["-vf", &plan.filter, "-c:v", encoder.ffmpeg_name()]);
        }
    }
    let mut push = |values: &[&str]| args.extend(values.iter().map(OsString::from));
    let pixels_per_second =
        f64::from(plan.width) * f64::from(plan.height) * as_f64(plan.frame_rate);
    let bitrate_kbps = (pixels_per_second * f64::from(spec.bits_per_pixel) / 1000.0) as u32;
    let quality = match spec.bitrate_kbps {
        Some(kbps) => encoder.bitrate_args(kbps),
        None => encoder.quality_args(spec.quality, bitrate_kbps.clamp(300, 60_000)),
    };
    push(&quality.iter().map(String::as_str).collect::<Vec<_>>());
    push(&["-g", &plan.frames_in(spec.gop_seconds).to_string()]);
    if !spec.b_frames {
        push(&["-bf", "0"]);
    }
    // No source metadata: the rotation is already applied to the picture.
    push(&["-map_metadata", "-1", "-map_chapters", "-1"]);
    // The index goes first so playback can start before the whole file is read.
    push(&["-movflags", "+faststart", "-f", "mp4"]);
    args.push(output.into());
    // The sound as a second output of the same run.
    if let (Some(graph), Some(file)) = (&spec.graph, spec.audio_file) {
        if let Some(label) = graph.audio_label {
            let mut push = |values: &[&str]| args.extend(values.iter().map(OsString::from));
            push(&["-map", &format!("[{label}]")]);
            push(&["-c:a", "pcm_f32le", "-ar", "48000", "-ac", "2", "-f", "wav"]);
            args.push(file.into());
        }
    }
    if spec.graph.is_some() {
        for tap in spec.video_taps {
            let mut push = |values: &[&str]| args.extend(values.iter().map(OsString::from));
            push(&["-map", &format!("[{}]", tap.label)]);
            push(&["-c:v", "ffv1", "-level", "3", "-g", "1", "-f", "matroska"]);
            args.push(tap.output.into());
        }
    }
    args
}

/// Encodes to `output`, reporting the fraction done, and returns the encoder
/// that did it. If an encoder turns out not to work for this source, the
/// next one in `spec.encoders` is tried.
///
/// `output` may be left incomplete on failure: wrap the call in
/// `write_atomically`.
pub fn encode_h264_mp4(
    spec: &EncodeSpec<'_>,
    output: &Path,
    cancel: &CancelToken,
    mut on_progress: impl FnMut(f32),
) -> Result<H264Encoder, MediaError> {
    let duration = spec
        .graph
        .map_or(spec.info.duration, |graph| graph.output_duration)
        .0
        .max(1) as f32;
    let mut last_error = MediaError::NoEncoder;
    for &encoder in spec.encoders {
        let args = encode_args(spec, encoder, output);
        let mut report = |progress: crate::Progress| {
            on_progress((progress.out_time.0 as f32 / duration).min(1.0));
        };
        let result = match spec.overlay {
            None => RunningFfmpeg::spawn(spec.ffmpeg, args)
                .and_then(|run| run.wait(cancel, &mut report)),
            Some(overlay) => {
                RunningFfmpeg::spawn_with_input(spec.ffmpeg, args).and_then(|(run, stdin)| {
                    run_with_frames(run, stdin, overlay.write, cancel, &mut report)
                })
            }
        };
        match result {
            Ok(()) => return Ok(encoder),
            Err(MediaError::Ffmpeg {
                kind: FfmpegErrorKind::EncoderUnavailable,
                code,
                stderr_tail,
            }) => {
                last_error = MediaError::Ffmpeg {
                    kind: FfmpegErrorKind::EncoderUnavailable,
                    code,
                    stderr_tail,
                };
            }
            Err(error) => return Err(error),
        }
    }
    Err(last_error)
}

/// Waits for `run` while another thread writes the overlay frames to
/// `stdin`.
///
/// When FFmpeg fails or is cancelled, the writer meets a broken pipe: that
/// is a consequence, and the FFmpeg error is the one returned. When FFmpeg
/// succeeds, a broken pipe only means it had read every frame it needed and
/// closed its input; any other write error fails the encode.
fn run_with_frames(
    run: RunningFfmpeg,
    mut stdin: ChildStdin,
    write: &WriteFrames<'_>,
    cancel: &CancelToken,
    report: &mut impl FnMut(crate::Progress),
) -> Result<(), MediaError> {
    std::thread::scope(|scope| {
        let writer = scope.spawn(move || {
            let written = write(&mut stdin);
            drop(stdin);
            written
        });
        let waited = run.wait(cancel, report);
        let written = writer.join();
        match (waited, written) {
            (Err(error), _) => Err(error),
            (Ok(()), Ok(Ok(()))) => Ok(()),
            (Ok(()), Ok(Err(error))) if error.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
            (Ok(()), Ok(Err(error))) => Err(MediaError::Io(error)),
            (Ok(()), Err(_)) => Err(MediaError::Io(std::io::Error::other(
                "the overlay frames could not be produced",
            ))),
        }
    })
}

/// Runs FFmpeg with `args`, which read frames from `pipe:0`, while `write`
/// produces them on another thread: a video made only of frames drawn
/// here, such as the subtitles with alpha (ADR 0022, item 8).
pub fn encode_frames(
    ffmpeg: &Path,
    args: Vec<OsString>,
    write: &WriteFrames<'_>,
    cancel: &CancelToken,
    mut report: impl FnMut(crate::Progress),
) -> Result<(), MediaError> {
    let (run, stdin) = RunningFfmpeg::spawn_with_input(ffmpeg, args)?;
    run_with_frames(run, stdin, write, cancel, &mut report)
}

#[cfg(test)]
mod tests {
    use ae_core::media::Hdr;

    #[test]
    fn a_segment_keeps_the_colour_description_of_its_source() {
        let mut video = VideoStream {
            index: 0,
            codec: "h264".into(),
            width: 640,
            height: 480,
            pix_fmt: None,
            frame_rate: None,
            avg_frame_rate: None,
            color_transfer: None,
            color_primaries: None,
            color_space: None,
            color_range: None,
            rotation: 0,
            dolby_vision: false,
            duration: None,
        };
        let unknown =
            "setparams=range=unknown:colorspace=unknown:color_primaries=unknown:color_trc=unknown";
        assert_eq!(segment_marks(&video, false), unknown);
        let bt709 = "setparams=range=tv:colorspace=bt709:color_primaries=bt709:color_trc=bt709";
        // HDR is mapped to BT.709 by the export.
        assert_eq!(segment_marks(&video, true), bt709);
        video.color_space = Some("smpte170m".into());
        video.color_primaries = Some("smpte170m".into());
        video.color_transfer = Some("bt709".into());
        video.color_range = Some("pc".into());
        assert_eq!(
            segment_marks(&video, false),
            "setparams=range=pc:colorspace=smpte170m:color_primaries=smpte170m:color_trc=bt709"
        );
        // Unmarked: read as the webview reads it, by the height (ADR 0032,
        // item 1). The source follows its shown height, a file played as it
        // is its coded height.
        video.color_space = None;
        video.color_range = None;
        assert_eq!(source_colour(&video, false), ("bt601", "tv"));
        assert_eq!(file_colour(&video), ("bt601", "tv"));
        video.height = 720;
        video.width = 1280;
        assert_eq!(source_colour(&video, false), ("bt709", "tv"));
        assert_eq!(file_colour(&video), ("bt709", "tv"));
        // Shown 544 lines high, coded 1280 wide and 544 high.
        video.height = 544;
        video.rotation = 90;
        assert_eq!(source_colour(&video, false), ("bt709", "tv"));
        assert_eq!(file_colour(&video), ("bt601", "tv"));
        video.rotation = 0;
        // A marked matrix is kept at any height; HDR is mapped to BT.709.
        video.color_space = Some("bt709".into());
        assert_eq!(source_colour(&video, false), ("bt709", "tv"));
        video.color_space = Some("bt470bg".into());
        video.color_range = Some("jpeg".into());
        assert_eq!(source_colour(&video, false), ("bt601", "pc"));
        assert_eq!(source_colour(&video, true), ("bt709", "tv"));
    }
    use ae_core::time::Micros;

    use super::*;

    fn info(width: u32, height: u32, rotation: u16) -> MediaInfo {
        MediaInfo {
            container: "mov,mp4".into(),
            duration: Micros::from_secs(10),
            start_time: Micros::ZERO,
            size_bytes: 1,
            video: Some(VideoStream {
                index: 0,
                codec: "h264".into(),
                width,
                height,
                pix_fmt: None,
                frame_rate: rational(30_000, 1_001),
                avg_frame_rate: rational(30_000, 1_001),
                color_transfer: None,
                color_primaries: None,
                color_space: None,
                color_range: None,
                rotation,
                dolby_vision: false,
                duration: None,
            }),
            audio: vec![],
        }
    }

    fn size(width: u32, height: u32, rotation: u16, max_height: u32) -> (u32, u32) {
        let plan = plan_transcode(
            &info(width, height, rotation),
            &MediaFlags::default(),
            max_height,
        )
        .unwrap();
        (plan.width, plan.height)
    }

    #[test]
    fn sizes_are_upright_even_and_never_upscaled() {
        assert_eq!(size(3840, 2160, 0, 720), (1280, 720));
        // A phone video: stored 1920x1080, displayed 1080x1920.
        assert_eq!(size(1920, 1080, 90, 720), (404, 720));
        assert_eq!(size(640, 360, 0, 720), (640, 360));
        assert_eq!(size(853, 481, 0, 720), (850, 480));
        // No limit: the display size, made even.
        assert_eq!(size(1920, 1080, 270, u32::MAX), (1080, 1920));
    }

    #[test]
    fn constant_sources_keep_their_rate() {
        let plan = plan_transcode(&info(1920, 1080, 0), &MediaFlags::default(), 720).unwrap();
        assert_eq!(plan.frame_rate, Rational::new(30_000, 1_001).unwrap());
        assert_eq!(plan.frames_in(0.5), 15);
        assert_eq!(plan.frames_in(0.0), 1);
        assert!(plan
            .filter
            .ends_with(",fps=30000/1001,format=yuv420p,setsar=1"));
        assert!(!plan.filter.contains("tonemap"));
    }

    #[test]
    fn variable_and_very_fast_sources_get_a_standard_rate() {
        let rate = |nominal, average, vfr| constant_rate(nominal, average, vfr).unwrap();
        // The VFR fixture: nominal 30, average 24.02.
        assert_eq!(
            rate(rational(30, 1), rational(10_640, 443), true),
            rational(24, 1).unwrap()
        );
        // Phone VFR with a meaningless nominal rate.
        assert_eq!(
            rate(rational(90_000, 1), rational(2_995, 100), true),
            rational(30_000, 1_001).unwrap()
        );
        assert_eq!(
            rate(rational(240, 1), rational(240, 1), false),
            rational(60, 1).unwrap()
        );
        assert_eq!(rate(None, None, false), rational(30, 1).unwrap());
    }

    #[test]
    fn hdr_sources_are_tone_mapped_after_scaling() {
        let flags = MediaFlags {
            hdr: Some(Hdr::Hlg),
            ..MediaFlags::default()
        };
        let plan = plan_transcode(&info(3840, 2160, 0), &flags, 720).unwrap();
        let scale = plan.filter.find("scale=1280:720").unwrap();
        let tonemap = plan.filter.find("tonemap=tonemap=mobius").unwrap();
        assert!(scale < tonemap);
    }

    #[test]
    fn audio_only_sources_have_no_plan() {
        let audio_only = MediaInfo {
            video: None,
            ..info(0, 0, 0)
        };
        assert_eq!(
            plan_transcode(&audio_only, &MediaFlags::default(), 720),
            None
        );
    }
}
