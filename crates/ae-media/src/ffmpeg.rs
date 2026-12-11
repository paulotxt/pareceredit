//! Runs FFmpeg as an external process (docs/adr/0007-ffmpeg-externo.md).

use std::collections::VecDeque;
use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::OnceLock;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use ae_core::time::Micros;
use ae_tasks::CancelToken;

use crate::error::{classify_stderr, MediaError};
use crate::platform;

/// How often a blocked wait checks the cancel token.
const CANCEL_POLL: Duration = Duration::from_millis(50);
/// Stderr lines kept for error reports.
const STDERR_TAIL_LINES: usize = 40;

/// One progress report from FFmpeg.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    /// Position in the output file.
    pub out_time: Micros,
    /// Video frames written so far (zero for audio-only outputs).
    pub frame: u64,
}

/// Accumulates the `key=value` lines FFmpeg writes with `-progress`; a block
/// ends with a `progress=continue|end` line.
#[derive(Default)]
struct ProgressParser {
    out_time: Option<i64>,
    frame: u64,
}

impl ProgressParser {
    fn push_line(&mut self, line: &str) -> Option<Progress> {
        let (key, value) = line.trim().split_once('=')?;
        match key {
            // `N/A` before the first frame simply fails to parse and is skipped.
            "out_time_us" => self.out_time = value.parse().ok().or(self.out_time),
            "frame" => self.frame = value.parse().unwrap_or(self.frame),
            "progress" => {
                return self.out_time.map(|out_time| Progress {
                    out_time: Micros(out_time),
                    frame: self.frame,
                });
            }
            _ => {}
        }
        None
    }
}

/// An FFmpeg process that has been started and not yet waited for.
pub struct RunningFfmpeg {
    child: Child,
    /// FFmpeg and anything it started (FFmpeg behind a launcher).
    tree: platform::ProcessTree,
    progress: mpsc::Receiver<Progress>,
    stderr: JoinHandle<String>,
}

impl RunningFfmpeg {
    /// Starts `program` with `args`, adding the flags that make FFmpeg
    /// non-interactive and make it report progress on stdout.
    ///
    /// The child is tied to this process: if this process dies in any way,
    /// the operating system kills the child too.
    pub fn spawn<I, S>(program: &Path, args: I) -> Result<Self, MediaError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        Self::start(program, args, false).map(|(run, _)| run)
    }

    /// Like [`RunningFfmpeg::spawn`], with the standard input of FFmpeg
    /// open for an input `pipe:0` (raw frames, for example). Dropping the
    /// returned handle ends that input. When FFmpeg stops early (an error,
    /// a cancellation), writes to it fail with a broken pipe.
    pub fn spawn_with_input<I, S>(program: &Path, args: I) -> Result<(Self, ChildStdin), MediaError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let (mut run, stdin) = Self::start(program, args, true)?;
        match stdin {
            Some(stdin) => Ok((run, stdin)),
            None => {
                run.tree.kill(&mut run.child);
                Err(MediaError::Io(std::io::Error::other(
                    "ffmpeg stdin is missing",
                )))
            }
        }
    }

    fn start<I, S>(
        program: &Path,
        args: I,
        with_input: bool,
    ) -> Result<(Self, Option<ChildStdin>), MediaError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let mut command = Command::new(program);
        // `-nostdin` only turns off the keyboard commands: a `pipe:0` input
        // is still read.
        command
            .args(["-hide_banner", "-nostdin", "-nostats", "-loglevel", "error"])
            .args(["-progress", "pipe:1"])
            .args(args)
            .stdin(if with_input {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        prepare_child(&mut command);

        let mut child = command.spawn().map_err(|source| MediaError::Spawn {
            program: program.display().to_string(),
            source,
        })?;
        let tree = match platform::kill_with_parent(&child) {
            Ok(tree) => tree,
            Err(error) => {
                // An unsupervised child could outlive the app: do not let it run.
                let _ = child.kill();
                let _ = child.wait();
                return Err(MediaError::Job(error));
            }
        };

        let (stdout, stderr) = match (child.stdout.take(), child.stderr.take()) {
            (Some(stdout), Some(stderr)) => (stdout, stderr),
            _ => {
                tree.kill(&mut child);
                return Err(MediaError::Io(std::io::Error::other(
                    "ffmpeg pipes are missing",
                )));
            }
        };

        let (sender, progress) = mpsc::channel();
        thread::spawn(move || {
            let mut parser = ProgressParser::default();
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Some(report) = parser.push_line(&line) {
                    if sender.send(report).is_err() {
                        break;
                    }
                }
            }
        });
        let stderr = thread::spawn(move || read_tail(stderr));
        let stdin = child.stdin.take();

        Ok((
            Self {
                child,
                tree,
                progress,
                stderr,
            },
            stdin,
        ))
    }

    /// Operating-system id of the FFmpeg process.
    pub fn id(&self) -> u32 {
        self.child.id()
    }

    /// Waits for FFmpeg to finish, calling `on_progress` for each report.
    ///
    /// Returns [`MediaError::Cancelled`] as soon as `cancel` is set: the
    /// process is killed and reaped before this returns, so its output file
    /// is no longer being written.
    pub fn wait(
        mut self,
        cancel: &CancelToken,
        mut on_progress: impl FnMut(Progress),
    ) -> Result<(), MediaError> {
        loop {
            if cancel.is_cancelled() {
                self.tree.kill(&mut self.child);
                return Err(MediaError::Cancelled);
            }
            match self.progress.recv_timeout(CANCEL_POLL) {
                Ok(report) => on_progress(report),
                Err(RecvTimeoutError::Timeout) => {}
                // Stdout closed: FFmpeg is exiting.
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }

        let status = self.child.wait()?;
        let stderr_tail = self.stderr.join().unwrap_or_default();
        if status.success() {
            Ok(())
        } else {
            Err(MediaError::Ffmpeg {
                kind: classify_stderr(&stderr_tail),
                code: status.code(),
                stderr_tail,
            })
        }
    }
}

