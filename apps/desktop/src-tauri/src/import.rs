//! Turns what the user dropped or picked into a list of media files.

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

fn collect(path: &Path, depth: usize, found: &mut BTreeSet<PathBuf>) {
    if path.is_dir() {
        if depth >= MAX_DEPTH {
            return;
        }
        let Ok(entries) = std::fs::read_dir(path) else {
            return;
        };
        for entry in entries.filter_map(Result::ok) {
            collect(&entry.path(), depth + 1, found);
        }
    } else if is_media_file(path) {
        found.insert(path.to_path_buf());
    }
}

/// Media files among `paths`: files are taken as given when they have a media
/// extension, folders are searched recursively. Sorted, without duplicates.
pub fn expand(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut found = BTreeSet::new();
    for path in paths {
        collect(path, 0, &mut found);
    }
    found.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_media_recursively_and_ignores_the_rest() {
        let root = std::env::temp_dir().join(format!("pareceredit-import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let nested = root.join("ação e vídeos").join("dia 2");
        std::fs::create_dir_all(&nested).unwrap();
        for file in ["a.mp4", "b.MOV", "notas.txt", "capa.jpg"] {
            std::fs::write(root.join(file), b"x").unwrap();
        }
        std::fs::write(nested.join("c.mkv"), b"x").unwrap();
        std::fs::write(nested.join("projeto.autoedit"), b"x").unwrap();

        let found = expand(&[root.clone(), root.join("a.mp4"), root.join("notas.txt")]);
        // Sorted by path components: "a.mp4" comes before the accented folder.
        assert_eq!(
            found,
            [root.join("a.mp4"), nested.join("c.mkv"), root.join("b.MOV")]
        );
        assert!(expand(&[root.join("não existe")]).is_empty());
    }
}
