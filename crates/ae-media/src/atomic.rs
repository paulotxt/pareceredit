//! Atomic file output: a destination either holds a complete file or nothing.

use std::path::{Path, PathBuf};

fn part_path(output: &Path) -> PathBuf {
    let mut name = output.as_os_str().to_os_string();
    name.push(".part");
    PathBuf::from(name)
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
            std::fs::rename(&part, output)?;
            Ok(value)
        }
        Err(error) => {
            let _ = std::fs::remove_file(&part);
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
