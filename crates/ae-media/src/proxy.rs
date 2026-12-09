//! Editing proxy: a small, constant-frame-rate, SDR, easy-to-seek copy of a
//! source (docs/ESPECIFICACAO.md section 8).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use ae_core::media::{MediaFlags, MediaInfo};
use ae_core::time::Rational;
use ae_tasks::CancelToken;

use crate::encoder::H264Encoder;
use crate::error::{FfmpegErrorKind, MediaError};
use crate::ffmpeg::RunningFfmpeg;

/// Part of the cache key: bump when the proxy recipe changes.
pub const PROXY_VERSION: u32 = 1;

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

/// What the proxy of one source looks like.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyPlan {
    pub width: u32,
    pub height: u32,
    pub frame_rate: Rational,
    /// Keyframe interval in frames: about half a second.
    pub gop: u32,
    pub filter: String,
}

fn as_f64(rate: Rational) -> f64 {
    rate.num() as f64 / rate.den() as f64
}

fn rational(num: i64, den: i64) -> Option<Rational> {
    Rational::new(num, den).ok()
}

/// Constant rate for the proxy: the source rate when it is constant, the
/// nearest standard rate to the average when it is variable, never above 60.
fn proxy_rate(nominal: Option<Rational>, average: Option<Rational>, vfr: bool) -> Option<Rational> {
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

/// Plans the proxy of a source, or `None` when it has no picture.
///
/// The proxy is upright (rotation applied), at most `max_height` tall, never
/// larger than the source, with even dimensions.
pub fn plan_proxy(info: &MediaInfo, flags: &MediaFlags, max_height: u32) -> Option<ProxyPlan> {
    let video = info.video.as_ref()?;
    let (display_width, display_height) = video.display_size();
    if display_width == 0 || display_height == 0 {
        return None;
    }
    let height = even(display_height.min(max_height));
    let scaled = u64::from(display_width) * u64::from(height) / u64::from(display_height);
    let width = even(u32::try_from(scaled).ok()?);
    let frame_rate = proxy_rate(video.frame_rate, video.avg_frame_rate, flags.vfr)?;
    let gop = (as_f64(frame_rate) / 2.0).round().max(1.0) as u32;

    // Scaling comes first so the costly tone mapping runs on fewer pixels.
    let mut filter = format!("scale={width}:{height}:flags=bicubic");
    if flags.hdr.is_some() {
        filter.push(',');
        filter.push_str(TONEMAP);
    }
    filter.push_str(&format!(
        ",fps={}/{},format=yuv420p,setsar=1",
        frame_rate.num(),
        frame_rate.den()
    ));
    Some(ProxyPlan {
        width,
        height,
        frame_rate,
        gop,
        filter,
    })
}

/// Everything needed to make one proxy.
#[derive(Debug, Clone, Copy)]
pub struct ProxyRequest<'a> {
    pub ffmpeg: &'a Path,
    pub input: &'a Path,
    /// Final location. Written atomically: it either holds a complete proxy
    /// or does not exist.
    pub output: &'a Path,
    pub info: &'a MediaInfo,
    pub flags: &'a MediaFlags,
    /// Which audio track goes into the proxy, counted among the audio tracks.
    pub voice_track: u32,
    /// Encoders to try, best first; see `available_h264_encoders`.
    pub encoders: &'a [H264Encoder],
    pub max_height: u32,
}

fn part_path(output: &Path) -> PathBuf {
    let mut name = output.as_os_str().to_os_string();
    name.push(".part");
    PathBuf::from(name)
}

fn encode_args(
    request: &ProxyRequest<'_>,
    plan: &ProxyPlan,
    encoder: H264Encoder,
    part: &Path,
) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec!["-y".into(), "-i".into(), request.input.into()];
    let mut push = |values: &[&str]| args.extend(values.iter().map(OsString::from));

    if let Some(video) = &request.info.video {
        push(&["-map", &format!("0:{}", video.index)]);
    }
    if let Some(audio) = request.info.audio.get(request.voice_track as usize) {
        push(&["-map", &format!("0:{}", audio.index)]);
        push(&["-c:a", "aac", "-ar", "48000", "-ac", "2", "-b:a", "128k"]);
    }
    push(&["-vf", &plan.filter, "-c:v", encoder.ffmpeg_name()]);
    // About 2.5 Mbit/s at 720p for the encoders without a quality mode.
    let bitrate_kbps = (plan.width * plan.height / 1000 * 27 / 10).clamp(400, 8000);
    let quality = encoder.quality_args(bitrate_kbps);
    push(&quality.iter().map(String::as_str).collect::<Vec<_>>());
    push(&["-bf", "0", "-g", &plan.gop.to_string()]);
    // No source metadata: the rotation is already applied to the picture.
    push(&["-map_metadata", "-1", "-map_chapters", "-1"]);
    // The index goes first so playback can start before the whole file is read.
    push(&["-movflags", "+faststart", "-f", "mp4"]);
    args.push(part.into());
    args
}

