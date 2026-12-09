//! ffprobe/ffmpeg sidecar processes, proxy generation and the Windows Job Object.

mod decode;
mod encoder;
mod error;
mod ffmpeg;
mod platform;
mod probe;
mod proxy;

pub use decode::decode_mono_f32;
pub use encoder::{available_h264_encoders, H264Encoder};
pub use error::{classify_stderr, FfmpegErrorKind, MediaError};
pub use ffmpeg::{Progress, RunningFfmpeg};
pub use probe::{classify, parse_ffprobe_json, probe};
pub use proxy::{generate_proxy, plan_proxy, ProxyPlan, ProxyRequest, PROXY_VERSION};
