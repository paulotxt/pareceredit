//! Operating-system specific code. Nothing outside this module calls OS APIs.

#[cfg(windows)]
mod windows;

use std::io;
use std::path::{Path, PathBuf};
use std::process::Child;

/// A child process and everything it starts.
pub struct ProcessTree {
    #[cfg(windows)]
    job: windows::TreeJob,
}

impl ProcessTree {
    /// Kills the child and every process it started, and reaps the child:
    /// when this returns, none of them still writes or holds a file.
    pub fn kill(&self, child: &mut Child) {
        #[cfg(windows)]
        self.job.terminate();
        // Already gone after the job ended: these only reap it, and on other
        // systems kill the child itself.
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// Makes `child`, and whatever it starts, die when this process dies,
/// however this process ends; the returned tree kills them all on demand.
pub fn kill_with_parent(child: &Child) -> io::Result<ProcessTree> {
    #[cfg(windows)]
    {
        Ok(ProcessTree {
            job: windows::TreeJob::assign(child)?,
        })
    }
    #[cfg(not(windows))]
    {
        // Linux and macOS support comes after Windows (docs/ESPECIFICACAO.md section 1).
        let _ = child;
        Ok(ProcessTree {})
    }
}

/// Where a file lives, as far as cloud synchronisation is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StorageState {
    pub in_onedrive: bool,
    /// The content is not on this disk: reading the file downloads it.
    pub cloud_only: bool,
}

/// True when `path` is inside one of `roots`.
fn is_inside_any(path: &Path, roots: &[PathBuf]) -> bool {
    roots.iter().any(|root| path.starts_with(root))
}

/// OneDrive folders of the current user, from the variables the OneDrive
/// client sets (personal and business accounts).
fn onedrive_roots() -> Vec<PathBuf> {
    ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"]
        .iter()
        .filter_map(std::env::var_os)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .collect()
}

pub fn storage_state(path: &Path) -> StorageState {
    StorageState {
        in_onedrive: is_inside_any(path, &onedrive_roots()),
        #[cfg(windows)]
        cloud_only: windows::is_cloud_placeholder(path),
        #[cfg(not(windows))]
        cloud_only: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inside_means_a_whole_path_component() {
        let roots = [PathBuf::from("C:/Users/Ana/OneDrive")];
        assert!(is_inside_any(
            Path::new("C:/Users/Ana/OneDrive/Vídeos/a.mp4"),
            &roots
        ));
        assert!(!is_inside_any(
            Path::new("C:/Users/Ana/OneDriveBackup/a.mp4"),
            &roots
        ));
        assert!(!is_inside_any(Path::new("C:/Users/Ana/Videos/a.mp4"), &[]));
    }

    #[test]
    fn a_local_file_is_not_a_cloud_placeholder() {
        let file = std::env::temp_dir().join(format!("ae-media-local-{}.bin", std::process::id()));
        std::fs::write(&file, b"x").unwrap();
        assert!(!storage_state(&file).cloud_only);
        std::fs::remove_file(&file).unwrap();
    }
}
