//! The run of the engine over one video: the triggers of the edit (scenes,
//! caption blocks, marked words) taken to the output, placed by
//! [`crate::place::place`], and stored as operations of the module
//! [`EFFECTS_MODULE`] (ADR 0017, items 9 to 11).

use std::collections::{BTreeSet, HashMap};

use ae_core::ops::{Anchor, OpId, OpKind, OpState, Operation, Origin, SourceRange};
use ae_core::project::{AssetId, MediaAsset};
use ae_core::time::Micros;
use ae_core::timemap::TimeMap;
use ae_core::words::Word;
use ae_cuts::{accepted_cuts, removed_words};
use ae_store::{Applied, Change, ProjectStore};
use serde::{Deserialize, Serialize};

use crate::place::{place, Fixed, Intensity, Placement, Sound, Trigger, TriggerKind};
use crate::project::{marks, params_of, project, EffectsError, EmphasisLevel, SfxParams};

/// The `module` of the operations the engine makes.
pub const EFFECTS_MODULE: &str = "effects";

/// How the suggestions reach the edit (ADR 0017, item 11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// The effects go in accepted.
    Automatic,
    /// The effects go in to be accepted or refused.
    #[default]
    Suggestions,
    /// The engine does not run; effects are placed by hand.
    Manual,
}

/// A caption block appearing on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockEntry {
    /// Id of the first word of the block (what keys the block).
    pub first_word: i64,
    /// Output time where the block appears.
    pub start_us: i64,
}

/// What the engine reads besides the project. Times of `scenes` and
/// `speech` are in the source; `blocks` are already in the output, as the
/// captions derive them.
#[derive(Debug, Clone, Copy)]
pub struct Context<'a> {
    pub scenes: &'a [Micros],
    pub speech: &'a [SourceRange],
    pub blocks: &'a [BlockEntry],
    /// Whether the template animates the entry of a block (click) or not
    /// (whoosh).
    pub animated_entry: bool,
    /// The built-in sounds the engine chooses from.
    pub library: &'a [Sound],
    /// Length of every sound an effect of the edit may use, imported ones
    /// included: where the effects already in the edit are.
    pub durations: &'a HashMap<String, i64>,
    pub intensity: Intensity,
    pub mode: Mode,
}

/// What has to change for the new suggestions to take the place of the old.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Replacement {
    pub delete: Vec<Operation>,
    pub insert: Vec<Operation>,
}

/// The source ranges of `speech` that survive the cuts, in output time,
/// sorted and disjoint.
pub fn speech_in_output(map: &TimeMap, speech: &[SourceRange]) -> Vec<(i64, i64)> {
    let mut out: Vec<(i64, i64)> = Vec::new();
    for range in speech {
        for piece in map.pieces() {
            let Some(common) = piece.source.intersection(*range) else {
                continue;
            };
            let start = piece.output_start.0 + (common.start - piece.source.start).0;
            let end = start + common.duration().0;
            if end <= start {
                continue;
            }
            out.push((start, end));
        }
    }
    out.sort_unstable();
    // Pieces of neighbouring ranges meet where a cut joined them.
    let mut merged: Vec<(i64, i64)> = Vec::new();
    for (start, end) in out {
        match merged.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => merged.push((start, end)),
        }
    }
    merged
}

/// Where a trigger lives in the source: the anchor its effect keeps, so it
/// follows later cuts.
#[derive(Debug, Clone, Copy)]
struct Anchored {
    anchor: Anchor,
    range: SourceRange,
    /// Output time of the anchor; the effect is stored as an offset from it.
    output_us: i64,
}

/// The trigger an effect was placed for; `None` for one placed by hand.
fn trigger_key_of(operation: &Operation) -> Result<Option<String>, EffectsError> {
    Ok(params_of(operation)?.trigger)
}

