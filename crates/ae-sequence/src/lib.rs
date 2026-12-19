//! The commands that edit the sequence of several videos
//! (docs/adr/0025-decisoes-da-sprint-13.md, items 1 to 9).
//!
//! Every command is one entry of the undo stack of the project. A sequence
//! exists while the project has at least one clip; the clips are operations
//! of kind `Clip`, so the stores of the v2.0 refuse a project that has one
//! (item 6), and taking the sequence apart gives the project back to them
//! (item 7).

use std::collections::HashMap;

use ae_core::ops::{Anchor, OpId, OpKind, OpState, Operation, Origin, SourceRange};
use ae_core::project::{AssetId, MediaAsset};
use ae_core::sequence::{
    clips_of, rank_between, renumbered, ClipParams, SequenceClip, SequenceMap, Transition,
    MAX_TRANSITION,
};
use ae_core::time::Micros;
use ae_core::timemap::TimeMap;
use ae_cuts::accepted_cuts;
use ae_store::{Applied, Change, ProjectStore, StoreError};

/// The shortest a clip may get in the sequence, as on the timeline of one
/// video (ADR 0024, item 8).
pub const MIN_CLIP: Micros = Micros::from_millis(40);

#[derive(Debug, thiserror::Error)]
pub enum SequenceError {
    #[error("the project already has a sequence")]
    AlreadyAssembled,
    #[error("the project has no videos to put in a sequence")]
    NoVideos,
    #[error("clip {0} is not in the sequence")]
    UnknownClip(i64),
    #[error("video {0} is not in the project")]
    UnknownVideo(i64),
    #[error("the stretch is empty, outside the video or shorter than 40 ms in the sequence")]
    InvalidRange,
    #[error("a clip can only be split inside it, leaving at least 40 ms on each side")]
    InvalidSplit,
    #[error("the first clip of the sequence has no clip before it to come in from")]
    FirstClip,
    #[error("a transition lasts more than 0 ms and at most 3 s")]
    InvalidTransition,
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("a clip of the project cannot be read: {0}")]
    Corrupt(String),
}

/// The clips of the project with the time map of each video and the
/// stored operations, read in one go.
pub struct Sequence {
    pub clips: Vec<SequenceClip>,
    pub map: SequenceMap,
    pub maps: HashMap<AssetId, TimeMap>,
    operations: HashMap<OpId, Operation>,
    durations: HashMap<AssetId, Micros>,
}

impl Sequence {
    /// Reads the sequence of the project; empty when it has none.
    pub fn read(store: &ProjectStore) -> Result<Self, SequenceError> {
        let assets = store.assets()?;
        let all = store.operations(None)?;
        let mut by_asset: HashMap<AssetId, Vec<Operation>> = HashMap::new();
        for operation in &all {
            if let Some(asset) = operation.anchor.asset_id() {
                by_asset.entry(asset).or_default().push(operation.clone());
            }
        }
        let maps: HashMap<AssetId, TimeMap> = assets
            .iter()
            .map(|asset| {
                let own = by_asset.get(&asset.id).map_or(&[][..], Vec::as_slice);
                (asset.id, accepted_cuts(own, asset.probe.duration))
            })
            .collect();
        let durations = assets
            .iter()
            .map(|asset| (asset.id, asset.probe.duration))
            .collect();
        let clips = clips_of(&all);
        let map = SequenceMap::new(&clips, |asset| maps.get(&asset));
        let operations = all
            .into_iter()
            .filter(|operation| operation.kind == OpKind::Clip)
            .map(|operation| (operation.id, operation))
            .collect();
        Ok(Self {
            clips,
            map,
            maps,
            operations,
            durations,
        })
    }

    pub fn exists(&self) -> bool {
        !self.clips.is_empty()
    }

    fn stored(&self, id: OpId) -> Result<&Operation, SequenceError> {
        self.operations
            .get(&id)
            .ok_or(SequenceError::UnknownClip(id.0))
    }

