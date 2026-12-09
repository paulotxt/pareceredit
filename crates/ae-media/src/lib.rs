//! ffprobe/ffmpeg sidecar processes, proxy generation and the Windows Job Object.

mod decode;
mod error;
mod ffmpeg;
mod platform;
mod probe;

pub use decode::decode_mono_f32;
pub use error::{classify_stderr, FfmpegErrorKind, MediaError};
pub use ffmpeg::{Progress, RunningFfmpeg};
pub use probe::{classify, parse_ffprobe_json, probe};
