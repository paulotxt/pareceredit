//! Brand kits in the app: the kits in `%APPDATA%\ParecerEdit\brands` and
//! the kit applied to a video (docs/adr/0022-decisoes-da-sprint-10.md,
//! items 14 to 19).

use ae_brand::BrandError;
use ae_core::project::MediaAsset;
use ae_store::ProjectStore;

use crate::dto::{CommandError, ErrorCode};

impl From<BrandError> for CommandError {
    fn from(error: BrandError) -> Self {
        let detail = error.to_string();
        match error {
            BrandError::Store(error) => error.into(),
            BrandError::Captions(error) => error.into(),
            BrandError::Tracks(error) => error.into(),
            BrandError::Io { .. } => Self::new(ErrorCode::Io, detail),
            BrandError::KitMissing(_) | BrandError::MissingFile { .. } => {
                Self::new(ErrorCode::MissingFile, detail)
            }
            BrandError::Corrupt { .. } => Self::new(ErrorCode::Corrupt, detail),
            BrandError::Invalid(_) | BrandError::UnknownTemplate(_) => {
                Self::new(ErrorCode::InvalidValue, detail)
            }
        }
    }
}

/// The glossary of the project followed by the kit's, when `asset` has a
/// kit (ADR 0022, item 17).
pub fn with_kit_glossary(
    store: &ProjectStore,
    asset: &MediaAsset,
    project: &[String],
) -> Result<Vec<String>, CommandError> {
    let brand = ae_brand::brand_of(&store.operations(Some(asset.id))?)?;
    Ok(ae_brand::glossary_with(project, brand.as_ref()))
}
