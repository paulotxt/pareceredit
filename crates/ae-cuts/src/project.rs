//! The cuts of a media file inside a project: from the cached analyses to
//! operations in the project file, and from the operations to what the
//! exporter needs. The desktop app and the CLI both go through here.

use std::path::Path;

use ae_analysis::{
    jobs, load_noisiness, load_voice_activity, AnalysisError, Picture, Subject, VadParams, Versions,
};
use ae_core::analysis::AnalysisKind;
use ae_core::ops::{Anchor, OpId, OpKind, OpState, Operation, Origin, SourceRange};
use ae_core::project::MediaAsset;
use ae_core::time::Micros;
use ae_core::timemap::TimeMap;
use ae_store::{Applied, Change, ProjectStore, StoreError};
use thiserror::Error;

use crate::engine::{accepted_cuts, suggest, CutInput, CutParams, CUTS_MODULE};
use crate::reprocess::reprocess;

#[derive(Debug, Error)]
pub enum CutsError {
    #[error("the media has no audio to look for silences in")]
    NoAudio,
    #[error("the {0} analysis of this media has not been run yet")]
    NotAnalysed(&'static str),
    #[error("operation {0} is not in the project")]
    UnknownOperation(i64),
    #[error("the range is empty or outside the media")]
    InvalidRange,
    #[error("a word is not in the transcript")]
    UnknownWord,
    #[error("the text must be one word")]
    InvalidText,
    #[error(transparent)]
    Analysis(#[from] AnalysisError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// What identifies `asset` to the analyses, with the scenes looked for in
/// the original file. Who has a proxy to look at instead says so in
/// `picture`.
pub fn subject(asset: &MediaAsset) -> Subject<'_> {
    Subject {
        fast_hash: &asset.fast_hash,
        voice_track: asset
            .probe
            .audio
            .get(asset.voice_track as usize)
            .map(|_| asset.voice_track),
        has_video: asset.probe.video.is_some(),
        picture: Picture::Original,
    }
}

/// Speech and breaths of `asset`, from the analyses in the cache.
pub fn detected(
    asset: &MediaAsset,
    cache_root: &Path,
    vad: &VadParams,
) -> Result<(Vec<SourceRange>, Vec<SourceRange>), CutsError> {
    let subject = subject(asset);
    if subject.voice_track.is_none() {
        return Err(CutsError::NoAudio);
    }
    let all = jobs(cache_root, &subject, &Versions::default());
    let cached = |kind: AnalysisKind| {
        all.iter()
            .find(|job| job.kind == kind && job.is_cached())
            .ok_or(CutsError::NotAnalysed(kind.as_str()))
    };
    let activity = load_voice_activity(&cached(AnalysisKind::Vad)?.path)?;
    let noisiness = load_noisiness(&cached(AnalysisKind::Breaths)?.path)?;
    let speech = activity.speech_ranges(vad);
    let breaths = noisiness.breaths(&activity, &speech);
    Ok((speech, breaths))
}

/// The operations of `asset` that this module handles.
fn own_operations(store: &ProjectStore, asset: &MediaAsset) -> Result<Vec<Operation>, StoreError> {
    Ok(store
        .operations(Some(asset.id))?
        .into_iter()
        .filter(|operation| matches!(operation.kind, OpKind::Cut | OpKind::Volume))
        .collect())
}

/// Runs the engine for `asset` with `params` and stores the result as one
/// command: old unadjusted results of the engine are replaced, what the user
/// did by hand stays (see [`reprocess`]).
pub fn suggest_cuts(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    cache_root: &Path,
    params: &CutParams,
) -> Result<Applied, CutsError> {
    let (speech, breaths) = detected(asset, cache_root, &VadParams::default())?;
    let input = CutInput {
        asset_id: asset.id,
        duration: asset.probe.duration,
        speech: &speech,
        breaths: &breaths,
    };
    // The run is named after the revision it will create.
    let run_id = i64::try_from(store.revision()? + 1).unwrap_or(i64::MAX);
    let existing = own_operations(store, asset)?;
    let replacement = reprocess(&existing, suggest(&input, params, run_id), CUTS_MODULE);
    let changes = replacement
        .delete
        .into_iter()
        .map(|op| Change::Delete { op })
        .chain(
            replacement
                .insert
                .into_iter()
                .map(|op| Change::Insert { op }),
        )
        .collect();
    Ok(store.apply("cuts.suggest", changes)?)
}

/// One operation this module handles (a cut or a gain). Operations of other
/// modules, captions for example, are unknown to its commands.
fn find(store: &ProjectStore, id: OpId) -> Result<Operation, CutsError> {
    store
        .operations(None)?
        .into_iter()
        .find(|operation| {
            operation.id == id && matches!(operation.kind, OpKind::Cut | OpKind::Volume)
        })
        .ok_or(CutsError::UnknownOperation(id.0))
}

/// Accepts or rejects one suggestion, or puts it back to undecided.
pub fn set_state(store: &mut ProjectStore, id: OpId, state: OpState) -> Result<Applied, CutsError> {
    let before = find(store, id)?;
    if before.state == state {
        return Ok(store.apply("cuts.state", Vec::new())?);
    }
    let kind = match state {
        OpState::Accepted => "cuts.accept",
        OpState::Rejected => "cuts.reject",
        OpState::Suggested => "cuts.reset",
    };
    let after = Operation {
        state,
        ..before.clone()
    };
    Ok(store.apply(kind, vec![Change::Update { before, after }])?)
}

/// Accepts every undecided suggestion of the engine for `asset`, as one command.
pub fn accept_all(store: &mut ProjectStore, asset: &MediaAsset) -> Result<Applied, CutsError> {
    let changes = own_operations(store, asset)?
        .into_iter()
        .filter(|operation| operation.state == OpState::Suggested)
        .map(|before| Change::Update {
            after: Operation {
                state: OpState::Accepted,
                ..before.clone()
            },
            before,
        })
        .collect();
    Ok(store.apply("cuts.accept_all", changes)?)
}

/// Moves the edges of an operation by hand. It becomes the user's: manual,
/// pinned and accepted, so the engine never touches it again.
pub fn adjust_range(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    id: OpId,
    range: SourceRange,
) -> Result<Applied, CutsError> {
    let whole = SourceRange::new(Micros::ZERO, asset.probe.duration);
    if range.is_empty() || range.intersection(whole) != Some(range) {
        return Err(CutsError::InvalidRange);
    }
    let before = find(store, id)?;
    // The range was checked against this asset: the operation must be its own.
    if !matches!(before.anchor, Anchor::Source { asset_id, .. } if asset_id == asset.id) {
        return Err(CutsError::UnknownOperation(id.0));
    }
    let after = Operation {
        range,
        anchor: Anchor::Source {
            asset_id: asset.id,
            at: range.start,
        },
        origin: Origin::Manual,
        pinned: true,
        state: OpState::Accepted,
        ..before.clone()
    };
    Ok(store.apply("cuts.adjust", vec![Change::Update { before, after }])?)
}

/// Why a cut marked by hand between two points of the player exists.
pub const RANGE_REASON: &str = "range";

/// Cuts `range` out by hand (the I/O marks of the player and Delete): a new
/// manual, pinned and accepted cut, which the engine never touches and an
/// undo takes away.
pub fn cut_range(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    range: SourceRange,
) -> Result<Applied, CutsError> {
    let whole = SourceRange::new(Micros::ZERO, asset.probe.duration);
    if range.is_empty() || range.intersection(whole) != Some(range) {
        return Err(CutsError::InvalidRange);
    }
    let op = Operation {
        id: OpId(0),
        kind: OpKind::Cut,
        anchor: Anchor::Source {
            asset_id: asset.id,
            at: range.start,
        },
        range,
        params: serde_json::json!({ "reason": RANGE_REASON }),
        origin: Origin::Manual,
        state: OpState::Accepted,
        pinned: true,
        confidence: None,
        revision: 0,
    };
    Ok(store.apply("cuts.range", vec![Change::Insert { op }])?)
}

/// What the exporter and the preview need: the time map of the accepted
/// cuts, and the accepted gains as (stretch, hundredths of a dB).
pub fn edits(
    store: &ProjectStore,
    asset: &MediaAsset,
) -> Result<(TimeMap, Vec<(SourceRange, i32)>), CutsError> {
    let operations = own_operations(store, asset)?;
    let gains = operations
        .iter()
        .filter(|operation| {
            operation.kind == OpKind::Volume && operation.state == OpState::Accepted
        })
        .filter_map(|operation| {
            let gain = operation.params.get("gain_cdb")?.as_i64()?;
            Some((operation.range, i32::try_from(gain).ok()?))
        })
        .collect();
    Ok((accepted_cuts(&operations, asset.probe.duration), gains))
}
