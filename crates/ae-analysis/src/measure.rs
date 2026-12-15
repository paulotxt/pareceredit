//! Measurements FFmpeg makes for us: loudness (`ebur128`) and scene changes
//! (`scdet`). Both filters attach their results to the frames as metadata,
//! which `metadata=mode=print:file=-` writes to stdout as `key=value` lines.

use std::ffi::OsString;
use std::path::Path;

use ae_core::time::Micros;
use ae_media::{capture_stdout, MediaError};
use ae_tasks::CancelToken;
use serde::{Deserialize, Serialize};

/// Part of the cache key: bump when the measurement changes.
pub const LOUDNESS_VERSION: u32 = 1;
/// Part of the cache key: bump when the detection changes.
pub const SCENES_VERSION: u32 = 1;

/// `scdet` score (0 to 100) above which a frame starts a new scene.
const SCENE_THRESHOLD: u32 = 10;
/// Width the picture is reduced to before comparing frames: enough for scene
/// changes and several times faster than the full picture.
const SCENE_WIDTH: u32 = 320;

/// EBU R128 loudness of a track, in thousandths of a unit so no floating
/// point value is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Loudness {
    /// Integrated loudness, in mLUFS (`-23000` is -23 LUFS). `None` when the
    /// track is silent or too short to measure.
    pub integrated_mlufs: Option<i32>,
    /// Loudness range, in mLU.
    pub range_mlu: i32,
    /// Highest true peak, in mdBTP. `None` for digital silence.
    pub true_peak_mdbtp: Option<i32>,
}

/// Decimal text to thousandths, rounded; `None` for `nan`, `inf` and junk.
fn milli(text: &str) -> Option<i32> {
    let value: f64 = text.trim().parse().ok()?;
    value.is_finite().then(|| (value * 1000.0).round() as i32)
}

/// Reads the last value `ebur128=metadata=1:peak=true` reported for each
/// measurement: they are running totals, so the last is the result.
pub fn parse_loudness(output: &str) -> Loudness {
    let last = |key: &str| {
        output
            .lines()
            .rev()
            .find_map(|line| line.trim().strip_prefix(key)?.strip_prefix('='))
    };
    // Below -70 LUFS the filter has gated everything out: there is no programme.
    let integrated_mlufs = last("lavfi.r128.I")
        .and_then(milli)
        .filter(|&value| value > -70_000);
    // The peak is linear (1.0 is full scale); zero has no level in dB.
    let true_peak_mdbtp = last("lavfi.r128.true_peak")
        .and_then(|text| text.trim().parse::<f64>().ok())
        .filter(|&peak| peak.is_finite() && peak > 0.0)
        .map(|peak| (20_000.0 * peak.log10()).round() as i32);
    Loudness {
        integrated_mlufs,
        range_mlu: last("lavfi.r128.LRA").and_then(milli).unwrap_or(0),
        true_peak_mdbtp,
    }
}

/// Measures the loudness of one audio track of `input`.
pub fn measure_loudness(
    ffmpeg: &Path,
    input: &Path,
    audio_stream: u32,
    cancel: &CancelToken,
) -> Result<Loudness, MediaError> {
    measure_loudness_between(ffmpeg, input, audio_stream, None, cancel)
}

/// Measures the loudness of one audio track of `input`, only from `start`
/// to `end` when `window` is given: the program of an export between its
/// opener and its closer.
pub fn measure_loudness_between(
    ffmpeg: &Path,
    input: &Path,
    audio_stream: u32,
    window: Option<(Micros, Micros)>,
    cancel: &CancelToken,
) -> Result<Loudness, MediaError> {
    let seconds = |time: Micros| format!("{}.{:06}", time.0 / 1_000_000, time.0 % 1_000_000);
    let trim = window
        .map(|(start, end)| {
            format!(
                "atrim=start={}:end={},asetpts=N/SR/TB,",
                seconds(start),
                seconds(end)
            )
        })
        .unwrap_or_default();
    let mut args: Vec<OsString> = vec!["-i".into(), input.into()];
    args.extend(
        [
            "-map",
            &format!("0:a:{audio_stream}"),
            "-vn",
            "-af",
            &format!("{trim}ebur128=metadata=1:peak=true,ametadata=mode=print:file=-"),
            "-f",
            "null",
            "-",
        ]
        .map(OsString::from),
    );
    let output = capture_stdout(ffmpeg, args, cancel)?;
    Ok(parse_loudness(&String::from_utf8_lossy(&output)))
}