/// Generates the proxy described by `request`, reporting the fraction done.
///
/// If an encoder turns out not to work for this source, the next one in
/// `request.encoders` is tried. On failure or cancellation nothing is left
/// at `request.output` nor next to it.
pub fn generate_proxy(
    request: &ProxyRequest<'_>,
    cancel: &CancelToken,
    mut on_progress: impl FnMut(f32),
) -> Result<ProxyPlan, MediaError> {
    let plan =
        plan_proxy(request.info, request.flags, request.max_height).ok_or(MediaError::NoVideo)?;
    if let Some(parent) = request.output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let part = part_path(request.output);
    let duration = request.info.duration.0.max(1) as f32;

    let mut last_error = MediaError::NoEncoder;
    for &encoder in request.encoders {
        let args = encode_args(request, &plan, encoder, &part);
        let result = RunningFfmpeg::spawn(request.ffmpeg, args).and_then(|run| {
            run.wait(cancel, |progress| {
                on_progress((progress.out_time.0 as f32 / duration).min(1.0))
            })
        });
        match result {
            Ok(()) => {
                std::fs::rename(&part, request.output)?;
                return Ok(plan);
            }
            Err(error) => {
                let _ = std::fs::remove_file(&part);
                let try_next = matches!(
                    error,
                    MediaError::Ffmpeg {
                        kind: FfmpegErrorKind::EncoderUnavailable,
                        ..
                    }
                );
                if !try_next {
                    return Err(error);
                }
                last_error = error;
            }
        }
    }
    Err(last_error)
}

#[cfg(test)]
mod tests {
    use ae_core::media::{Hdr, VideoStream};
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
                rotation,
                dolby_vision: false,
            }),
            audio: vec![],
        }
    }

    fn plan(width: u32, height: u32, rotation: u16) -> ProxyPlan {
        plan_proxy(&info(width, height, rotation), &MediaFlags::default(), 720).unwrap()
    }

    #[test]
    fn sizes_are_upright_even_and_never_upscaled() {
        assert_eq!(
            (plan(3840, 2160, 0).width, plan(3840, 2160, 0).height),
            (1280, 720)
        );
        // A phone video: stored 1920x1080, displayed 1080x1920.
        assert_eq!(
            (plan(1920, 1080, 90).width, plan(1920, 1080, 90).height),
            (404, 720)
        );
        assert_eq!(
            (plan(640, 360, 0).width, plan(640, 360, 0).height),
            (640, 360)
        );
        assert_eq!(
            (plan(853, 481, 0).width, plan(853, 481, 0).height),
            (850, 480)
        );
    }

    #[test]
    fn constant_sources_keep_their_rate() {
        let plan = plan(1920, 1080, 0);
        assert_eq!(plan.frame_rate, Rational::new(30_000, 1_001).unwrap());
        assert_eq!(plan.gop, 15);
        assert!(plan
            .filter
            .ends_with(",fps=30000/1001,format=yuv420p,setsar=1"));
        assert!(!plan.filter.contains("tonemap"));
    }

    #[test]
    fn variable_and_very_fast_sources_get_a_standard_rate() {
        let rate = |nominal, average, vfr| proxy_rate(nominal, average, vfr).unwrap();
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
        let plan = plan_proxy(&info(3840, 2160, 0), &flags, 720).unwrap();
        let scale = plan.filter.find("scale=1280:720").unwrap();
        let tonemap = plan.filter.find("tonemap=tonemap=mobius").unwrap();
        assert!(scale < tonemap);
    }

    #[test]
    fn audio_only_sources_have_no_proxy() {
        let audio_only = MediaInfo {
            video: None,
            ..info(0, 0, 0)
        };
        assert_eq!(plan_proxy(&audio_only, &MediaFlags::default(), 720), None);
    }
}
