//! Effects and marked words as operations of the project (ADR 0017, items 7
//! and 8), and where the effects land in the output.

use std::collections::HashMap;

use ae_core::ops::{Anchor, OpId, OpKind, OpState, Operation, Origin, SourceRange};
use ae_core::project::MediaAsset;
use ae_core::time::Micros;
use ae_core::words::Word;
use ae_cuts::{accepted_cuts, removed_words};
use ae_store::{Applied, Change, ProjectStore, StoreError};
use serde::{Deserialize, Serialize};

/// Quietest and loudest volume of an effect, in dB relative to the library.
pub const MIN_VOLUME_DB: f32 = -40.0;
pub const MAX_VOLUME_DB: f32 = 6.0;

#[derive(Debug, thiserror::Error)]
pub enum EffectsError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("the operation is not a sound effect of this video")]
    NotAnEffect,
    #[error("the word is not in the transcript of this video")]
    UnknownWord,
    #[error("the moment is outside the video")]
    OutsideMedia,
    #[error("the stored effect cannot be read: {0}")]
    Corrupt(String),
}

/// What a `Sfx` operation keeps besides its anchor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SfxParams {
    /// Id of the sound: `whoosh-2`, or `user-<hash>` for an imported one.
    pub sound: String,
    /// Relative to the library level.
    pub volume_db: f32,
    /// Start of the effect relative to its anchor.
    #[serde(default)]
    pub offset_us: i64,
    /// Part of the sound played: from `trim_start_us`, for `length_us` when
    /// given (the rest of the sound otherwise).
    #[serde(default)]
    pub trim_start_us: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_us: Option<i64>,
    /// A disabled effect stays in the project and is not heard.
    pub enabled: bool,
    /// The trigger that suggested it, for the engine to remember refusals.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmphasisLevel {
    /// A pop on the word.
    Highlight,
    /// A bass hit on the word.
    Impact,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmphasisParams {
    pub level: EmphasisLevel,
}

pub(crate) fn params_of(operation: &Operation) -> Result<SfxParams, EffectsError> {
    serde_json::from_value(operation.params.clone())
        .map_err(|error| EffectsError::Corrupt(format!("effect {}: {error}", operation.id.0)))
}

fn json(params: &SfxParams) -> serde_json::Value {
    serde_json::to_value(params).unwrap_or(serde_json::Value::Null)
}

/// The effects and marks of `asset`.
pub fn own_operations(
    store: &ProjectStore,
    asset: &MediaAsset,
) -> Result<Vec<Operation>, StoreError> {
    Ok(store
        .operations(Some(asset.id))?
        .into_iter()
        .filter(|operation| matches!(operation.kind, OpKind::Sfx | OpKind::Emphasis))
        .collect())
}

/// Where an effect is anchored in the source, before the cuts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Word(i64),
    Source(Micros),
}

fn anchor_of(
    asset: &MediaAsset,
    words: &[Word],
    place: Place,
) -> Result<(Anchor, SourceRange), EffectsError> {
    match place {
        Place::Word(word_id) => {
            let word = words
                .iter()
                .find(|word| word.id.0 == word_id)
                .ok_or(EffectsError::UnknownWord)?;
            Ok((
                Anchor::Word {
                    asset_id: asset.id,
                    word_id,
                },
                word.range(),
            ))
        }
        Place::Source(at) => {
            if at < Micros::ZERO || at >= asset.probe.duration {
                return Err(EffectsError::OutsideMedia);
            }
            Ok((
                Anchor::Source {
                    asset_id: asset.id,
                    at,
                },
                SourceRange::new(at, at + Micros(1)),
            ))
        }
    }
}

/// Places `sound` by hand: a manual, pinned and accepted effect.
pub fn add_effect(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    place: Place,
    sound: &str,
    volume_db: f32,
) -> Result<Applied, EffectsError> {
    let words = store.words(asset.id)?;
    let (anchor, range) = anchor_of(asset, &words, place)?;
    let params = SfxParams {
        sound: sound.to_owned(),
        volume_db: volume_db.clamp(MIN_VOLUME_DB, MAX_VOLUME_DB),
        offset_us: 0,
        trim_start_us: 0,
        length_us: None,
        enabled: true,
        trigger: None,
    };
    let op = Operation {
        id: OpId(0),
        kind: OpKind::Sfx,
        anchor,
        range,
        params: json(&params),
        origin: Origin::Manual,
        state: OpState::Accepted,
        pinned: true,
        confidence: None,
        revision: 0,
    };
    Ok(store.apply("effects.add", vec![Change::Insert { op }])?)
}

