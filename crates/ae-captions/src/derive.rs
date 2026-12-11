//! Subtitle blocks derived on read.

use std::collections::{HashMap, HashSet};

use ae_core::ops::{OpId, OpKind, OpState, Operation, SourceRange};
use ae_core::project::MediaAsset;
use ae_core::time::Micros;
use ae_core::timemap::TimeMap;
use ae_core::words::Word;
use ae_cuts::{accepted_cuts, removed_words};
use ae_store::ProjectStore;
use ae_subtitles::segment::{segment, SegmentWord};
use ae_subtitles::template::Style;
use ae_subtitles::{Caption, CaptionWord, Scene, Template};

use crate::{BlockParams, CaptionsError, StyleParams};

/// One block on screen, in output time.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    /// Stable while the block's first word stays: the id of that word.
    pub key: i64,
    /// The operation of a block the user edited; `None` for derived ones.
    pub pinned: Option<OpId>,
    /// Word ids, line by line.
    pub lines: Vec<Vec<i64>>,
    pub caption: Caption,
    /// Deleted from the timeline: listed, but not drawn.
    pub hidden: bool,
}

/// The subtitles of one asset.
#[derive(Debug, Clone, PartialEq)]
pub struct Captions {
    /// The `CaptionStyle` operation that holds the template.
    pub style_op: OpId,
    pub template: Template,
    pub blocks: Vec<Block>,
}

impl Captions {
    /// What the renderer draws.
    pub fn scene(&self) -> Scene {
        Scene {
            template: self.template.clone(),
            captions: self
                .blocks
                .iter()
                .filter(|block| !block.hidden)
                .map(|block| block.caption.clone())
                .collect(),
        }
    }
}

/// A word that survives the cuts, in output time.
struct Kept<'a> {
    word: &'a Word,
    start: i64,
    end: i64,
    after_cut: bool,
}

fn stored<T: serde::de::DeserializeOwned>(operation: &Operation) -> Result<T, CaptionsError> {
    serde_json::from_value(operation.params.clone()).map_err(|error| CaptionsError::Stored {
        id: operation.id.0,
        reason: error.to_string(),
    })
}

/// The template of the asset: the accepted `CaptionStyle` operation, the
/// newest if there were several. `None`: subtitles are off.
fn template(operations: &[Operation]) -> Result<Option<(OpId, Template)>, CaptionsError> {
    let Some(operation) = operations
        .iter()
        .filter(|op| op.kind == OpKind::CaptionStyle && op.state == OpState::Accepted)
        .max_by_key(|op| op.id)
    else {
        return Ok(None);
    };
    let params: StyleParams = stored(operation)?;
    params.template.validate()?;
    Ok(Some((operation.id, params.template)))
}

/// The words heard in the output, with their output times. A word mostly
/// inside a cut is gone, as in the transcript (`removed_words`); one only
/// grazed by a cut keeps the part that is left.
fn kept_words<'a>(words: &'a [Word], operations: &[Operation], map: &TimeMap) -> Vec<Kept<'a>> {
    let removed = removed_words(words, operations);
    let cuts = map.cuts();
    let mut kept: Vec<Kept<'a>> = Vec::new();
    for (word, gone) in words.iter().zip(removed) {
        if gone {
            continue;
        }
        let start = map.to_output_clamped(word.start).0;
        let end = map.to_output_clamped(word.end).0.max(start + 1);
        // A cut between the middle of the previous word and the middle of
        // this one: the picture jumps between them.
        let after_cut = kept.last().is_some_and(|previous| {
            let from = midpoint(previous.word);
            let to = midpoint(word);
            cuts.iter()
                .any(|cut| cut.overlaps(SourceRange::new(from, to)))
        });
        kept.push(Kept {
            word,
            start,
            end,
            after_cut,
        });
    }
    kept
}

fn midpoint(word: &Word) -> Micros {
    Micros(word.start.0 + (word.end.0 - word.start.0) / 2)
}

fn caption_word(kept: &Kept<'_>) -> CaptionWord {
    CaptionWord {
        text: kept.word.text.clone(),
        start_us: kept.start,
        end_us: kept.end,
    }
}

/// A pinned block, with only the words still heard.
struct Pinned {
    op: OpId,
    lines: Vec<Vec<usize>>,
    style: Option<Style>,
    hidden: bool,
}