    fn index_of(&self, id: OpId) -> Result<usize, SequenceError> {
        self.clips
            .iter()
            .position(|clip| clip.id == id)
            .ok_or(SequenceError::UnknownClip(id.0))
    }

    /// Length of `source` of `asset` in the sequence: its output length.
    fn output_length(&self, asset: AssetId, source: SourceRange) -> Micros {
        self.maps.get(&asset).map_or(Micros::ZERO, |map| {
            map.to_output_clamped(source.end) - map.to_output_clamped(source.start)
        })
    }

    /// Whether `source` is a stretch of `asset` a clip can show.
    fn check(&self, asset: AssetId, source: SourceRange) -> Result<(), SequenceError> {
        let duration = *self
            .durations
            .get(&asset)
            .ok_or(SequenceError::UnknownVideo(asset.0))?;
        let whole = SourceRange::new(Micros::ZERO, duration);
        if source.is_empty()
            || source.intersection(whole) != Some(source)
            || self.output_length(asset, source) < MIN_CLIP
        {
            return Err(SequenceError::InvalidRange);
        }
        Ok(())
    }
}

fn clip_operation(asset: AssetId, source: SourceRange, rank: i64) -> Operation {
    Operation {
        id: OpId(0),
        kind: OpKind::Clip,
        anchor: Anchor::Source {
            asset_id: asset,
            at: source.start,
        },
        range: source,
        params: serde_json::json!(ClipParams { rank, entry: None }),
        origin: Origin::Manual,
        state: OpState::Accepted,
        pinned: true,
        confidence: None,
        revision: 0,
    }
}

/// The clip `operation` of `asset` showing `source` with `rank`.
///
/// The transition into the clip stays with it: trimming, moving and
/// changing the stretch keep it (ADR 0030, item 4).
fn changed(operation: &Operation, asset: AssetId, source: SourceRange, rank: i64) -> Operation {
    let entry = serde_json::from_value::<ClipParams>(operation.params.clone())
        .ok()
        .and_then(|params| params.entry);
    Operation {
        anchor: Anchor::Source {
            asset_id: asset,
            at: source.start,
        },
        range: source,
        params: serde_json::json!(ClipParams { rank, entry }),
        ..operation.clone()
    }
}

/// The changes that put clips in a new order. `order` lists every clip
/// that stays, as (stored operation or `None` for a new one, asset, source),
/// in the order of the sequence. Ranks are kept where they still fit, and
/// every clip is numbered again only when two neighbours have no room left
/// between them (ADR 0025, item 2).
fn ordered(
    sequence: &Sequence,
    order: &[(Option<OpId>, AssetId, SourceRange)],
) -> Result<Vec<Change>, SequenceError> {
    // First try: keep every old rank that is still increasing, and put the
    // others between their neighbours.
    let mut ranks: Vec<Option<i64>> = vec![None; order.len()];
    let mut last: Option<i64> = None;
    for (slot, (id, ..)) in ranks.iter_mut().zip(order) {
        if let Some(id) = id {
            let rank = sequence
                .clips
                .iter()
                .find(|clip| clip.id == *id)
                .map(|clip| clip.rank);
            if let Some(rank) = rank {
                if last.is_none_or(|last| rank > last) {
                    *slot = Some(rank);
                    last = Some(rank);
                }
            }
        }
    }
    let mut fits = true;
    for index in 0..ranks.len() {
        if ranks[index].is_some() {
            continue;
        }
        let before = ranks[..index].iter().rev().flatten().next().copied();
        let after = ranks[index + 1..].iter().flatten().next().copied();
        match rank_between(before, after) {
            Some(rank) => ranks[index] = Some(rank),
            None => {
                fits = false;
                break;
            }
        }
    }
    if !fits {
        return renumber(sequence, order);
    }
    let ranks = ranks
        .into_iter()
        .map(|rank| rank.unwrap_or_default())
        .collect();
    changes_for(sequence, order, ranks)
}

