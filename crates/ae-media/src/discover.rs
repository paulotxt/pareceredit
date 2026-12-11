//! Turns what the user dropped, picked or typed into a list of media files.
//! Shared by the desktop app and the CLI, so both import the same things.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Video containers the importer accepts. Audio-only files are not imported yet.
pub const MEDIA_EXTENSIONS: [&str; 9] = [
    "mp4", "mov", "m4v", "mkv", "webm", "avi", "mts", "m2ts", "mxf",
];

/// Folders are not followed deeper than this, as a guard against link loops.
const MAX_DEPTH: usize = 16;

pub fn is_media_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            MEDIA_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())
        })
}

/// A folder whose files could not all be listed, or a path given that could
/// not be read at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadFolder {
    pub path: PathBuf,
    pub reason: String,
}

/// What [`expand_media_paths`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MediaPaths {
    /// Sorted, without duplicates.
    pub files: Vec<PathBuf>,
    /// Folders left out, so that the caller tells the user.
    pub unread: Vec<UnreadFolder>,
}

fn collect(
    path: &Path,
    depth: usize,
    found: &mut BTreeSet<PathBuf>,
    unread: &mut Vec<UnreadFolder>,
) {
    if path.is_dir() {
        if depth >= MAX_DEPTH {
            unread.push(UnreadFolder {
                path: path.to_path_buf(),
                reason: format!("more than {MAX_DEPTH} folders deep"),
            });
            return;
        }
        let entries = match std::fs::read_dir(path) {
            Ok(entries) => entries,
            Err(error) => {
                unread.push(UnreadFolder {
                    path: path.to_path_buf(),
                    reason: error.to_string(),
                });
                return;
            }
        };
        for entry in entries {
            match entry {
                Ok(entry) => collect(&entry.path(), depth + 1, found, unread),
                Err(error) => unread.push(UnreadFolder {
                    path: path.to_path_buf(),
                    reason: error.to_string(),
                }),
            }
        }
    } else if is_media_file(path) {
        found.insert(path.to_path_buf());
    } else if depth == 0 {
        // A path the user gave that is neither a folder nor a media file is
        // only skipped quietly when it is some other file that exists.
        if let Err(error) = std::fs::metadata(path) {
            unread.push(UnreadFolder {
                path: path.to_path_buf(),
                reason: error.to_string(),
            });
        }
    }
}

/// Media files among `paths`: files are taken as given when they have a media
/// extension, folders are searched recursively. Folders that cannot be read
/// are listed apart.
pub fn expand_media_paths(paths: &[PathBuf]) -> MediaPaths {
    let mut found = BTreeSet::new();
    let mut unread = Vec::new();
    for path in paths {
        collect(path, 0, &mut found, &mut unread);
    }
    MediaPaths {
        files: found.into_iter().collect(),
        unread,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_media_recursively_and_ignores_the_rest() {
        let root = std::env::temp_dir().join(format!("ae-media-discover-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let nested = root.join("ação e vídeos").join("dia 2");
        std::fs::create_dir_all(&nested).unwrap();
        for file in ["a.mp4", "b.MOV", "notas.txt", "capa.jpg"] {
            std::fs::write(root.join(file), b"x").unwrap();
        }
        std::fs::write(nested.join("c.mkv"), b"x").unwrap();
        std::fs::write(nested.join("projeto.autoedit"), b"x").unwrap();

        let found = expand_media_paths(&[root.clone(), root.join("a.mp4"), root.join("notas.txt")]);
        // Sorted by path components: "a.mp4" comes before the accented folder.
        assert_eq!(
            found.files,
            [root.join("a.mp4"), nested.join("c.mkv"), root.join("b.MOV")]
        );
        assert!(found.unread.is_empty());
        // A path given that does not exist is reported, not dropped.
        let gone = expand_media_paths(&[root.join("não existe")]);
        assert!(gone.files.is_empty());
        assert_eq!(gone.unread.len(), 1);
        assert_eq!(gone.unread[0].path, root.join("não existe"));
        // A file named by hand is taken even if it does not exist: reading it
        // is what reports the problem.
        assert_eq!(
            expand_media_paths(&[root.join("sumiu.mp4")]).files,
            [root.join("sumiu.mp4")]
        );

        // Too deep a folder is reported, not silently left out.
        let mut deep = root.join("fundo");
        for level in 0..MAX_DEPTH {
            deep = deep.join(level.to_string());
        }
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join("d.mp4"), b"x").unwrap();
        let found = expand_media_paths(&[root.join("fundo")]);
        assert!(found.files.is_empty());
        assert_eq!(found.unread.len(), 1);
        assert!(found.unread[0].reason.contains("deep"));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
