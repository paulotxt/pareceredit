//! Decodes pictures to raw RGB through FFmpeg, one frame at a time.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;

use crate::error::{classify_stderr, MediaError};
use crate::platform;

/// The frames of the first video stream of a file, as FFmpeg decodes them:
/// turned the way the file is shown (FFmpeg applies the rotation), scaled to
/// a size the caller chooses, 8-bit RGB with the rows top to bottom. This is
/// how pictures reach the face detector (ADR 0020, item 3): it receives
/// pixels and never a file path.
///
/// Frame `n` is the `n`-th frame of the stream: nothing is dropped or
/// repeated, so the index matches the frames of the proxy, which is CFR.
/// Only one frame is in memory. Dropping the reader kills FFmpeg;
/// [`VideoFrames::finish`] waits for it and reports its errors.
pub struct VideoFrames {
    child: std::process::Child,
    tree: platform::ProcessTree,
    stdout: std::process::ChildStdout,
    errors: Option<thread::JoinHandle<String>>,
    frame_bytes: usize,
    done: bool,
}

impl VideoFrames {
    /// Starts decoding `input` at `width` × `height` pixels.
    pub fn open(ffmpeg: &Path, input: &Path, width: u32, height: u32) -> Result<Self, MediaError> {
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
            .args(["-map", "0:v:0", "-an", "-sn", "-fps_mode", "passthrough"])
            .args([
                "-vf",
                &format!("scale={width}:{height}:flags=area,format=rgb24"),
            ])
            .args(["-f", "rawvideo", "pipe:1"])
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
            frame_bytes: width as usize * height as usize * 3,
            done: false,
        })
    }

    /// Bytes of one frame: width × height × 3.
    pub fn frame_bytes(&self) -> usize {
        self.frame_bytes
    }

    /// Fills `out`, which holds [`VideoFrames::frame_bytes`] bytes, with the
    /// next frame. Returns `false` at the end of the stream, where a partial
    /// last frame is dropped.
    pub fn read(&mut self, out: &mut [u8]) -> Result<bool, MediaError> {
        if out.len() != self.frame_bytes {
            return Err(MediaError::Io(std::io::Error::other(format!(
                "a frame takes {} bytes, not {}",
                self.frame_bytes,
                out.len()
            ))));
        }
        let mut filled = 0;
        while filled < out.len() && !self.done {
            match self.stdout.read(&mut out[filled..]) {
                Ok(0) => self.done = true,
                Ok(count) => filled += count,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(filled == out.len())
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

impl Drop for VideoFrames {
    fn drop(&mut self) {
        // Already reaped after `finish`: this only ends one still running.
        if self.child.try_wait().ok().flatten().is_none() {
            self.tree.kill(&mut self.child);
        }
    }
}