/// [`ordered`] with every clip numbered again.
fn renumber(
    sequence: &Sequence,
    order: &[(Option<OpId>, AssetId, SourceRange)],
) -> Result<Vec<Change>, SequenceError> {
    changes_for(sequence, order, renumbered(order.len()))
}

/// The inserts and updates that give the clips of `order` their `ranks`.
fn changes_for(
    sequence: &Sequence,
    order: &[(Option<OpId>, AssetId, SourceRange)],
    ranks: Vec<i64>,
) -> Result<Vec<Change>, SequenceError> {
    let mut changes = Vec::new();
    for ((id, asset, source), rank) in order.iter().zip(ranks) {
        match id {
            None => changes.push(Change::Insert {
                op: clip_operation(*asset, *source, rank),
            }),
            Some(id) => {
                let before = sequence.stored(*id)?;
                let clip = SequenceClip::of(before)
                    .ok_or_else(|| SequenceError::Corrupt(format!("clip {}", id.0)))?;
                if clip.rank != rank || clip.source != *source {
                    changes.push(Change::Update {
                        before: before.clone(),
                        after: changed(before, *asset, *source, rank),
                    });
                }
            }
        }
    }
    Ok(changes)
}

/// The clips as they are, for [`ordered`].
fn current(sequence: &Sequence) -> Vec<(Option<OpId>, AssetId, SourceRange)> {
    sequence
        .clips
        .iter()
        .map(|clip| (Some(clip.id), clip.asset_id, clip.source))
        .collect()
}

/// "Montar sequência": one clip per video, whole, in the order they were
/// imported (ADR 0025, item 6).
pub fn assemble(store: &mut ProjectStore) -> Result<Applied, SequenceError> {
    let assets = store.assets()?;
    start(store, &assets, "sequence.assemble")
}

/// Starts a sequence with `videos`, each one whole, in that order, as one
/// command `kind`. A video may come more than once. Dragging a video onto
/// the timeline of a project without a sequence starts it with the video
/// on screen and the one dropped, on the side of the drop (ADR 0025,
/// item 6).
pub fn start(
    store: &mut ProjectStore,
    videos: &[MediaAsset],
    kind: &str,
) -> Result<Applied, SequenceError> {
    let sequence = Sequence::read(store)?;
    if sequence.exists() {
        return Err(SequenceError::AlreadyAssembled);
    }
    let whole: Vec<&MediaAsset> = videos
        .iter()
        .filter(|asset| asset.probe.duration > Micros::ZERO)
        .collect();
    let changes: Vec<Change> = whole
        .iter()
        .zip(renumbered(whole.len()))
        .map(|(asset, rank)| Change::Insert {
            op: clip_operation(
                asset.id,
                SourceRange::new(Micros::ZERO, asset.probe.duration),
                rank,
            ),
        })
        .collect();
    if changes.is_empty() {
        return Err(SequenceError::NoVideos);
    }
    Ok(store.apply(kind, changes)?)
}

/// "Desfazer a sequência": every clip and every operation of the whole
/// sequence (its music) go, in one command, so that the v2.0 reads the
/// project again (item 7).
pub fn clear(store: &mut ProjectStore) -> Result<Option<Applied>, SequenceError> {
    let changes: Vec<Change> = store
        .operations(None)?
        .into_iter()
        .filter(|op| op.kind == OpKind::Clip || matches!(op.anchor, Anchor::Sequence { .. }))
        .map(|op| Change::Delete { op })
        .collect();
    if changes.is_empty() {
        return Ok(None);
    }
    Ok(Some(store.apply("sequence.clear", changes)?))
}

/// Puts `source` of `asset` in the sequence at `index` (at the end when
/// `index` is past it): a video dragged from the list, or imported into a
/// project with a sequence (item 8).
pub fn insert(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    source: SourceRange,
    index: usize,
) -> Result<Applied, SequenceError> {
    let sequence = Sequence::read(store)?;
    sequence.check(asset.id, source)?;
    let mut order = current(&sequence);
    order.insert(index.min(order.len()), (None, asset.id, source));
    let changes = ordered(&sequence, &order)?;
    Ok(store.apply("sequence.insert", changes)?)
}

