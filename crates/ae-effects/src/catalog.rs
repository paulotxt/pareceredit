//! Every sound an effect may name, built-in and imported, by id: where its
//! file is and how long it lasts.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::import::{imported, ImportError, ImportedSound};
use crate::library::{ensure_builtin, BuiltinSound, LibraryError};

#[derive(Debug, thiserror::Error)]
pub enum CatalogError {
    #[error(transparent)]
    Library(#[from] LibraryError),
    #[error(transparent)]
    Import(#[from] ImportError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogEntry {
    pub path: PathBuf,
    pub duration_us: i64,
}

/// The sounds by id.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Catalog {
    entries: HashMap<String, CatalogEntry>,
}

impl Catalog {
    pub fn new(builtin: &[BuiltinSound], user: &[ImportedSound]) -> Self {
        let builtin = builtin
            .iter()
            .map(|sound| (sound.id.clone(), sound.path.clone(), sound.duration_us));
        let user = user
            .iter()
            .map(|sound| (sound.id.clone(), sound.path.clone(), sound.duration_us));
        Self {
            entries: builtin
                .chain(user)
                .map(|(id, path, duration_us)| (id, CatalogEntry { path, duration_us }))
                .collect(),
        }
    }

    /// The built-in library under `library_root` (written on first use) and
    /// the sounds imported into `user_dir`.
    pub fn load(library_root: &Path, user_dir: &Path) -> Result<Self, CatalogError> {
        let builtin = ensure_builtin(library_root)?;
        let user = imported(user_dir)?;
        Ok(Self::new(&builtin, &user))
    }

    pub fn get(&self, id: &str) -> Option<&CatalogEntry> {
        self.entries.get(id)
    }

    /// How long each sound lasts, for [`crate::project::project`].
    pub fn durations(&self) -> HashMap<String, i64> {
        self.entries
            .iter()
            .map(|(id, entry)| (id.clone(), entry.duration_us))
            .collect()
    }

    /// The files of the sounds in `ids` that the catalog has, for
    /// [`crate::bus::Bank::load`]: only what an edit uses is read.
    pub fn files<'a>(&self, ids: impl IntoIterator<Item = &'a str>) -> HashMap<String, PathBuf> {
        ids.into_iter()
            .filter_map(|id| {
                self.entries
                    .get(id)
                    .map(|entry| (id.to_owned(), entry.path.clone()))
            })
            .collect()
    }
}