/// One video of the project, as the engine sees it.
#[derive(Debug, Clone, Copy)]
pub struct Video<'a> {
    pub asset_id: AssetId,
    pub words: &'a [Word],
    /// Every operation of the video.
    pub operations: &'a [Operation],
    pub duration: Micros,
}

/// The triggers of the edit, in output time, with where each one is anchored.
fn triggers(
    video: &Video<'_>,
    context: &Context<'_>,
    map: &TimeMap,
) -> Result<Vec<(Trigger, Anchored)>, EffectsError> {
    let input = video;
    let removed = removed_words(input.words, input.operations);
    let kept_word = |word_id: i64| {
        input
            .words
            .iter()
            .enumerate()
            .find(|(_, word)| word.id.0 == word_id)
            .filter(|(index, _)| !removed.get(*index).copied().unwrap_or(true))
            .map(|(_, word)| word)
    };
    let on_word = |word: &Word| {
        map.to_output(word.start).map(|output| Anchored {
            anchor: Anchor::Word {
                asset_id: word.asset_id,
                word_id: word.id.0,
            },
            range: word.range(),
            output_us: output.0,
        })
    };
    let mut out = Vec::new();
    for (word_id, level) in marks(input.operations)? {
        let Some(origin) = kept_word(word_id).and_then(on_word) else {
            continue;
        };
        let kind = match level {
            EmphasisLevel::Highlight => TriggerKind::Highlight,
            EmphasisLevel::Impact => TriggerKind::Impact,
        };
        out.push((
            Trigger {
                kind,
                at_us: origin.output_us,
                key: format!("word:{word_id}"),
            },
            origin,
        ));
    }
    for block in context.blocks {
        // Anchored on its first word: the effect is stored as an offset from
        // where that word is heard, so a block that appears a little before
        // it keeps its place.
        let Some(origin) = kept_word(block.first_word).and_then(on_word) else {
            continue;
        };
        out.push((
            Trigger {
                kind: TriggerKind::BlockEntry {
                    animated: context.animated_entry,
                },
                at_us: block.start_us,
                key: format!("block:{}", block.first_word),
            },
            origin,
        ));
    }
    for &scene in context.scenes {
        // A cut at the very start is not a change of scene.
        if scene <= Micros::ZERO || scene >= input.duration {
            continue;
        }
        let Some(output) = map.to_output(scene) else {
            continue;
        };
        let origin = Anchored {
            anchor: Anchor::Source {
                asset_id: video.asset_id,
                at: scene,
            },
            range: SourceRange::new(scene, scene + Micros(1)),
            output_us: output.0,
        };
        out.push((
            Trigger {
                kind: TriggerKind::Scene,
                at_us: output.0,
                key: format!("scene:{}", scene.0),
            },
            origin,
        ));
    }
    Ok(out)
}