/// Runs `program` with `args` to the end and returns what it wrote to
/// stdout. For the FFmpeg filters that print measurements
/// (`metadata=mode=print:file=-`) and for anything else whose result is text.
///
/// Like [`RunningFfmpeg`], the child dies with this process and is killed as
/// soon as `cancel` is set.
pub fn capture_stdout<I, S>(
    program: &Path,
    args: I,
    cancel: &CancelToken,
) -> Result<Vec<u8>, MediaError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let mut command = Command::new(program);
    command
        .args(["-hide_banner", "-nostdin", "-nostats", "-loglevel", "error"])
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    prepare_child(&mut command);
    let mut child = command.spawn().map_err(|source| MediaError::Spawn {
        program: program.display().to_string(),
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
    let (Some(mut stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
        tree.kill(&mut child);
        return Err(MediaError::Io(std::io::Error::other(
            "ffmpeg pipes are missing",
        )));
    };
    let output = thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout.read_to_end(&mut bytes).map(|_| bytes)
    });
    let errors = thread::spawn(move || read_tail(stderr));

    let status = loop {
        if cancel.is_cancelled() {
            tree.kill(&mut child);
            return Err(MediaError::Cancelled);
        }
        match child.try_wait()? {
            Some(status) => break status,
            None => thread::sleep(CANCEL_POLL),
        }
    };
    let bytes = output
        .join()
        .unwrap_or_else(|_| Err(std::io::Error::other("the reader thread failed")))?;
    let stderr_tail = errors.join().unwrap_or_default();
    if status.success() {
        Ok(bytes)
    } else {
        Err(MediaError::Ffmpeg {
            kind: classify_stderr(&stderr_tail),
            code: status.code(),
            stderr_tail,
        })
    }
}

/// Reads a stream to the end, keeping only its last lines. Reading everything
/// matters: a full stderr pipe would block FFmpeg.
fn read_tail(stream: impl Read) -> String {
    let mut tail: VecDeque<String> = VecDeque::with_capacity(STDERR_TAIL_LINES);
    let mut reader = BufReader::new(stream);
    let mut buffer = Vec::new();
    // Bytes, not `lines()`: FFmpeg may print paths that are not valid UTF-8.
    while reader
        .read_until(b'\n', &mut buffer)
        .is_ok_and(|read| read > 0)
    {
        if tail.len() == STDERR_TAIL_LINES {
            tail.pop_front();
        }
        tail.push_back(String::from_utf8_lossy(&buffer).trim_end().to_owned());
        buffer.clear();
    }
    Vec::from(tail).join("\n")
}

/// Folder for the caches GPU drivers keep for the FFmpeg processes.
static DRIVER_CACHE: OnceLock<PathBuf> = OnceLock::new();

/// Points the GPU driver caches of every FFmpeg and FFprobe process at `dir`.
///
/// Without it, the NVIDIA driver creates `%APPDATA%\NVIDIA\ComputeCache` the
/// first time NVENC runs, outside the folders of the product (invariant 7).
/// `CUDA_CACHE_PATH` moves that cache. Only the first call counts.
pub fn set_driver_cache_dir(dir: PathBuf) {
    let _ = DRIVER_CACHE.set(dir);
}

/// What every child process of this crate gets before it starts.
pub(crate) fn prepare_child(command: &mut Command) {
    if let Some(dir) = DRIVER_CACHE.get() {
        command.env("CUDA_CACHE_PATH", dir);
    }
    hide_console_window(command);
}

#[cfg(windows)]
fn hide_console_window(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn hide_console_window(_command: &mut Command) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn children_keep_the_gpu_driver_cache_in_the_given_folder() {
        let dir = std::env::temp_dir().join("ae-media-driver-cache");
        set_driver_cache_dir(dir.clone());
        let mut command = Command::new("ffmpeg");
        prepare_child(&mut command);
        let value = command
            .get_envs()
            .find(|(name, _)| *name == "CUDA_CACHE_PATH")
            .and_then(|(_, value)| value);
        assert_eq!(value, Some(dir.as_os_str()));
    }

    #[test]
    fn parser_reports_once_per_block() {
        let mut parser = ProgressParser::default();
        assert_eq!(parser.push_line("frame=12"), None);
        assert_eq!(parser.push_line("out_time_us=400000"), None);
        assert_eq!(parser.push_line("out_time=00:00:00.400000"), None);
        assert_eq!(
            parser.push_line("progress=continue"),
            Some(Progress {
                out_time: Micros(400_000),
                frame: 12
            })
        );
    }

    #[test]
    fn parser_ignores_blocks_without_a_time() {
        let mut parser = ProgressParser::default();
        assert_eq!(parser.push_line("out_time_us=N/A"), None);
        assert_eq!(parser.push_line("progress=continue"), None);
    }

    #[test]
    fn read_tail_keeps_the_last_lines() {
        let text: String = (0..100).map(|i| format!("line {i}\n")).collect();
        let tail = read_tail(text.as_bytes());
        assert_eq!(tail.lines().count(), STDERR_TAIL_LINES);
        assert!(tail.ends_with("line 99"));
    }
}
