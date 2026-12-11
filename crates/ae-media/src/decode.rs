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

/// A stretch of the first audio stream of a file, decoded by FFmpeg to
/// interleaved stereo `f32` at 48 kHz and read as it is needed: the music of
/// an export (ADR 0019, item 5). Only the bytes of one read are in memory.
///
/// The file goes to FFmpeg as an argument, never to a C library. Dropping
/// the stream kills FFmpeg; [`StereoStream::finish`] waits for it and
/// reports its errors.
pub struct StereoStream {
    child: std::process::Child,
    tree: platform::ProcessTree,
    stdout: std::process::ChildStdout,
    errors: Option<thread::JoinHandle<String>>,
    /// Bytes of a frame split between two reads.
    pending: Vec<u8>,
    done: bool,
}

/// Sample rate of [`StereoStream`].
pub const STREAM_RATE: u32 = 48_000;

impl StereoStream {
    /// Starts decoding `input` from `start_us` for `length_us`.
    pub fn open(
        ffmpeg: &Path,
        input: &Path,
        start_us: i64,
        length_us: i64,
    ) -> Result<Self, MediaError> {
        let seconds = |us: i64| format!("{:.6}", us.max(0) as f64 / 1e6);
        let mut command = Command::new(ffmpeg);
        command
            .args(["-hide_banner", "-nostdin", "-nostats", "-loglevel", "error"])
            .args(["-ss", &seconds(start_us), "-t", &seconds(length_us), "-i"])
            .arg(input)
            .args(["-map", "0:a:0", "-vn", "-ac", "2"])
            .args([
                "-af",
                &format!("aresample={STREAM_RATE}:async=1:first_pts=0"),
            ])
            .args(["-ar", &STREAM_RATE.to_string(), "-f", "f32le", "pipe:1"])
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
        let (Some(stdout), Some(mut stderr)) = (child.stdout.take(), child.stderr.take()) else {
            tree.kill(&mut child);
            return Err(MediaError::Io(std::io::Error::other(
                "ffmpeg pipes are missing",
            )));
        };
        let errors = thread::spawn(move || {
            let mut text = String::new();
            let _ = stderr.read_to_string(&mut text);
            text
        });
        Ok(Self {
            child,
            tree,
            stdout,
            errors: Some(errors),
            pending: Vec::with_capacity(8),
            done: false,
        })
    }

    /// Fills `out` (interleaved left and right) from the start with the next
    /// frames and returns how many frames it wrote: fewer than fit only at
    /// the end of the stream.
    pub fn read_frames(&mut self, out: &mut [f32]) -> Result<usize, MediaError> {
        let wanted = out.len() / 2;
        let mut bytes = vec![0u8; wanted * 8];
        let mut filled = self.pending.len();
        bytes[..filled].copy_from_slice(&self.pending);
        self.pending.clear();
        while filled < bytes.len() && !self.done {
            match self.stdout.read(&mut bytes[filled..]) {
                Ok(0) => self.done = true,
                Ok(count) => filled += count,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error.into()),
            }
        }
        let frames = filled / 8;
        self.pending.extend_from_slice(&bytes[frames * 8..filled]);
        for (slot, sample) in out.iter_mut().zip(bytes[..frames * 8].chunks_exact(4)) {
            *slot = f32::from_le_bytes([sample[0], sample[1], sample[2], sample[3]]);
        }
        Ok(frames)
    }

    /// Waits for FFmpeg to end and reports a failure. Reading stops here:
    /// what was not read is thrown away.
    pub fn finish(mut self) -> Result<(), MediaError> {
        if !self.done {
            // The caller had enough: nothing is wrong with the file.
            self.tree.kill(&mut self.child);
            return Ok(());
        }
        let status = self.child.wait()?;
        let text = self
            .errors
            .take()
            .and_then(|errors| errors.join().ok())
            .unwrap_or_default();
        if status.success() {
            Ok(())
        } else {
            Err(MediaError::Ffmpeg {
                kind: classify_stderr(&text),
                code: status.code(),
                stderr_tail: text,
            })
        }
    }
}

impl Drop for StereoStream {
    fn drop(&mut self) {
        // Already reaped after `finish`: this only ends one still running.
        if self.child.try_wait().ok().flatten().is_none() {
            self.tree.kill(&mut self.child);
        }
    }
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
