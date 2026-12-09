//! Checks an exported file before success is announced
//! (docs/ESPECIFICACAO.md section 9.7).

use std::ffi::OsString;
use std::path::Path;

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
    pub duration: Micros,
    pub has_audio: bool,
}

fn invalid(message: String) -> ExportError {
    ExportError::Validation(message)
}

/// Duration of one frame, rounded up.
fn frame_duration(rate: Rational) -> Micros {
    let micros = (i128::from(rate.den()) * 1_000_000 + i128::from(rate.num()) - 1)
        / i128::from(rate.num().max(1));
    Micros(i64::try_from(micros).unwrap_or(i64::MAX))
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
    let difference = (info.duration - expected.duration).0.abs();
    if difference > tolerance.0 {
        return Err(invalid(format!(
            "the duration is {} us, expected {} us (tolerance {} us)",
            info.duration.0, expected.duration.0, tolerance.0
        )));
    }

    for percent in DECODE_POINTS {
        decode_frame_at(ffmpeg, file, Micros(info.duration.0 / 100 * percent))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
