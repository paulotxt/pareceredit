//! The sound of an external recorder in a project (ADR 0022, item 13): one
//! manual `ExternalAudio` operation over the whole source. The file is read
//! in place and never copied or changed; while the operation is there, the
//! export takes the voice from it instead of from the camera.

use std::path::PathBuf;

use ae_core::ops::{Anchor, OpId, OpKind, OpState, Operation, Origin, SourceRange};
use ae_core::project::MediaAsset;
use ae_core::time::Micros;
use ae_store::{Applied, Change, ProjectStore, StoreError};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::sync::SyncResult;

#[derive(Debug, Error)]
pub enum ExternalError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("the external sound of the project cannot be read: {0}")]
    Params(#[from] serde_json::Error),
}

/// What an `ExternalAudio` operation keeps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExternalSound {
    /// The recording, only read.
    pub path: PathBuf,
    /// Index of its sound among its audio streams.
    pub stream: u32,
    /// Its time minus the video's for the same sound, in microseconds.
    pub offset_us: i64,
    /// How sure the line-up was (`SyncResult`).
    pub peak: f32,
    pub ratio: f32,
}

impl ExternalSound {
    /// The external sound `path` lined up as `result` says.
    pub fn lined_up(path: PathBuf, stream: u32, result: &SyncResult) -> Self {
        Self {
            path,
            stream,
            offset_us: result.offset.0,
            peak: result.peak,
            ratio: result.ratio,
        }
    }

    pub fn offset(&self) -> Micros {
        Micros(self.offset_us)
    }
}

fn external_ops(store: &ProjectStore, asset: &MediaAsset) -> Result<Vec<Operation>, ExternalError> {
    Ok(store
        .operations(Some(asset.id))?
        .into_iter()
        .filter(|op| op.kind == OpKind::ExternalAudio)
        .collect())
}

/// Puts `sound` in place of the camera's sound of `asset`, or replaces the
/// one there. One undoable command.
pub fn set_external(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    sound: &ExternalSound,
) -> Result<Applied, ExternalError> {
    let params = serde_json::to_value(sound)?;
    let mut existing = external_ops(store, asset)?.into_iter();
    let mut changes: Vec<Change> = Vec::new();
    match existing.next() {
        Some(before) => {
            let after = Operation {
                params,
                state: OpState::Accepted,
                ..before.clone()
            };
            if after != before {
                changes.push(Change::Update { before, after });
            }
        }
        None => changes.push(Change::Insert {
            op: Operation {
                id: OpId(0),
                kind: OpKind::ExternalAudio,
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
        }),
    }
    changes.extend(existing.map(|op| Change::Delete { op }));
    Ok(store.apply("audio.external", changes)?)
}

/// Takes the external sound of `asset` away: the camera's sound is back.
pub fn remove_external(
    store: &mut ProjectStore,
    asset: &MediaAsset,
) -> Result<Applied, ExternalError> {
    let changes = external_ops(store, asset)?
        .into_iter()
        .map(|op| Change::Delete { op })
        .collect();
    Ok(store.apply("audio.external.off", changes)?)
}

/// The external sound of `asset`, if it has one.
pub fn external_of(
    store: &ProjectStore,
    asset: &MediaAsset,
) -> Result<Option<ExternalSound>, ExternalError> {
    external_ops(store, asset)?
        .into_iter()
        .find(|op| op.state == OpState::Accepted)
        .map(|op| serde_json::from_value(op.params))
        .transpose()
        .map_err(ExternalError::from)
}
