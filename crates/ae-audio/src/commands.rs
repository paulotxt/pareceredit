//! The commands that change the voice chain of an asset. Each is one
//! undoable command; the chain is one manual `AudioChain` operation over the
//! whole source, so reprocessing never replaces it.

use ae_core::ops::{Anchor, OpId, OpKind, OpState, Operation, Origin, SourceRange};
use ae_core::project::MediaAsset;
use ae_core::time::Micros;
use ae_store::{Applied, Change, ProjectStore, StoreError};
use thiserror::Error;

use crate::chain::{VoiceChain, MAX_DENOISE_DB};

#[derive(Debug, Error)]
pub enum ChainError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("the voice chain of the project cannot be read: {0}")]
    Params(#[from] serde_json::Error),
    #[error("the noise reduction goes from 0 to {MAX_DENOISE_DB} dB, not {0} dB")]
    Denoise(u8),
    #[error("the loudness target must be between -40 and -5 LUFS, not {0}")]
    Target(f64),
}

fn chain_ops(store: &ProjectStore, asset: &MediaAsset) -> Result<Vec<Operation>, ChainError> {
    Ok(store
        .operations(Some(asset.id))?
        .into_iter()
        .filter(|op| op.kind == OpKind::AudioChain)
        .collect())
}

fn check(chain: &VoiceChain) -> Result<(), ChainError> {
    if chain.denoise_db > MAX_DENOISE_DB {
        return Err(ChainError::Denoise(chain.denoise_db));
    }
    if let Some(target) = chain.target_lufs {
        if !(-40.0..=-5.0).contains(&target) {
            return Err(ChainError::Target(target));
        }
    }
    Ok(())
}

/// Turns the voice chain of `asset` on with `chain`, or changes it.
pub fn set_chain(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    chain: &VoiceChain,
) -> Result<Applied, ChainError> {
    check(chain)?;
    let params = serde_json::to_value(chain)?;
    let mut existing = chain_ops(store, asset)?.into_iter();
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
                kind: OpKind::AudioChain,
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
    // Only one chain per asset.
    changes.extend(existing.map(|op| Change::Delete { op }));
    Ok(store.apply("audio.chain", changes)?)
}

/// Turns the voice chain of `asset` off: the sound is exported as recorded.
pub fn disable(store: &mut ProjectStore, asset: &MediaAsset) -> Result<Applied, ChainError> {
    let changes = chain_ops(store, asset)?
        .into_iter()
        .map(|op| Change::Delete { op })
        .collect();
    Ok(store.apply("audio.off", changes)?)
}

/// The voice chain of `asset`, if it is on.
pub fn chain_of(
    store: &ProjectStore,
    asset: &MediaAsset,
) -> Result<Option<VoiceChain>, ChainError> {
    chain_ops(store, asset)?
        .into_iter()
        .find(|op| op.state == OpState::Accepted)
        .map(|op| serde_json::from_value(op.params))
        .transpose()
        .map_err(ChainError::from)
}
