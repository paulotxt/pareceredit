//! Decodes audio to raw PCM through FFmpeg.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;

use crate::error::{classify_stderr, MediaError};
use crate::platform;

/// Decodes one audio stream of `input` to mono `f32` samples at `sample_rate`.
///
/// This is how audio reaches the native libraries (whisper, VAD, denoiser):
/// they receive samples and never a file path, so paths with accents or
/// spaces cannot break them. The whole stream is held in memory: about
/// 230 MB per hour at 16 kHz.
pub fn decode_mono_f32(
    ffmpeg: &Path,
    input: &Path,
    audio_stream: u32,
    sample_rate: u32,
) -> Result<Vec<f32>, MediaError> {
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
        .args(["-ar", &sample_rate.to_string(), "-f", "f32le", "pipe:1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    crate::ffmpeg::hide_console_window(&mut command);

    let mut child = command.spawn().map_err(|source| MediaError::Spawn {
        program: ffmpeg.display().to_string(),
        source,
    })?;
    if let Err(error) = platform::kill_with_parent(&child) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(MediaError::Job(error));
    }
    let (Some(mut stdout), Some(mut stderr)) = (child.stdout.take(), child.stderr.take()) else {
        let _ = child.kill();
        let _ = child.wait();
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
    let mut bytes = Vec::new();
    let read = stdout.read_to_end(&mut bytes);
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
    Ok(bytes
        .chunks_exact(4)
        .map(|sample| f32::from_le_bytes([sample[0], sample[1], sample[2], sample[3]]))
        .collect())
}
