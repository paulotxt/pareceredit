//! Finding a moved media file again (docs/ESPECIFICACAO.md §5): by its name
//! and by its `fast_hash`, never by the name alone, so that an asset is only
//! ever pointed at the content it was imported with.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ae_core::project::{AssetId, MediaAsset};
use rusqlite::{params, OptionalExtension};

use crate::{fast_hash, ProjectStore, StoreError};

/// What [`ProjectStore::relink`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relinked {
    /// The asset now points at the file.
    Done,
    /// The file is not the one the asset was imported with: nothing changed.
    DifferentContent,
    /// There is no such asset.
    UnknownAsset,
}

/// What [`find_moved`] found among the candidate files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MovedSearch {
    /// Each asset found, with the file that has its content.
    pub found: Vec<(AssetId, PathBuf)>,
    /// Candidates that could not be read, with the reason: told to the user
    /// rather than skipped quietly.
    pub unreadable: Vec<(PathBuf, String)>,
}

impl ProjectStore {
    /// Points asset `id` at `path`, only when `path` has the content the
    /// asset was imported with (same `fast_hash`). The asset keeps its id, its
    /// operations, its proxy and its cached analyses: they are tied to the
    /// content, not to the path.
    pub fn relink(&self, id: AssetId, path: &Path) -> Result<Relinked, StoreError> {
        let stored: Option<String> = self
            .conn
            .query_row(
                "SELECT fast_hash FROM media_asset WHERE id = ?1",
                params![id.0],
                |row| row.get(0),
            )
            .optional()?;
        let Some(stored) = stored else {
            return Ok(Relinked::UnknownAsset);
        };
        let Some(text) = path.to_str() else {
            return Err(StoreError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "the path is not valid Unicode",
            )));
        };
        if fast_hash(path)? != stored {
            return Ok(Relinked::DifferentContent);
        }
        self.conn.execute(
            "UPDATE media_asset SET original_path = ?1 WHERE id = ?2",
            params![text, id.0],
        )?;
        Ok(Relinked::Done)
    }
}

fn same_name(a: &Path, b: &str) -> bool {
    // Windows file names ignore case.
    Path::new(b)
        .file_name()
        .zip(a.file_name())
        .is_some_and(|(b, a)| {
            a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
        })
}

/// Where each of `missing` is among `candidates`: first a file with the same
/// name (case ignored) and the same content; failing that, a file with the
/// same size and the same content (one renamed after it was moved). Only
/// those files are hashed, each at most once.
pub fn find_moved(missing: &[MediaAsset], candidates: &[PathBuf]) -> MovedSearch {
    let mut hashes: HashMap<PathBuf, Option<String>> = HashMap::new();
    let mut search = MovedSearch::default();
    for asset in missing {
        let by_name = candidates
            .iter()
            .filter(|path| same_name(path, &asset.original_path));
        let by_size = candidates.iter().filter(|path| {
            !same_name(path, &asset.original_path)
                && std::fs::metadata(path).is_ok_and(|meta| meta.len() == asset.probe.size_bytes)
        });
        let found = by_name.chain(by_size).find(|path| {
            hash_once(&mut hashes, &mut search.unreadable, path).as_deref()
                == Some(asset.fast_hash.as_str())
        });
        if let Some(path) = found {
            search.found.push((asset.id, path.clone()));
        }
    }
    search
}

/// The `fast_hash` of `path`, computed once; a file that cannot be read is
/// recorded in `unreadable`, once.
fn hash_once(
    hashes: &mut HashMap<PathBuf, Option<String>>,
    unreadable: &mut Vec<(PathBuf, String)>,
    path: &Path,
) -> Option<String> {
    hashes
        .entry(path.to_path_buf())
        .or_insert_with(|| match fast_hash(path) {
            Ok(hash) => Some(hash),
            Err(error) => {
                unreadable.push((path.to_path_buf(), error.to_string()));
                None
            }
        })
        .clone()
}

#[cfg(test)]
mod tests {
    use ae_core::media::{MediaFlags, MediaInfo};
    use ae_core::time::Micros;

    use super::*;
    use crate::NewAsset;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("ae-store-relink-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn add(store: &ProjectStore, path: &Path) -> MediaAsset {
        let probe = MediaInfo {
            container: "mov,mp4".into(),
            duration: Micros(1_000_000),
            start_time: Micros(0),
            size_bytes: std::fs::metadata(path).unwrap().len(),
            video: None,
            audio: Vec::new(),
        };
        store
            .add_asset(NewAsset {
                original_path: path.to_str().unwrap(),
                fast_hash: &fast_hash(path).unwrap(),
                probe: &probe,
                flags: MediaFlags::default(),
            })
            .unwrap()
    }

    #[test]
    fn an_asset_is_pointed_only_at_its_own_content() {
        let dir = scratch("conteúdo");
        let store = ProjectStore::create(&dir.join("p.autoedit"), "p", "test").unwrap();
        let first = dir.join("gravação 1.mp4");
        std::fs::write(&first, b"o video original").unwrap();
        let asset = add(&store, &first);

        let moved = dir.join("movido").join("gravação 1.mp4");
        std::fs::create_dir_all(moved.parent().unwrap()).unwrap();
        std::fs::rename(&first, &moved).unwrap();
        let other = dir.join("outro.mp4");
        std::fs::write(&other, b"outro video qualquer").unwrap();

        assert_eq!(
            store.relink(asset.id, &other).unwrap(),
            Relinked::DifferentContent
        );
        assert_eq!(
            store.assets().unwrap()[0].original_path,
            first.to_str().unwrap()
        );
        assert_eq!(store.relink(asset.id, &moved).unwrap(), Relinked::Done);
        assert_eq!(
            store.assets().unwrap()[0].original_path,
            moved.to_str().unwrap()
        );
        assert_eq!(
            store.relink(AssetId(99), &moved).unwrap(),
            Relinked::UnknownAsset
        );
        assert!(store.relink(asset.id, &dir.join("sumiu.mp4")).is_err());
        drop(store);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_moved_file_is_found_by_name_and_content_then_by_size_and_content() {
        let dir = scratch("busca");
        let store = ProjectStore::create(&dir.join("p.autoedit"), "p", "test").unwrap();
        let a = dir.join("A.mp4");
        let b = dir.join("b.mp4");
        std::fs::write(&a, b"conteudo de a").unwrap();
        std::fs::write(&b, b"conteudo de b").unwrap();
        let assets = [add(&store, &a), add(&store, &b)];

        let new = dir.join("nova pasta");
        std::fs::create_dir_all(&new).unwrap();
        // Same name as A but other content: not A.
        std::fs::write(new.join("a.mp4"), b"outra coisa!!").unwrap();
        // A, renamed.
        std::fs::rename(&a, new.join("renomeado.mp4")).unwrap();
        // b, same name in another case.
        std::fs::rename(&b, new.join("B.MP4")).unwrap();
        let candidates = vec![
            new.join("a.mp4"),
            new.join("renomeado.mp4"),
            new.join("B.MP4"),
            new.join("não existe.mp4"),
        ];
        let search = find_moved(&assets, &candidates);
        assert_eq!(
            search.found,
            [
                (assets[0].id, new.join("renomeado.mp4")),
                (assets[1].id, new.join("B.MP4")),
            ]
        );
        assert!(search.unreadable.is_empty());

        // A candidate with the right name that cannot be read is reported.
        let search = find_moved(&assets[..1], &[dir.join("A.mp4")]);
        assert!(search.found.is_empty());
        assert_eq!(search.unreadable.len(), 1);
        drop(store);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