/// Derives the subtitles of one asset from its words and operations (all of
/// that asset). `Ok(None)` when its subtitles are off.
pub fn derive(
    words: &[Word],
    operations: &[Operation],
    duration: Micros,
) -> Result<Option<Captions>, CaptionsError> {
    let Some((style_op, template)) = template(operations)? else {
        return Ok(None);
    };
    let map = accepted_cuts(operations, duration);
    let kept = kept_words(words, operations, &map);
    let index_of: HashMap<i64, usize> = kept
        .iter()
        .enumerate()
        .map(|(index, kept)| (kept.word.id.0, index))
        .collect();

    // Pinned blocks keep the words they still have. A word claimed by two of
    // them stays with the older one.
    let mut claimed: HashSet<usize> = HashSet::new();
    let mut pinned: Vec<Pinned> = Vec::new();
    let mut pinned_ops: Vec<&Operation> = operations
        .iter()
        .filter(|op| op.kind == OpKind::CaptionBlock && op.state == OpState::Accepted)
        .collect();
    pinned_ops.sort_by_key(|op| op.id);
    for operation in pinned_ops {
        let params: BlockParams = stored(operation)?;
        let lines: Vec<Vec<usize>> = params
            .lines
            .iter()
            .map(|line| {
                line.iter()
                    .filter_map(|id| index_of.get(id).copied())
                    .filter(|index| claimed.insert(*index))
                    .collect::<Vec<_>>()
            })
            .filter(|line| !line.is_empty())
            .collect();
        if !lines.is_empty() {
            pinned.push(Pinned {
                op: operation.id,
                lines,
                style: params.style,
                hidden: params.hidden,
            });
        }
    }

    let mut blocks: Vec<Block> = pinned
        .iter()
        .map(|block| {
            let first = &kept[block.lines[0][0]];
            let last = block
                .lines
                .iter()
                .flatten()
                .map(|&index| kept[index].end)
                .max();
            Block {
                key: first.word.id.0,
                pinned: Some(block.op),
                lines: block
                    .lines
                    .iter()
                    .map(|line| line.iter().map(|&index| kept[index].word.id.0).collect())
                    .collect(),
                caption: Caption {
                    start_us: block
                        .lines
                        .iter()
                        .flatten()
                        .map(|&index| kept[index].start)
                        .min()
                        .unwrap_or(first.start),
                    end_us: last.unwrap_or(first.end),
                    lines: block
                        .lines
                        .iter()
                        .map(|line| {
                            line.iter()
                                .map(|&index| caption_word(&kept[index]))
                                .collect()
                        })
                        .collect(),
                    style: block.style.clone(),
                },
                hidden: block.hidden,
            }
        })
        .collect();

    // The other words, in runs between the pinned ones: each run is cut into
    // blocks by itself, so the pinned blocks are fixed borders.
    let mut run: Vec<usize> = Vec::new();
    for index in 0..=kept.len() {
        if index < kept.len() && !claimed.contains(&index) {
            run.push(index);
            continue;
        }
        if run.is_empty() {
            continue;
        }
        let input: Vec<SegmentWord> = run
            .iter()
            .map(|&index| SegmentWord {
                text: kept[index].word.text.clone(),
                start_us: kept[index].start,
                end_us: kept[index].end,
                after_cut: kept[index].after_cut,
            })
            .collect();
        for piece in segment(&input, &template.segmentation) {
            let mut caption = piece.caption(&input);
            caption.style = None;
            let lines: Vec<Vec<i64>> = piece
                .lines
                .iter()
                .map(|line| line.clone().map(|at| kept[run[at]].word.id.0).collect())
                .collect();
            blocks.push(Block {
                key: kept[run[piece.words.start]].word.id.0,
                pinned: None,
                lines,
                caption,
                hidden: false,
            });
        }
        run.clear();
    }

    // In time order; pinned blocks get the minimum duration too, and no
    // block runs into the next one.
    blocks.sort_by_key(|block| (block.caption.start_us, block.key));
    let min_us = template.segmentation.min_duration_us();
    for index in 0..blocks.len() {
        let next = blocks.get(index + 1).map(|next| next.caption.start_us);
        let block = &mut blocks[index];
        if block.pinned.is_some() {
            block.caption.end_us = block.caption.end_us.max(block.caption.start_us + min_us);
        }
        if let Some(next) = next {
            block.caption.end_us = block
                .caption
                .end_us
                .min(next)
                .max(block.caption.start_us + 1);
        }
    }
    Ok(Some(Captions {
        style_op,
        template,
        blocks,
    }))
}

/// The subtitles of `asset` as the project holds them now.
pub fn captions(
    store: &ProjectStore,
    asset: &MediaAsset,
) -> Result<Option<Captions>, CaptionsError> {
    let words = store.words(asset.id)?;
    let operations = store.operations(Some(asset.id))?;
    derive(&words, &operations, asset.probe.duration)
}
