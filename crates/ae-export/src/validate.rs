//! Checks an exported file before success is announced
//! (docs/ESPECIFICACAO.md section 9.7).

use std::ffi::OsString;
use std::path::Path;

use ae_analysis::measure_loudness_between;
use ae_core::time::{Micros, Rational};
use ae_media::{probe, RunningFfmpeg};
use ae_tasks::CancelToken;

use crate::export::ExportError;

/// Points of the file, as fractions of its duration, that must decode.
const DECODE_POINTS: [i64; 5] = [5, 25, 50, 75, 95];

/// What a correct export looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExpectedOutput {
    pub width: u32,
    pub height: u32,
    pub frame_rate: Rational,
    /// Length of the whole file: that of its longest stream.
    pub duration: Micros,
    /// Length of the picture alone, when the source records it. Without this
    /// a video cut short would hide behind an audio track of the right length.
    pub video_duration: Option<Micros>,
    pub has_audio: bool,
    /// Loudness the sound must have, when the export normalised it.
    pub loudness: Option<ExpectedLoudness>,
}

/// Loudness targets of a normalised export, in thousandths so the type
/// stays exact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExpectedLoudness {
    /// Integrated loudness, in mLUFS.
    pub integrated_mlufs: i32,
    /// Highest true peak allowed, in mdBTP.
    pub max_true_peak_mdbtp: i32,
    /// Where the normalised program is, when an opener or a closer keeps
    /// its own level around it (ADR 0022, item 18); the whole file without.
    pub window: Option<(Micros, Micros)>,
}

/// How far the integrated loudness may be from the target, in mLU
/// (section 9.7: within 0.5 LU).
pub const LOUDNESS_TOLERANCE_MLU: i32 = 500;

fn invalid(message: String) -> ExportError {
    ExportError::Validation(message)
}

/// Duration of one frame, rounded up.
fn frame_duration(rate: Rational) -> Micros {
    let micros = (i128::from(rate.den()) * 1_000_000 + i128::from(rate.num()) - 1)
        / i128::from(rate.num().max(1));
    Micros(i64::try_from(micros).unwrap_or(i64::MAX))
}

/// Fails unless `found` is within `tolerance` of `expected`.
fn check_duration(
    what: &str,
    found: Micros,
    expected: Micros,
    tolerance: Micros,
) -> Result<(), ExportError> {
    if (found - expected).0.abs() > tolerance.0 {
        return Err(invalid(format!(
            "the {what} is {} us, expected {} us (tolerance {} us)",
            found.0, expected.0, tolerance.0
        )));
    }
    Ok(())
}

/// Decodes one frame at `at` and fails unless a frame really came out.
fn decode_frame_at(ffmpeg: &Path, file: &Path, at: Micros) -> Result<(), ExportError> {
    let seconds = format!("{}.{:06}", at.0 / 1_000_000, at.0 % 1_000_000);
    let mut args: Vec<OsString> = vec!["-ss".into(), seconds.clone().into(), "-i".into()];
    args.push(file.into());
    args.extend(["-map", "0:v:0", "-frames:v", "1", "-f", "null", "-"].map(OsString::from));
    let mut frames = 0;
    RunningFfmpeg::spawn(ffmpeg, args)?
        .wait(&CancelToken::new(), |progress| frames = progress.frame)
        .map_err(|error| invalid(format!("the frame at {seconds} s does not decode: {error}")))?;
    if frames == 0 {
        return Err(invalid(format!("there is no frame at {seconds} s")));
    }
    Ok(())
}

/// Confirms that `file` has the expected streams, size, frame rate and
/// duration (within one frame), and that five points spread over it decode.
pub fn validate_export(
    ffmpeg: &Path,
    ffprobe: &Path,
    file: &Path,
    expected: &ExpectedOutput,
) -> Result<(), ExportError> {
    let info = probe(ffprobe, file)?;

    let video = info
        .video
        .as_ref()
        .ok_or_else(|| invalid("there is no video stream".into()))?;
    if video.codec != "h264" {
        return Err(invalid(format!(
            "the video codec is {}, expected h264",
            video.codec
        )));
    }
    if (video.width, video.height) != (expected.width, expected.height) || video.rotation != 0 {
        return Err(invalid(format!(
            "the picture is {}x{} rotated {}, expected {}x{} upright",
            video.width, video.height, video.rotation, expected.width, expected.height
        )));
    }
    if video.frame_rate != Some(expected.frame_rate) {
        return Err(invalid(format!(
            "the frame rate is {:?}, expected {:?}",
            video.frame_rate, expected.frame_rate
        )));
    }
    if (info.audio.len() == 1) != expected.has_audio || info.audio.len() > 1 {
        return Err(invalid(format!(
            "there are {} audio streams",
            info.audio.len()
        )));
    }

    let tolerance = frame_duration(expected.frame_rate);
    check_duration("duration", info.duration, expected.duration, tolerance)?;
    if let Some(expected_video) = expected.video_duration {
        // MP4 always records the length of each stream.
        let found = video
            .duration
            .ok_or_else(|| invalid("the video stream has no duration".into()))?;
        check_duration("video duration", found, expected_video, tolerance)?;
    }

    for percent in DECODE_POINTS {
        decode_frame_at(ffmpeg, file, Micros(info.duration.0 / 100 * percent))?;
    }
    if let Some(target) = expected.loudness {
        check_loudness(ffmpeg, file, target)?;
    }
    Ok(())
}

/// Measures the sound of `file` as a player would hear it, after the AAC
/// decoder, and checks it against `target`.
fn check_loudness(ffmpeg: &Path, file: &Path, target: ExpectedLoudness) -> Result<(), ExportError> {
    let found = measure_loudness_between(ffmpeg, file, 0, target.window, &CancelToken::new())?;
    let integrated = found
        .integrated_mlufs
        .ok_or_else(|| invalid("the sound is too quiet to measure its loudness".into()))?;
    if (integrated - target.integrated_mlufs).abs() > LOUDNESS_TOLERANCE_MLU {
        return Err(invalid(format!(
            "the loudness is {:.1} LUFS, expected {:.1} LUFS (tolerance 0.5 LU)",
            f64::from(integrated) / 1000.0,
            f64::from(target.integrated_mlufs) / 1000.0
        )));
    }
    if let Some(peak) = found.true_peak_mdbtp {
        if peak > target.max_true_peak_mdbtp {
            return Err(invalid(format!(
                "the true peak is {:.1} dBTP, above the limit of {:.1} dBTP",
                f64::from(peak) / 1000.0,
                f64::from(target.max_true_peak_mdbtp) / 1000.0
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_duration_may_differ_by_one_frame_at_most() {
        let frame = Micros(33_334);
        let expected = Micros(10_000_000);
        assert!(check_duration("duration", Micros(10_033_334), expected, frame).is_ok());
        assert!(check_duration("duration", Micros(9_966_666), expected, frame).is_ok());
        let error = check_duration("video duration", Micros(9_900_000), expected, frame)
            .unwrap_err()
            .to_string();
        assert!(error.contains("video duration is 9900000 us"), "{error}");
    }

    #[test]
    fn one_frame_is_rounded_up() {
        assert_eq!(
            frame_duration(Rational::new(30, 1).unwrap()),
            Micros(33_334)
        );
        assert_eq!(
            frame_duration(Rational::new(25, 1).unwrap()),
            Micros(40_000)
        );
        assert_eq!(
            frame_duration(Rational::new(30_000, 1_001).unwrap()),
            Micros(33_367)
        );
    }
}
