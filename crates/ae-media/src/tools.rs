//! Where FFmpeg and FFprobe come from: the folder the user chose in the
//! settings ("usar meu FFmpeg"), the copy installed next to the program, or
//! the `PATH`, in that order.

use std::path::{Path, PathBuf};

use crate::probe::tool_version;

/// Where the tools in use were found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolOrigin {
    /// The folder chosen in the settings.
    User,
    /// The copy that ships with the program.
    Bundled,
    /// Whatever `ffmpeg` the `PATH` gives.
    SystemPath,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolPaths {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    pub origin: ToolOrigin,
    /// Why the folder chosen in the settings was skipped, if it was.
    pub skipped: Option<ToolFolderError>,
}

/// Why a folder cannot be used for FFmpeg.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ToolFolderError {
    #[error("`{0}` has no ffmpeg.exe")]
    NoFfmpeg(PathBuf),
    #[error("`{0}` has no ffprobe.exe")]
    NoFfprobe(PathBuf),
    #[error("`{0}` does not run")]
    DoesNotRun(PathBuf),
}

fn executable(folder: &Path, name: &str) -> PathBuf {
    folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

/// Checks that `folder` holds an FFmpeg and an FFprobe that run, and gives
/// the first line of `ffmpeg -version`.
pub fn check_tool_folder(folder: &Path) -> Result<String, ToolFolderError> {
    let ffmpeg = executable(folder, "ffmpeg");
    let ffprobe = executable(folder, "ffprobe");
    if !ffmpeg.is_file() {
        return Err(ToolFolderError::NoFfmpeg(folder.to_path_buf()));
    }
    if !ffprobe.is_file() {
        return Err(ToolFolderError::NoFfprobe(folder.to_path_buf()));
    }
    tool_version(&ffprobe, &["-version"]).ok_or(ToolFolderError::DoesNotRun(ffprobe))?;
    tool_version(&ffmpeg, &["-version"]).ok_or(ToolFolderError::DoesNotRun(ffmpeg))
}

/// The tools to use. A chosen folder that no longer works is skipped, and
/// `skipped` says why, so the program still starts and can tell the user.
pub fn locate_tools(user_folder: Option<&Path>, bundled_folder: Option<&Path>) -> ToolPaths {
    let mut skipped = None;
    if let Some(folder) = user_folder {
        match check_tool_folder(folder) {
            Ok(_) => {
                return ToolPaths {
                    ffmpeg: executable(folder, "ffmpeg"),
                    ffprobe: executable(folder, "ffprobe"),
                    origin: ToolOrigin::User,
                    skipped,
                }
            }
            Err(error) => skipped = Some(error),
        }
    }
    if let Some(folder) = bundled_folder {
        if executable(folder, "ffmpeg").is_file() && executable(folder, "ffprobe").is_file() {
            return ToolPaths {
                ffmpeg: executable(folder, "ffmpeg"),
                ffprobe: executable(folder, "ffprobe"),
                origin: ToolOrigin::Bundled,
                skipped,
            };
        }
    }
    ToolPaths {
        ffmpeg: PathBuf::from("ffmpeg"),
        ffprobe: PathBuf::from("ffprobe"),
        origin: ToolOrigin::SystemPath,
        skipped,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_without_the_tools_is_refused_and_skipped() {
        let dir = std::env::temp_dir().join(format!("pareceredit-tools-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(
            check_tool_folder(&dir),
            Err(ToolFolderError::NoFfmpeg(dir.clone()))
        );
        std::fs::write(executable(&dir, "ffmpeg"), b"not a program").unwrap();
        assert_eq!(
            check_tool_folder(&dir),
            Err(ToolFolderError::NoFfprobe(dir.clone()))
        );
        std::fs::write(executable(&dir, "ffprobe"), b"not a program").unwrap();
        assert!(matches!(
            check_tool_folder(&dir),
            Err(ToolFolderError::DoesNotRun(_))
        ));

        // Neither the broken user folder nor a missing bundled one is used.
        let tools = locate_tools(Some(&dir), Some(&dir.join("nada")));
        assert_eq!(tools.origin, ToolOrigin::SystemPath);
        assert!(matches!(
            tools.skipped,
            Some(ToolFolderError::DoesNotRun(_))
        ));
        // A bundled folder with both files is.
        let tools = locate_tools(None, Some(&dir));
        assert_eq!(tools.origin, ToolOrigin::Bundled);
        assert_eq!(tools.ffmpeg, executable(&dir, "ffmpeg"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
