//! Decodes audio to raw PCM through FFmpeg.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;

use ae_tasks::CancelToken;

use crate::error::{classify_stderr, MediaError};
use crate::platform;

/// Bytes read from FFmpeg at a time: a quarter of a second at 16 kHz.
const CHUNK_BYTES: usize = 16 * 1024;

/// Decodes one audio stream of `input` to mono `f32` samples at
/// `sample_rate`, handing them to `on_samples` in order as they arrive.
///
/// This is how audio reaches the analyses and the native libraries (whisper,
/// VAD, denoiser): they receive samples and never a file path, so paths with
/// accents or spaces cannot break them. Nothing is held in memory here.
/// Returns [`MediaError::Cancelled`] soon after `cancel` is set.
///
/// Sample `n` is the sound at `n / sample_rate` seconds of the file, whatever
/// the time of the first sample of the stream: a stream that starts late is
/// padded with silence and one that starts before zero is trimmed. What is
/// found in the samples can then be placed on the picture, in the player
/// and in the export, which all count time from the start of the file.
pub fn decode_mono_f32_stream(
    ffmpeg: &Path,
    input: &Path,
    audio_stream: u32,
    sample_rate: u32,
    cancel: &CancelToken,
    on_samples: impl FnMut(&[f32]),
) -> Result<(), MediaError> {
    decode_mono_f32_filtered(
        ffmpeg,
        input,
        audio_stream,
        sample_rate,
        "",
        cancel,
        on_samples,
    )
}

/// Like [`decode_mono_f32_stream`], with `filters` (a comma-separated FFmpeg
/// chain, may be empty) applied to the mono sound at `sample_rate`, after
/// its start has been placed at zero: `highpass=f=80`, for example.
pub fn decode_mono_f32_filtered(
    ffmpeg: &Path,
    input: &Path,
    audio_stream: u32,
    sample_rate: u32,
    filters: &str,
    cancel: &CancelToken,
    mut on_samples: impl FnMut(&[f32]),
) -> Result<(), MediaError> {
    let filters = if filters.is_empty() {
        String::new()
    } else {
        format!(",{filters}")
    };
    let mut command = Command::new(ffmpeg);
    command
        .args([
            "-hide_banner",
            "-nostdin",
            "-nostats",
            "-loglevel",
            "error",
            "-i",
        ])
        .arg(input)
        .args(["-map", &format!("0:a:{audio_stream}"), "-vn", "-ac", "1"])
        // `async=1` corrects only the start of the stream, without ever
        // stretching the sound.
        .args([
            "-af",
            &format!("aresample={sample_rate}:async=1:first_pts=0{filters}"),
        ])
        .args(["-ar", &sample_rate.to_string(), "-f", "f32le", "pipe:1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    crate::ffmpeg::prepare_child(&mut command);

    let mut child = command.spawn().map_err(|source| MediaError::Spawn {
        program: ffmpeg.display().to_string(),
        source,
    })?;
    let tree = match platform::kill_with_parent(&child) {
        Ok(tree) => tree,
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(MediaError::Job(error));
        }
    };
    let (Some(mut stdout), Some(mut stderr)) = (child.stdout.take(), child.stderr.take()) else {
        tree.kill(&mut child);
        return Err(MediaError::Io(std::io::Error::other(
            "ffmpeg pipes are missing",
        )));
    };

    // Drained on its own thread so a chatty stderr cannot block FFmpeg.
    let errors = thread::spawn(move || {
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text);
        text
    });

    let mut buffer = vec![0u8; CHUNK_BYTES];
    let mut samples = Vec::with_capacity(CHUNK_BYTES / 4);
    // Bytes of a sample split between two reads.
    let mut pending = 0;
    let read = loop {
        if cancel.is_cancelled() {
            tree.kill(&mut child);
            let _ = errors.join();
            return Err(MediaError::Cancelled);
        }
        match stdout.read(&mut buffer[pending..]) {
            Ok(0) => break Ok(()),
            Ok(count) => {
                let available = pending + count;
                let whole = available - available % 4;
                samples.clear();
                samples.extend(buffer[..whole].chunks_exact(4).map(|sample| {
                    f32::from_le_bytes([sample[0], sample[1], sample[2], sample[3]])
                }));
                on_samples(&samples);
                buffer.copy_within(whole..available, 0);
                pending = available - whole;
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => break Err(error),
        }
    };
    let status = child.wait()?;
    let stderr_text = errors.join().unwrap_or_default();
    read?;

    if !status.success() {
        return Err(MediaError::Ffmpeg {
            kind: classify_stderr(&stderr_text),
            code: status.code(),
            stderr_tail: stderr_text,
        });
    }
    Ok(())
}

/// Decodes one audio stream of `input` to mono `f32` samples at `sample_rate`,
/// all in memory: about 230 MB per hour at 16 kHz. Prefer
/// [`decode_mono_f32_stream`] when the samples can be used as they come.
pub fn decode_mono_f32(
    ffmpeg: &Path,
    input: &Path,
    audio_stream: u32,
    sample_rate: u32,
) -> Result<Vec<f32>, MediaError> {
    let mut samples = Vec::new();
    decode_mono_f32_stream(
        ffmpeg,
        input,
        audio_stream,
        sample_rate,
        &CancelToken::new(),
        |chunk| samples.extend_from_slice(chunk),
    )?;
    Ok(samples)
}