/// The engine over one video: which old results of the engine go, and which
/// new effects come in.
///
/// - Old results of the engine (automatic and not pinned, suggested or
///   accepted by the automatic mode) are replaced, as docs/ESPECIFICACAO.md
///   §5 asks of reprocessing: another intensity or mode really changes them.
/// - What the user decided stays: an effect the user accepted is pinned
///   ([`crate::project::set_state`]), and a refused one is remembered by its
///   trigger, which is not suggested again. Pinned effects keep their
///   triggers too.
/// - The effects that stay (placed by hand, pinned, refused) are room the
///   new ones must respect: budget, interval and repetition count them.
/// - In [`Mode::Manual`] the engine does not run: nothing is suggested, the
///   pending suggestions are taken away and what the automatic mode
///   accepted stays.
///
/// Fails when an effect that stays, or a mark, cannot be read: placing
/// around effects that were left out would break the rules, and a refusal
/// that cannot be read would let its trigger come back.
pub fn suggestions(
    video: &Video<'_>,
    context: &Context<'_>,
    run_id: i64,
) -> Result<Replacement, EffectsError> {
    let input = video;
    let own: Vec<&Operation> = input
        .operations
        .iter()
        .filter(|operation| operation.kind == OpKind::Sfx)
        .collect();
    if context.mode == Mode::Manual {
        return Ok(Replacement {
            delete: own
                .iter()
                .filter(|operation| {
                    operation.is_replaceable_by(EFFECTS_MODULE)
                        && operation.state == OpState::Suggested
                })
                .map(|operation| (*operation).clone())
                .collect(),
            insert: Vec::new(),
        });
    }
    let replaceable = |operation: &Operation| operation.is_replaceable_by(EFFECTS_MODULE);
    let (old, kept): (Vec<&Operation>, Vec<&Operation>) =
        own.iter().partition(|operation| replaceable(operation));
    let delete: Vec<Operation> = old.iter().map(|op| (*op).clone()).collect();
    // Triggers the user already answered: refused or pinned.
    let mut taken = BTreeSet::new();
    for operation in &kept {
        if let Some(key) = trigger_key_of(operation)? {
            taken.insert(key);
        }
    }

    let map = accepted_cuts(input.operations, input.duration);
    let speech = speech_in_output(&map, context.speech);
    // Where the effects that stay are heard.
    let staying: Vec<Operation> = input
        .operations
        .iter()
        .filter(|operation| !(operation.kind == OpKind::Sfx && replaceable(operation)))
        .cloned()
        .collect();
    let fixed: Vec<Fixed> = project(input.words, &staying, input.duration, context.durations)?
        .into_iter()
        .filter(|effect| effect.enabled)
        .map(|effect| Fixed {
            start_us: effect.start_us,
            sound_id: effect.sound,
        })
        .collect();

    let found = triggers(video, context, &map)?;
    let (plain, origins): (Vec<Trigger>, Vec<Anchored>) = found.into_iter().unzip();
    let origin_of: HashMap<&str, Anchored> = plain
        .iter()
        .zip(origins)
        .map(|(trigger, origin)| (trigger.key.as_str(), origin))
        .collect();
    let placements = place(
        &plain,
        &speech,
        context.library,
        &fixed,
        context.intensity,
        &taken,
    );

    let insert = placements
        .into_iter()
        .filter_map(|placement| {
            let origin = *origin_of.get(placement.key.as_str())?;
            Some(operation_for(&placement, origin, context.mode, run_id))
        })
        .collect();
    Ok(Replacement { delete, insert })
}

fn operation_for(placement: &Placement, origin: Anchored, mode: Mode, run_id: i64) -> Operation {
    let params = SfxParams {
        sound: placement.sound_id.clone(),
        volume_db: placement.volume_db,
        offset_us: placement.start_us - origin.output_us,
        trim_start_us: 0,
        length_us: None,
        enabled: true,
        trigger: Some(placement.key.clone()),
    };
    let state = if mode == Mode::Automatic {
        OpState::Accepted
    } else {
        OpState::Suggested
    };
    Operation {
        id: OpId(0),
        kind: OpKind::Sfx,
        anchor: origin.anchor,
        range: origin.range,
        params: serde_json::to_value(&params).unwrap_or(serde_json::Value::Null),
        origin: Origin::Auto {
            run_id,
            module: EFFECTS_MODULE.to_owned(),
        },
        state,
        pinned: false,
        confidence: None,
        revision: 0,
    }
}

/// Runs the engine for `asset` and stores the result as one command, which
/// one undo takes back.
pub fn suggest_effects(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    context: &Context<'_>,
) -> Result<Applied, EffectsError> {
    // The run is named after the revision it will create.
    let run_id = i64::try_from(store.revision()? + 1).unwrap_or(i64::MAX);
    let words = store.words(asset.id)?;
    let operations = store.operations(Some(asset.id))?;
    let video = Video {
        asset_id: asset.id,
        words: &words,
        operations: &operations,
        duration: asset.probe.duration,
    };
    let replacement = suggestions(&video, context, run_id)?;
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
    Ok(store.apply("effects.suggest", changes)?)
}