fn effect(store: &ProjectStore, asset: &MediaAsset, id: OpId) -> Result<Operation, EffectsError> {
    own_operations(store, asset)?
        .into_iter()
        .find(|operation| operation.id == id && operation.kind == OpKind::Sfx)
        .ok_or(EffectsError::NotAnEffect)
}

/// Changes one effect: what `change` does to its parameters. The effect is
/// then the user's: pinned, and never replaced by the engine.
fn edit(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    id: OpId,
    kind: &str,
    change: impl FnOnce(&mut SfxParams),
) -> Result<Applied, EffectsError> {
    let before = effect(store, asset, id)?;
    let mut params = params_of(&before)?;
    change(&mut params);
    let after = Operation {
        params: json(&params),
        pinned: true,
        ..before.clone()
    };
    Ok(store.apply(kind, vec![Change::Update { before, after }])?)
}

pub fn set_enabled(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    id: OpId,
    enabled: bool,
) -> Result<Applied, EffectsError> {
    edit(store, asset, id, "effects.enable", |params| {
        params.enabled = enabled
    })
}

/// Plays another sound in the same place.
pub fn replace_sound(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    id: OpId,
    sound: &str,
) -> Result<Applied, EffectsError> {
    edit(store, asset, id, "effects.replace", |params| {
        params.sound = sound.to_owned();
        params.trim_start_us = 0;
        params.length_us = None;
    })
}

pub fn set_volume(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    id: OpId,
    volume_db: f32,
) -> Result<Applied, EffectsError> {
    edit(store, asset, id, "effects.volume", |params| {
        params.volume_db = volume_db.clamp(MIN_VOLUME_DB, MAX_VOLUME_DB);
    })
}

/// Moves an effect relative to its anchor and trims the part of the sound
/// it plays.
pub fn set_timing(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    id: OpId,
    offset_us: i64,
    trim_start_us: i64,
    length_us: Option<i64>,
) -> Result<Applied, EffectsError> {
    edit(store, asset, id, "effects.timing", |params| {
        params.offset_us = offset_us;
        params.trim_start_us = trim_start_us.max(0);
        params.length_us = length_us.map(|length| length.max(1));
    })
}

/// Accepts a suggested effect, refuses it, or puts it back to undecided.
///
/// Accepting is a decision of the user, so it pins the effect: the next run
/// of the engine keeps it as it is (docs/ESPECIFICACAO.md §5, reprocessing
/// replaces only what is not pinned). What the automatic mode accepted is
/// not pinned and is replaced by the next run. A refused effect is not
/// replaced either, and its trigger is not suggested again; putting an
/// effect back to undecided unpins it.
pub fn set_state(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    id: OpId,
    state: OpState,
) -> Result<Applied, EffectsError> {
    let before = effect(store, asset, id)?;
    let pinned = state == OpState::Accepted;
    // Accepting what the automatic mode accepted still pins it: the user
    // keeps it.
    if before.state == state && before.pinned == pinned {
        return Ok(store.apply("effects.state", Vec::new())?);
    }
    let after = Operation {
        state,
        pinned,
        ..before.clone()
    };
    Ok(store.apply("effects.state", vec![Change::Update { before, after }])?)
}

/// Deletes an effect the user placed. A suggestion is refused instead, so
/// the engine remembers it.
pub fn delete_effect(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    id: OpId,
) -> Result<Applied, EffectsError> {
    let op = effect(store, asset, id)?;
    if matches!(op.origin, Origin::Auto { .. }) {
        let after = Operation {
            state: OpState::Rejected,
            ..op.clone()
        };
        return Ok(store.apply("effects.refuse", vec![Change::Update { before: op, after }])?);
    }
    Ok(store.apply("effects.delete", vec![Change::Delete { op }])?)
}

/// Marks a word as a highlight or an impact, or clears its mark.
pub fn mark_word(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    word_id: i64,
    level: Option<EmphasisLevel>,
) -> Result<Applied, EffectsError> {
    let words = store.words(asset.id)?;
    let (anchor, range) = anchor_of(asset, &words, Place::Word(word_id))?;
    let current = own_operations(store, asset)?.into_iter().find(|operation| {
        operation.kind == OpKind::Emphasis
            && matches!(operation.anchor, Anchor::Word { word_id: id, .. } if id == word_id)
    });
    let change = match (current, level) {
        (Some(op), None) => Change::Delete { op },
        (Some(before), Some(level)) => Change::Update {
            after: Operation {
                params: serde_json::to_value(EmphasisParams { level })
                    .unwrap_or(serde_json::Value::Null),
                ..before.clone()
            },
            before,
        },
        (None, Some(level)) => Change::Insert {
            op: Operation {
                id: OpId(0),
                kind: OpKind::Emphasis,
                anchor,
                range,
                params: serde_json::to_value(EmphasisParams { level })
                    .unwrap_or(serde_json::Value::Null),
                origin: Origin::Manual,
                state: OpState::Accepted,
                pinned: true,
                confidence: None,
                revision: 0,
            },
        },
        (None, None) => return Ok(store.apply("effects.mark", Vec::new())?),
    };
    Ok(store.apply("effects.mark", vec![change])?)
}

