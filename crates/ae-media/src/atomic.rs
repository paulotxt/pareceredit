//! Atomic file output: a destination either holds a complete file or nothing.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long a file may stay busy after its writer closed it.
const BUSY_FOR: Duration = Duration::from_secs(2);

/// Whether `error` is Windows refusing a file another process has open: a
/// sharing violation (32), a lock violation (33) or access denied (5).
fn is_busy(error: &io::Error) -> bool {
    cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32 | 33))
}

/// Runs `op` again while the file it touches is busy, for up to 2 s.
///
/// On Windows a file that a child process (FFmpeg) has just closed is often
/// opened for a moment by an antivirus or the search indexer, and a rename or
/// a removal in that window fails. Seen on the CI runner: the `.part` of a
/// cancelled proxy stayed behind.
pub fn retry_while_busy<T>(mut op: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let deadline = Instant::now() + BUSY_FOR;
    let mut pause = Duration::from_millis(10);
    loop {
        match op() {
            Err(error) if is_busy(&error) && Instant::now() < deadline => {
                std::thread::sleep(pause);
                pause = (pause * 2).min(Duration::from_millis(200));
            }
            result => return result,
        }
    }
}

fn part_path(output: &Path) -> PathBuf {
    let mut name = output.as_os_str().to_os_string();
    name.push(".part");
    PathBuf::from(name)
}

/// Removes a temporary file the caller is done with (a partial output, a
/// filter graph). Its absence is fine; a failure that outlasts
/// [`retry_while_busy`] is logged so the leftover can be found, and is not
/// an error of the work that used the file.
pub fn remove_leftover(path: &Path) {
    match retry_while_busy(|| std::fs::remove_file(path)) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => tracing::warn!(
            file = %path.display(),
            %error,
            "a temporary file could not be removed"
        ),
    }
}

/// Runs `write` with a temporary path next to `output` and, only if it
/// succeeds, moves the result to `output` (replacing what was there). On
/// failure the temporary file is removed and `output` is left untouched.
pub fn write_atomically<T, E: From<std::io::Error>>(
    output: &Path,
    write: impl FnOnce(&Path) -> Result<T, E>,
) -> Result<T, E> {
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let part = part_path(output);
    match write(&part) {
        Ok(value) => {
            retry_while_busy(|| std::fs::rename(&part, output))?;
            Ok(value)
        }
        Err(error) => {
            // The write's own error is the one to report.
            remove_leftover(&part);
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("ae-media-atomic-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn success_replaces_the_destination() {
        let root = dir("ok");
        let output = root.join("nova pasta").join("saída.bin");
        write_atomically(&output, |part| std::fs::write(part, b"v1")).unwrap();
        write_atomically(&output, |part| std::fs::write(part, b"v2")).unwrap();
        assert_eq!(std::fs::read(&output).unwrap(), b"v2");
        assert!(!part_path(&output).exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_busy_file_is_tried_again() {
        let mut calls = 0;
        let result = retry_while_busy(|| {
            calls += 1;
            if calls < 3 {
                Err(io::Error::from_raw_os_error(32))
            } else {
                Ok(calls)
            }
        });
        if cfg!(windows) {
            assert_eq!(result.unwrap(), 3);
        } else {
            assert!(result.is_err());
        }
        let mut other = 0;
        let missing = retry_while_busy(|| -> io::Result<()> {
            other += 1;
            Err(io::Error::from(io::ErrorKind::NotFound))
        });
        assert!(missing.is_err());
        assert_eq!(other, 1);
    }

    #[test]
    fn failure_keeps_the_old_file_and_removes_the_partial_one() {
        let root = dir("fail");
        let output = root.join("saída.bin");
        std::fs::write(&output, b"antigo").unwrap();
        let result: io::Result<()> = write_atomically(&output, |part| {
            std::fs::write(part, b"pela metade")?;
            Err(io::Error::other("falhou"))
        });
        assert!(result.is_err());
        assert_eq!(std::fs::read(&output).unwrap(), b"antigo");
        assert!(!part_path(&output).exists());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