/// Adds the whole of `asset` at the end, when the project has a sequence.
pub fn append_if_assembled(
    store: &mut ProjectStore,
    asset: &MediaAsset,
) -> Result<Option<Applied>, SequenceError> {
    let sequence = Sequence::read(store)?;
    if !sequence.exists() || asset.probe.duration <= Micros::ZERO {
        return Ok(None);
    }
    let whole = SourceRange::new(Micros::ZERO, asset.probe.duration);
    insert(store, asset, whole, usize::MAX).map(Some)
}

/// Moves clip `id` so that it ends up at `index` in the order; the others
/// close the gap (ripple). Only the moved clip changes, with a rank between
/// its new neighbours, unless they have no room left (ADR 0025, item 2).
/// `None` when the clip is already there.
pub fn move_clip(
    store: &mut ProjectStore,
    id: OpId,
    index: usize,
) -> Result<Option<Applied>, SequenceError> {
    let sequence = Sequence::read(store)?;
    let from = sequence.index_of(id)?;
    let mut others = sequence.clips.clone();
    let clip = others.remove(from);
    let to = index.min(others.len());
    if to == from {
        return Ok(None);
    }
    let before = to.checked_sub(1).map(|at| others[at].rank);
    let after = others.get(to).map(|next| next.rank);
    let changes = match rank_between(before, after) {
        Some(rank) => {
            let stored = sequence.stored(id)?;
            vec![Change::Update {
                before: stored.clone(),
                after: changed(stored, clip.asset_id, clip.source, rank),
            }]
        }
        None => {
            let mut order = current(&sequence);
            let moved = order.remove(from);
            order.insert(to, moved);
            renumber(&sequence, &order)?
        }
    };
    Ok(Some(store.apply("sequence.move", changes)?))
}

/// Gives clip `id` a new entry and exit in its video.
pub fn trim(
    store: &mut ProjectStore,
    id: OpId,
    source: SourceRange,
) -> Result<Applied, SequenceError> {
    let sequence = Sequence::read(store)?;
    let index = sequence.index_of(id)?;
    let clip = sequence.clips[index];
    sequence.check(clip.asset_id, source)?;
    let before = sequence.stored(id)?;
    let changes = vec![Change::Update {
        before: before.clone(),
        after: changed(before, clip.asset_id, source, clip.rank),
    }];
    Ok(store.apply("sequence.trim", changes)?)
}

/// Splits clip `id` at the instant `at` of its video (item 9).
pub fn split(store: &mut ProjectStore, id: OpId, at: Micros) -> Result<Applied, SequenceError> {
    let sequence = Sequence::read(store)?;
    let index = sequence.index_of(id)?;
    let clip = sequence.clips[index];
    let left = SourceRange::new(clip.source.start, at.max(clip.source.start));
    let right = SourceRange::new(at.min(clip.source.end), clip.source.end);
    if !clip.source.contains(at)
        || sequence.output_length(clip.asset_id, left) < MIN_CLIP
        || sequence.output_length(clip.asset_id, right) < MIN_CLIP
    {
        return Err(SequenceError::InvalidSplit);
    }
    let mut order = current(&sequence);
    order[index].2 = left;
    order.insert(index + 1, (None, clip.asset_id, right));
    let changes = ordered(&sequence, &order)?;
    Ok(store.apply("sequence.split", changes)?)
}

/// Deletes the clips `ids`; the rest close up (ripple).
pub fn delete(store: &mut ProjectStore, ids: &[OpId]) -> Result<Applied, SequenceError> {
    let sequence = Sequence::read(store)?;
    let mut ids = ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    let mut changes = Vec::new();
    for id in &ids {
        changes.push(Change::Delete {
            op: sequence.stored(*id)?.clone(),
        });
    }
    if changes.is_empty() {
        return Err(SequenceError::InvalidRange);
    }
    Ok(store.apply("sequence.delete", changes)?)
}

