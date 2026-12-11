//! Commands for the sound effects of one media file: the library, the
//! imported sounds, the suggestions and each effect
//! (docs/adr/0017-decisoes-da-sprint-7.md).

use ae_effects::{Catalog, CatalogError, ImportError, LibraryError};

use crate::dto::{CommandError, ErrorCode};
use crate::paths::AppPaths;

impl From<LibraryError> for CommandError {
    fn from(error: LibraryError) -> Self {
        let detail = error.to_string();
        match error {
            LibraryError::Io(_) => Self::new(ErrorCode::Io, detail),
            LibraryError::Unnormalisable(_) => Self::new(ErrorCode::Internal, detail),
        }
    }
}

impl From<ImportError> for CommandError {
    fn from(error: ImportError) -> Self {
        let detail = error.to_string();
        match error {
            ImportError::Io(_) => Self::new(ErrorCode::Io, detail),
            // The chosen file cannot be read as sound.
            ImportError::Media(_) => Self::new(ErrorCode::InvalidSound, detail),
            ImportError::Index(_) => Self::new(ErrorCode::Corrupt, detail),
            ImportError::NoLicense
            | ImportError::NoSound
            | ImportError::Silent
            | ImportError::TooLong
            | ImportError::Unnormalisable => Self::new(ErrorCode::InvalidSound, detail),
        }
    }
}

impl From<CatalogError> for CommandError {
    fn from(error: CatalogError) -> Self {
        match error {
            CatalogError::Library(error) => error.into(),
            CatalogError::Import(error) => error.into(),
        }
    }
}

/// Every sound an effect may name: the built-in library (written on first
/// use, about a second and a half) and the imported sounds.
pub(crate) fn catalog(paths: &AppPaths) -> Result<Catalog, CommandError> {
    Ok(Catalog::load(
        &paths.effects_library(),
        &paths.imported_effects(),
    )?)
}
