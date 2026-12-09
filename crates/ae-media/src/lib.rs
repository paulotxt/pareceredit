//! ffprobe/ffmpeg sidecar processes, proxy generation and the Windows Job Object.

mod error;
mod ffmpeg;
mod platform;

pub use error::{classify_stderr, FfmpegErrorKind, MediaError};
pub use ffmpeg::{Progress, RunningFfmpeg};
