//! The commands that change the subtitles. Each is one undoable command.

use std::collections::{HashMap, HashSet};

use ae_core::ops::{Anchor, OpId, OpKind, OpState, Operation, Origin, SourceRange};
use ae_core::project::MediaAsset;
use ae_core::time::Micros;
use ae_store::{Applied, Change, ProjectStore};
use ae_subtitles::template::Style;
use ae_subtitles::Template;

use crate::{BlockParams, CaptionsError, StyleParams};

fn caption_ops(
    store: &ProjectStore,
    asset: &MediaAsset,
    kind: OpKind,
) -> Result<Vec<Operation>, CaptionsError> {
    Ok(store
        .operations(Some(asset.id))?
        .into_iter()
        .filter(|op| op.kind == kind)
        .collect())
}

fn params(value: &impl serde::Serialize) -> serde_json::Value {
    // Serialising these plain structs cannot fail.
    serde_json::to_value(value).unwrap_or(serde_json::Value::Null)
}

/// Turns the subtitles of `asset` on with `template`, or changes it.
pub fn set_template(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    template: Template,
) -> Result<Applied, CaptionsError> {
    let changes = template_changes(store, asset, template)?;
    Ok(store.apply("captions.template", changes)?)
}

/// The changes [`set_template`] applies, for a command that does more in
/// the same undo step (a brand kit, ADR 0022, item 16).
pub fn template_changes(
    store: &ProjectStore,
    asset: &MediaAsset,
    template: Template,
) -> Result<Vec<Change>, CaptionsError> {
    template.validate()?;
    let params = params(&StyleParams { template });
    let existing = caption_ops(store, asset, OpKind::CaptionStyle)?;
    let mut changes: Vec<Change> = Vec::new();
    let mut existing = existing.into_iter();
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
                kind: OpKind::CaptionStyle,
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
    // Only one template per asset.
    changes.extend(existing.map(|op| Change::Delete { op }));
    Ok(changes)
}

/// Turns the subtitles of `asset` off. The edited blocks stay, for when
/// they are turned on again.
pub fn disable(store: &mut ProjectStore, asset: &MediaAsset) -> Result<Applied, CaptionsError> {
    let changes = caption_ops(store, asset, OpKind::CaptionStyle)?
        .into_iter()
        .map(|op| Change::Delete { op })
        .collect();
    Ok(store.apply("captions.off", changes)?)
}

/// A block as the user wants it: word ids line by line, and maybe a style.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockEdit {
    pub lines: Vec<Vec<i64>>,
    pub style: Option<Style>,
    /// Kept but not drawn.
    pub hidden: bool,
}

/// Pins `blocks` as given: every edited block that shares a word with them
/// is replaced. One command, so a split or a merge is undone at once.
pub fn set_blocks(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    blocks: Vec<BlockEdit>,
) -> Result<Applied, CaptionsError> {
    let words: HashMap<i64, (Micros, Micros)> = store
        .words(asset.id)?
        .into_iter()
        .map(|word| (word.id.0, (word.start, word.end)))
        .collect();
    let mut seen: HashSet<i64> = HashSet::new();
    let mut inserts = Vec::new();
    for block in blocks {
        let lines: Vec<Vec<i64>> = block
            .lines
            .into_iter()
            .filter(|line| !line.is_empty())
            .collect();
        let ids: Vec<i64> = lines.iter().flatten().copied().collect();
        let Some(&first) = ids.first() else {
            return Err(CaptionsError::EmptyBlock);
        };
        let mut start = Micros(i64::MAX);
        let mut end = Micros(i64::MIN);
        for &id in &ids {
            let &(word_start, word_end) = words.get(&id).ok_or(CaptionsError::UnknownWord(id))?;
            if !seen.insert(id) {
                return Err(CaptionsError::SharedWord(id));
            }
            start = start.min(word_start);
            end = end.max(word_end);
        }
        if let Some(style) = &block.style {
            style.validate()?;
        }
        inserts.push(Operation {
            id: OpId(0),
            kind: OpKind::CaptionBlock,
            anchor: Anchor::Word {
                asset_id: asset.id,
                word_id: first,
            },
            range: SourceRange::new(start, end),
            params: params(&BlockParams {
                lines,
                style: block.style,
                hidden: block.hidden,
            }),
            origin: Origin::Manual,
            state: OpState::Accepted,
            pinned: true,
            confidence: None,
            revision: 0,
        });
    }
    let mut changes: Vec<Change> = Vec::new();
    for op in caption_ops(store, asset, OpKind::CaptionBlock)? {
        let shares = serde_json::from_value::<BlockParams>(op.params.clone())
            .map(|params| params.lines.iter().flatten().any(|id| seen.contains(id)))
            // A block that cannot be read any more is replaced too.
            .unwrap_or(true);
        if shares {
            changes.push(Change::Delete { op });
        }
    }
    changes.extend(inserts.into_iter().map(|op| Change::Insert { op }));
    Ok(store.apply("captions.edit", changes)?)
}

/// Gives an edited block back to the automatic segmentation.
pub fn unpin(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    id: OpId,
) -> Result<Applied, CaptionsError> {
    let op = caption_ops(store, asset, OpKind::CaptionBlock)?
        .into_iter()
        .find(|op| op.id == id)
        .ok_or(CaptionsError::UnknownBlock(id.0))?;
    Ok(store.apply("captions.unpin", vec![Change::Delete { op }])?)
}