/// The marked words of an edit: word id and level. Fails on a mark that
/// cannot be read: dropping it would lose the user's mark in silence.
pub fn marks(operations: &[Operation]) -> Result<Vec<(i64, EmphasisLevel)>, EffectsError> {
    let mut out = Vec::new();
    for operation in operations.iter().filter(|operation| {
        operation.kind == OpKind::Emphasis && operation.state == OpState::Accepted
    }) {
        let Anchor::Word { word_id, .. } = operation.anchor else {
            return Err(EffectsError::Corrupt(format!(
                "mark {}: not anchored on a word",
                operation.id.0
            )));
        };
        let params: EmphasisParams = serde_json::from_value(operation.params.clone())
            .map_err(|error| EffectsError::Corrupt(format!("mark {}: {error}", operation.id.0)))?;
        out.push((word_id, params.level));
    }
    Ok(out)
}

/// An effect of the edit, in output time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Projected {
    pub op: OpId,
    pub state: OpState,
    pub manual: bool,
    pub sound: String,
    /// Output time where the effect starts.
    pub start_us: i64,
    /// Part of the sound played.
    pub trim_start_us: i64,
    pub length_us: i64,
    pub volume_db: f32,
    pub enabled: bool,
    /// The sound is not in the library (an imported sound whose copy is
    /// gone, a project from another machine): nothing can be played, and
    /// exporting it is an error that names the sound.
    #[serde(default)]
    pub missing: bool,
}

/// Where each effect of the edit plays in the output, given how long each
/// sound is. An effect whose word is cut, or whose moment is cut, has no
/// place and is left out; it comes back when the cut is undone. Rejected
/// effects are left out too. An effect whose sound is not in `durations` is
/// kept, marked [`Projected::missing`], with no length.
pub fn project(
    words: &[Word],
    operations: &[Operation],
    duration: Micros,
    durations: &HashMap<String, i64>,
) -> Result<Vec<Projected>, EffectsError> {
    let map = accepted_cuts(operations, duration);
    let removed = removed_words(words, operations);
    let word_at: HashMap<i64, (usize, &Word)> = words
        .iter()
        .enumerate()
        .map(|(index, word)| (word.id.0, (index, word)))
        .collect();
    let mut out = Vec::new();
    for operation in operations {
        if operation.kind != OpKind::Sfx || operation.state == OpState::Rejected {
            continue;
        }
        let params = params_of(operation)?;
        let sound_length = durations.get(&params.sound).copied();
        let source = match operation.anchor {
            Anchor::Word { word_id, .. } => {
                let Some(&(index, word)) = word_at.get(&word_id) else {
                    continue;
                };
                if removed.get(index).copied().unwrap_or(true) {
                    continue;
                }
                word.start
            }
            Anchor::Source { at, .. } => at,
            Anchor::Timeline { .. } | Anchor::Sequence { .. } => continue,
        };
        let Some(output) = map.to_output(source) else {
            continue;
        };
        let (trim_start, length) = match sound_length {
            Some(sound_length) => {
                let trim_start = params.trim_start_us.clamp(0, sound_length);
                let length = params
                    .length_us
                    .unwrap_or(sound_length)
                    .min(sound_length - trim_start);
                if length <= 0 {
                    continue;
                }
                (trim_start, length)
            }
            None => {
                tracing::warn!(op = operation.id.0, sound = %params.sound, "effect with a missing sound");
                (0, 0)
            }
        };
        out.push(Projected {
            op: operation.id,
            state: operation.state,
            manual: matches!(operation.origin, Origin::Manual),
            sound: params.sound,
            start_us: (output.0 + params.offset_us).max(0),
            trim_start_us: trim_start,
            length_us: length,
            volume_db: params.volume_db,
            enabled: params.enabled,
            missing: sound_length.is_none(),
        });
    }
    out.sort_by_key(|effect| (effect.start_us, effect.op));
    Ok(out)
}