/// Reads the times `scdet` printed, in order and without repeats.
pub fn parse_scenes(output: &str) -> Vec<Micros> {
    let mut scenes: Vec<Micros> = output
        .lines()
        .filter_map(|line| {
            line.trim()
                .strip_prefix("lavfi.scd.time=")?
                .parse::<f64>()
                .ok()
        })
        .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
        .map(|seconds| Micros((seconds * 1_000_000.0).round() as i64))
        .collect();
    scenes.sort();
    scenes.dedup();
    scenes
}

/// Finds the instants where the picture of `input` changes to another scene.
/// `input` may be the proxy: it shows the same picture and decodes faster.
pub fn detect_scenes(
    ffmpeg: &Path,
    input: &Path,
    cancel: &CancelToken,
) -> Result<Vec<Micros>, MediaError> {
    let filter = format!(
        "scale={SCENE_WIDTH}:-2,scdet=threshold={SCENE_THRESHOLD},\
         metadata=mode=print:key=lavfi.scd.time:file=-"
    );
    let mut args: Vec<OsString> = vec!["-i".into(), input.into()];
    args.extend(["-map", "0:v:0", "-an", "-vf", &filter, "-f", "null", "-"].map(OsString::from));
    let output = capture_stdout(ffmpeg, args, cancel)?;
    Ok(parse_scenes(&String::from_utf8_lossy(&output)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_report_is_the_result() {
        let output = "\
frame:0    pts:0       pts_time:0
lavfi.r128.M=-120.691
lavfi.r128.I=-70.000
lavfi.r128.LRA=0.000
lavfi.r128.true_peak=0.000
frame:442  pts:2121600 pts_time:44.2
lavfi.r128.M=-60.879
lavfi.r128.S=-25.455
lavfi.r128.I=-23.441
lavfi.r128.LRA=3.680
lavfi.r128.LRA.low=-26.660
lavfi.r128.LRA.high=-22.980
lavfi.r128.true_peaks_ch0=0.585
lavfi.r128.true_peak=0.585
";
        assert_eq!(
            parse_loudness(output),
            Loudness {
                integrated_mlufs: Some(-23_441),
                range_mlu: 3_680,
                // 20 * log10(0.585) = -4.657 dB.
                true_peak_mdbtp: Some(-4_657),
            }
        );
    }

    #[test]
    fn silence_has_no_loudness() {
        let silent = "lavfi.r128.I=-70.000\nlavfi.r128.LRA=0.000\nlavfi.r128.true_peak=0.000\n";
        assert_eq!(
            parse_loudness(silent),
            Loudness {
                integrated_mlufs: None,
                range_mlu: 0,
                true_peak_mdbtp: None,
            }
        );
        assert_eq!(parse_loudness("").integrated_mlufs, None);
        assert_eq!(parse_loudness("lavfi.r128.I=nan\n").integrated_mlufs, None);
    }

    #[test]
    fn scene_times_are_sorted_and_unique() {
        let output = "\
frame:120  pts:61440   pts_time:4
lavfi.scd.time=4
frame:60   pts:30720   pts_time:2
lavfi.scd.time=2.033333
lavfi.scd.time=2.033333
lavfi.scd.score=55.2
lavfi.scd.time=junk
";
        assert_eq!(parse_scenes(output), [Micros(2_033_333), Micros(4_000_000)]);
        assert!(parse_scenes("").is_empty());
    }
}
