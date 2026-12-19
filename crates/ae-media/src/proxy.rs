//! Editing proxy: a small, constant-frame-rate, SDR, easy-to-seek copy of a
//! source (docs/ESPECIFICACAO.md section 8).

use std::path::Path;

use ae_core::media::{MediaFlags, MediaInfo};
use ae_tasks::CancelToken;

use crate::atomic::write_atomically;
use crate::encoder::H264Encoder;
use crate::error::MediaError;
use crate::transcode::{encode_h264_mp4, plan_transcode, EncodeSpec, TranscodePlan};

/// Part of the cache key: bump when the proxy recipe changes.
pub const PROXY_VERSION: u32 = 1;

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

/// Generates the proxy described by `request`, reporting the fraction done.
/// On failure or cancellation nothing is left at `request.output` nor next to it.
pub fn generate_proxy(
    request: &ProxyRequest<'_>,
    cancel: &CancelToken,
    on_progress: impl FnMut(f32),
) -> Result<TranscodePlan, MediaError> {
    let plan = plan_transcode(request.info, request.flags, request.max_height)
        .ok_or(MediaError::NoVideo)?;
    let spec = EncodeSpec {
        ffmpeg: request.ffmpeg,
        input: request.input,
        info: request.info,
        plan: &plan,
        voice_track: request.voice_track,
        encoders: request.encoders,
        quality: 28,
        // About 2.5 Mbit/s at 720p30.
        bits_per_pixel: 0.09,
        // A keyframe every half second and no B-frames: seeks land fast,
        // which the cut preview depends on (docs/adr/0004-previa-com-pulos.md).
        gop_seconds: 0.5,
        b_frames: false,
        audio_kbps: 128,
        graph: None,
        overlay: None,
        audio_inputs: &[],
        picture_inputs: &[],
        audio_file: None,
        video_taps: &[],
        bitrate_kbps: None,
    };
    write_atomically(request.output, |part| {
        encode_h264_mp4(&spec, part, cancel, on_progress)
    })?;
    Ok(plan)
}