/// Takes `[start, end)` of sequence time out of the sequence, in one
/// command: the clips at the ends are split or trimmed, the clips inside
/// deleted, and the cuts of the videos stay as they are (item 9).
pub fn cut(store: &mut ProjectStore, start: Micros, end: Micros) -> Result<Applied, SequenceError> {
    let sequence = Sequence::read(store)?;
    let start = start.max(Micros::ZERO);
    let end = end.min(sequence.map.duration());
    if end <= start {
        return Err(SequenceError::InvalidRange);
    }
    // The video instant at a sequence instant inside clip `index`.
    let source_at = |index: usize, at: Micros| -> Option<Micros> {
        let placed = sequence.map.clips().get(index)?;
        let map = sequence.maps.get(&placed.clip.asset_id)?;
        map.to_source(placed.output_start + (at - placed.start))
    };
    let mut order = Vec::new();
    let mut deleted = Vec::new();
    for (index, placed) in sequence.map.clips().iter().enumerate() {
        let clip = placed.clip;
        let kept_before = start > placed.start;
        let kept_after = end < placed.end();
        if placed.end() <= start || placed.start >= end || placed.duration == Micros::ZERO {
            order.push((Some(clip.id), clip.asset_id, clip.source));
            continue;
        }
        let left = kept_before
            .then(|| source_at(index, start))
            .flatten()
            .map(|cut| SourceRange::new(clip.source.start, cut));
        let right = kept_after
            .then(|| source_at(index, end))
            .flatten()
            .map(|cut| SourceRange::new(cut, clip.source.end));
        let long = |range: &SourceRange| sequence.output_length(clip.asset_id, *range) >= MIN_CLIP;
        let left = left.filter(long);
        let right = right.filter(long);
        match (left, right) {
            (Some(left), Some(right)) => {
                order.push((Some(clip.id), clip.asset_id, left));
                order.push((None, clip.asset_id, right));
            }
            (Some(left), None) => order.push((Some(clip.id), clip.asset_id, left)),
            (None, Some(right)) => order.push((Some(clip.id), clip.asset_id, right)),
            (None, None) => deleted.push(clip.id),
        }
    }
    let mut changes = ordered(&sequence, &order)?;
    for id in deleted {
        changes.push(Change::Delete {
            op: sequence.stored(id)?.clone(),
        });
    }
    if changes.is_empty() {
        return Err(SequenceError::InvalidRange);
    }
    Ok(store.apply("sequence.cut", changes)?)
}

/// Sets the transition into clip `id` from the clip before it: one command
/// (ADR 0030, item 4).
pub fn set_transition(
    store: &mut ProjectStore,
    id: OpId,
    transition: Transition,
) -> Result<Applied, SequenceError> {
    if transition.duration <= Micros::ZERO || transition.duration > MAX_TRANSITION {
        return Err(SequenceError::InvalidTransition);
    }
    let sequence = Sequence::read(store)?;
    if sequence.index_of(id)? == 0 {
        return Err(SequenceError::FirstClip);
    }
    entry_changed(
        store,
        &sequence,
        id,
        Some(transition),
        "sequence.transition",
    )
}

/// Takes the transition into clip `id` away: the clips meet in a cut again.
pub fn clear_transition(store: &mut ProjectStore, id: OpId) -> Result<Applied, SequenceError> {
    let sequence = Sequence::read(store)?;
    entry_changed(store, &sequence, id, None, "sequence.transition.clear")
}

fn entry_changed(
    store: &mut ProjectStore,
    sequence: &Sequence,
    id: OpId,
    entry: Option<Transition>,
    label: &str,
) -> Result<Applied, SequenceError> {
    let before = sequence.stored(id)?;
    let clip = sequence.clips[sequence.index_of(id)?];
    let after = Operation {
        params: serde_json::json!(ClipParams {
            rank: clip.rank,
            entry
        }),
        ..before.clone()
    };
    Ok(store.apply(
        label,
        vec![Change::Update {
            before: before.clone(),
            after,
        }],
    )?)
}
