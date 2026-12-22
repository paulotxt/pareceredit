//! ffprobe/ffmpeg sidecar processes, proxy generation and the Windows Job Object.

mod atomic;
mod decode;
mod discover;
mod encoder;
mod error;
mod ffmpeg;
mod frames;
mod platform;
mod probe;
mod proxy;
mod thumbnails;
mod tools;
mod transcode;

pub use atomic::{remove_leftover, retry_while_busy, write_atomically};
pub use decode::{
    decode_mono_f32, decode_mono_f32_filtered, decode_mono_f32_stream, StereoStream, STREAM_RATE,
};
pub use discover::{expand_media_paths, is_media_file, MediaPaths, UnreadFolder, MEDIA_EXTENSIONS};
pub use encoder::{available_h264_encoders, H264Encoder};
pub use error::{classify_stderr, FfmpegErrorKind, MediaError};
pub use ffmpeg::{capture_stdout, set_driver_cache_dir, Progress, RunningFfmpeg};
pub use frames::VideoFrames;
pub use probe::{
    classify, is_cloud_only, parse_ffprobe_json, parse_timecode_json, probe, run_ffprobe,
    start_timecode, tool_version,
};
pub use proxy::{generate_proxy, ProxyRequest, PROXY_VERSION};
pub use thumbnails::{generate_sprite, plan_sprite, SpriteLayout, THUMBNAILS_VERSION};
pub use tools::{check_tool_folder, locate_tools, ToolFolderError, ToolOrigin, ToolPaths};
pub use transcode::{
    encode_frames, encode_h264_mp4, file_colour, fit_filter, plan_frame, plan_transcode,
    segment_marks, source_colour, unmarked_matrix, EncodeSpec, Frame, GraphArgs, OverlayInput,
    PictureInput, TranscodePlan, VideoTap, WriteFrames,
};
