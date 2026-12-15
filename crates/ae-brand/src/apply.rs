//! A kit applied to a video (ADR 0022, item 16): the subtitle template of
//! the kit, its logo over the whole video on the top layer, and a manual
//! `Brand` operation that keeps the kit's name and folder, the opener, the
//! closer and the glossary. All of it is one command: undo takes it all
//! back.

use std::path::Path;

use ae_core::ops::{Anchor, OpId, OpKind, OpState, Operation, Origin, SourceRange};
use ae_core::project::MediaAsset;
use ae_core::time::Micros;
use ae_store::{Applied, Change, ProjectStore};
use ae_tracks::overlay::OverlayParams;
use ae_tracks::{FileRef, TracksError};
use serde::{Deserialize, Serialize};

use crate::kit::{BrandKit, Kits};
use crate::BrandError;

/// What a `Brand` operation keeps. The opener, the closer and the glossary
/// are those of the kit when it was applied: applying it again takes the
/// kit's changes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrandParams {
    pub kit_id: String,
    pub kit_name: String,
    /// The kit's folder: a project whose kit was deleted says so by name.
    pub folder: String,
    #[serde(default)]
    pub intro: Option<FileRef>,
    #[serde(default)]
    pub outro: Option<FileRef>,
    #[serde(default)]
    pub glossary: Vec<String>,
}

/// The kit applied to the video whose operations are `operations`.
pub fn brand_of(operations: &[Operation]) -> Result<Option<BrandParams>, BrandError> {
    operations
        .iter()
        .find(|op| op.kind == OpKind::Brand && op.state == OpState::Accepted)
        .map(|op| {
            serde_json::from_value(op.params.clone()).map_err(|error| BrandError::Corrupt {
                kit: "?".into(),
                reason: error.to_string(),
            })
        })
        .transpose()
}

/// Checks that the kit of a video and its opener and closer are still there
/// and unchanged, before an export starts. A deleted kit is named.
pub fn check_brand(brand: &BrandParams) -> Result<(), BrandError> {
    if !Path::new(&brand.folder).is_dir() {
        return Err(BrandError::KitMissing(brand.kit_name.clone()));
    }
    for file in [&brand.intro, &brand.outro].into_iter().flatten() {
        ae_tracks::check(file).map_err(|error| match error {
            TracksError::MissingFile(_) | TracksError::ChangedFile(_) => BrandError::MissingFile {
                kit: brand.kit_name.clone(),
                file: file.name(),
            },
            other => other.into(),
        })?;
    }
    Ok(())
}

/// The terms the transcription starts from: the project's, then the kit's,
/// each once (ADR 0022, item 17).
pub fn glossary_with(project: &[String], brand: Option<&BrandParams>) -> Vec<String> {
    let all: Vec<String> = project
        .iter()
        .chain(brand.into_iter().flat_map(|brand| brand.glossary.iter()))
        .cloned()
        .collect();
    BrandKit::clean_glossary(&all)
}

/// The `Brand` operations of `asset` and the logos they laid on it.
fn applied(store: &ProjectStore, asset: &MediaAsset) -> Result<Vec<Operation>, BrandError> {
    let operations = store.operations(Some(asset.id))?;
    let folders: Vec<String> = operations
        .iter()
        .filter(|op| op.kind == OpKind::Brand)
        .filter_map(|op| serde_json::from_value::<BrandParams>(op.params.clone()).ok())
        .map(|brand| brand.folder)
        .collect();
    let in_kit = |op: &Operation| {
        op.kind == OpKind::Overlay
            && serde_json::from_value::<OverlayParams>(op.params.clone()).is_ok_and(|params| {
                let file = Path::new(&params.file.path);
                folders.iter().any(|folder| file.starts_with(folder))
            })
    };
    Ok(operations
        .iter()
        .filter(|op| op.kind == OpKind::Brand || in_kit(op))
        .cloned()
        .collect())
}

/// Applies the kit `id` to `asset`, replacing a kit applied before. The
/// files of the kit are probed with `ffprobe`; a missing one stops here,
/// with its name.
pub fn apply_kit(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    kits: &Kits,
    ffprobe: &Path,
    id: &str,
) -> Result<Applied, BrandError> {
    let kit = kits.load(id)?;
    let folder = kits.folder(id)?;
    let probe = |name: &str| -> Result<FileRef, BrandError> {
        let path = folder.join(name);
        if !path.is_file() {
            return Err(BrandError::MissingFile {
                kit: kit.name.clone(),
                file: name.to_owned(),
            });
        }
        Ok(ae_tracks::probe_file(ffprobe, &path)?.file)
    };
    let mut changes = ae_captions::template_changes(store, asset, kit.subtitle_template()?)?;
    changes.extend(
        applied(store, asset)?
            .into_iter()
            .map(|op| Change::Delete { op }),
    );
    if let Some(logo) = &kit.logo {
        let file = probe(&logo.file)?;
        let op = ae_tracks::overlay::logo_overlay(
            asset,
            file,
            logo.x,
            logo.y,
            logo.width,
            logo.opacity,
        )?;
        changes.push(Change::Insert { op });
    }
    let params = BrandParams {
        kit_id: kit.id.clone(),
        kit_name: kit.name.clone(),
        folder: folder.display().to_string(),
        intro: kit.intro.as_deref().map(probe).transpose()?,
        outro: kit.outro.as_deref().map(probe).transpose()?,
        glossary: kit.glossary.clone(),
    };
    let params =
        serde_json::to_value(&params).map_err(|error| BrandError::Invalid(error.to_string()))?;
    changes.push(Change::Insert {
        op: Operation {
            id: OpId(0),
            kind: OpKind::Brand,
            anchor: Anchor::Source {
                asset_id: asset.id,
                at: Micros::ZERO,
            },
            range: SourceRange::new(Micros::ZERO, asset.probe.duration),
            params,
            origin: Origin::Manual,
            state: OpState::Accepted,
            pinned: true,
            confidence: None,
            revision: 0,
        },
    });
    Ok(store.apply("brand.apply", changes)?)
}

/// Takes the kit off `asset`: its `Brand` operation and its logo. The
/// subtitles keep their style, which the user may change as always.
pub fn remove_kit(store: &mut ProjectStore, asset: &MediaAsset) -> Result<Applied, BrandError> {
    let changes = applied(store, asset)?
        .into_iter()
        .map(|op| Change::Delete { op })
        .collect();
    Ok(store.apply("brand.off", changes)?)
}
