use std::io;

use thiserror::Error;

/// Why an FFmpeg run failed, derived from its stderr.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FfmpegErrorKind {
    InputNotFound,
    InvalidData,
    PermissionDenied,
    DiskFull,
    /// The encoder is missing from the build or its hardware is not present.
    EncoderUnavailable,
    UnsupportedCodec,
    OutOfMemory,
    Unknown,
}

#[derive(Debug, Error)]
pub enum MediaError {
    #[error("failed to start {program}: {source}")]
    Spawn { program: String, source: io::Error },
    #[error("failed to put the child process in the job object: {0}")]
    Job(io::Error),
    #[error("i/o error while talking to ffmpeg: {0}")]
    Io(#[from] io::Error),
    #[error("could not read the media description: {0}")]
    Probe(String),
    #[error("the media has no video stream")]
    NoVideo,
    #[error("no usable H.264 encoder was found on this machine")]
    NoEncoder,
    #[error("cancelled")]
    Cancelled,
    #[error("ffmpeg failed ({kind:?}, exit code {code:?}): {stderr_tail}")]
    Ffmpeg {
        kind: FfmpegErrorKind,
        code: Option<i32>,
        stderr_tail: String,
    },
}

/// Maps FFmpeg's stderr to an error kind.
///
/// The order matters: FFmpeg often prints a specific cause followed by a
/// generic line ("Error opening input", "Conversion failed"), so the specific
/// patterns are tested first.
pub fn classify_stderr(stderr: &str) -> FfmpegErrorKind {
    let text = stderr.to_ascii_lowercase();
    let has = |patterns: &[&str]| patterns.iter().any(|pattern| text.contains(pattern));

    if has(&["no space left on device"]) {
        FfmpegErrorKind::DiskFull
    } else if has(&["cannot allocate memory", "out of memory"]) {
        FfmpegErrorKind::OutOfMemory
    } else if has(&["permission denied"]) {
        FfmpegErrorKind::PermissionDenied
    } else if has(&[
        "unknown encoder",
        "encoder not found",
        "cannot load nvcuda.dll",
        "no capable devices found",
        "error while opening encoder",
        "could not open encoder",
        "error initializing an internal mfx session",
        "failed to create direct3d device",
        "amf failed",
    ]) {
        FfmpegErrorKind::EncoderUnavailable
    } else if has(&["no such file or directory"]) {
        FfmpegErrorKind::InputNotFound
    } else if has(&[
        "invalid data found when processing input",
        "moov atom not found",
    ]) {
        FfmpegErrorKind::InvalidData
    } else if has(&[
        "decoder not found",
        "unknown decoder",
        "could not find codec parameters",
    ]) {
        FfmpegErrorKind::UnsupportedCodec
    } else {
        FfmpegErrorKind::Unknown
    }
}

#[cfg(test)]
mod tests {
    use super::{classify_stderr, FfmpegErrorKind};

    #[test]
    fn classifies_known_messages() {
        let cases = [
            (
                "x.mp4: No such file or directory",
                FfmpegErrorKind::InputNotFound,
            ),
            (
                "x.mp4: Invalid data found when processing input",
                FfmpegErrorKind::InvalidData,
            ),
            (
                "out.mp4: Permission denied",
                FfmpegErrorKind::PermissionDenied,
            ),
            (
                "av_interleaved_write_frame(): No space left on device",
                FfmpegErrorKind::DiskFull,
            ),
            (
                "Unknown encoder 'h264_foo'",
                FfmpegErrorKind::EncoderUnavailable,
            ),
            (
                "[h264_nvenc @ 0] Cannot load nvcuda.dll",
                FfmpegErrorKind::EncoderUnavailable,
            ),
            (
                "Decoder not found for stream #0:0",
                FfmpegErrorKind::UnsupportedCodec,
            ),
            ("something nobody has seen before", FfmpegErrorKind::Unknown),
        ];
        for (stderr, expected) in cases {
            assert_eq!(classify_stderr(stderr), expected, "{stderr}");
        }
    }

    #[test]
    fn specific_cause_wins_over_the_generic_line() {
        let stderr = "[h264_nvenc @ 0] Cannot load nvcuda.dll\n\
                      Error while opening encoder - maybe incorrect parameters\n\
                      out.mp4: No such file or directory";
        assert_eq!(classify_stderr(stderr), FfmpegErrorKind::EncoderUnavailable);
    }
}
