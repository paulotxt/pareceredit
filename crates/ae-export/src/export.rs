//! Export of a source without edits. The edits of later sprints enter the
//! same path through the render graph.

use std::path::{Path, PathBuf};

use ae_core::media::{MediaFlags, MediaInfo};
use ae_core::time::{Micros, Rational};
use ae_media::{
    encode_h264_mp4, plan_transcode, write_atomically, EncodeSpec, H264Encoder, MediaError,
};
use ae_tasks::CancelToken;
use thiserror::Error;

use crate::validate::{validate_export, ExpectedOutput};

#[derive(Debug, Error)]
pub enum ExportError {
    #[error(transparent)]
    Media(#[from] MediaError),
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("the destination is the source file itself")]
    WouldOverwriteSource,
    #[error("the exported file failed validation: {0}")]
    Validation(String),
}

#[derive(Debug, Clone, Copy)]
pub struct ExportRequest<'a> {
    pub ffmpeg: &'a Path,
    pub ffprobe: &'a Path,
    pub input: &'a Path,
    /// Written atomically, and only if the result passes validation.
    pub output: &'a Path,
    pub info: &'a MediaInfo,
    pub flags: &'a MediaFlags,
    /// Which audio track to export, counted among the audio tracks.
    pub voice_track: u32,
    /// Encoders to try, best first.
    pub encoders: &'a [H264Encoder],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExportReport {
    pub width: u32,
    pub height: u32,
    pub frame_rate: Rational,
    pub duration: Micros,
    pub encoder: H264Encoder,
}

/// Full path of a file that may not exist yet, with its folder resolved.
fn resolved(path: &Path) -> std::io::Result<PathBuf> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    let parent = std::fs::canonicalize(parent.unwrap_or(Path::new(".")))?;
    Ok(parent.join(path.file_name().unwrap_or_default()))
}

/// True when both paths name the same file, even if only one of them exists
/// yet. Windows paths ignore case.
pub fn is_same_file(a: &Path, b: &Path) -> std::io::Result<bool> {
    let (a, b) = (resolved(a)?, resolved(b)?);
    if cfg!(windows) {
        Ok(a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase())
    } else {
        Ok(a == b)
    }
}

/// Exports the source at its own size as H.264 + AAC, upright, SDR and with a
/// constant frame rate, and validates the result before putting it in place.
///
/// A source is never overwritten, and a file that fails validation never
/// reaches `request.output`.
pub fn export_unedited(
    request: &ExportRequest<'_>,
    cancel: &CancelToken,
    on_progress: impl FnMut(f32),
) -> Result<ExportReport, ExportError> {
    if let Some(parent) = request.output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if is_same_file(request.input, request.output)? {
        return Err(ExportError::WouldOverwriteSource);
    }
    let plan = plan_transcode(request.info, request.flags, u32::MAX).ok_or(MediaError::NoVideo)?;
    let has_audio = request
        .info
        .audio
        .get(request.voice_track as usize)
        .is_some();
    let spec = EncodeSpec {
        ffmpeg: request.ffmpeg,
        input: request.input,
        info: request.info,
        plan: &plan,
        voice_track: request.voice_track,
        encoders: request.encoders,
        quality: 20,
        // About 9 Mbit/s at 1080p30.
        bits_per_pixel: 0.145,
        gop_seconds: 2.0,
        b_frames: true,
        audio_kbps: 192,
    };
    let expected = ExpectedOutput {
        width: plan.width,
        height: plan.height,
        frame_rate: plan.frame_rate,
        duration: request.info.duration,
        video_duration: request.info.video.as_ref().and_then(|video| video.duration),
        has_audio,
    };
    let encoder = write_atomically(request.output, |part| -> Result<H264Encoder, ExportError> {
        let encoder = encode_h264_mp4(&spec, part, cancel, on_progress)?;
        validate_export(request.ffmpeg, request.ffprobe, part, &expected)?;
        Ok(encoder)
    })?;
    Ok(ExportReport {
        width: plan.width,
        height: plan.height,
        frame_rate: plan.frame_rate,
        duration: request.info.duration,
        encoder,
    })
}
