//! The subtitle blocks of a project (docs/ESPECIFICACAO.md section 9.4).
//!
//! The project stores only what the user decided: the template of an asset
//! (one `CaptionStyle` operation) and the blocks the user edited (pinned
//! `CaptionBlock` operations, word ids per line). Every other block is
//! derived on read from the words that survive the accepted cuts, so a
//! change to the cuts updates them, while the pinned ones keep their words
//! (docs/adr/0014-decisoes-da-sprint-4.md).
//!
//! [`derive`] is the one place that turns a project into the [`Scene`] the
//! renderer draws: the preview and the export both go through it.

mod commands;
mod derive;
mod fonts;

pub use commands::{disable, set_blocks, set_template, template_changes, unpin, BlockEdit};
pub use derive::{captions, derive, Block, Captions};
pub use fonts::{all_fonts, import_font, imported_fonts, FontsError, ImportedFont};

use ae_subtitles::template::Style;
use ae_subtitles::{Template, TemplateError};
use serde::{Deserialize, Serialize};

/// What a `CaptionStyle` operation holds: the whole template, so the edits
/// made in the style panel stay even if a built-in template changes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StyleParams {
    pub template: Template,
}

/// What a pinned `CaptionBlock` operation holds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlockParams {
    /// Word ids, line by line. Ids and not a range: words are ordered by
    /// time, and their ids need not follow that order.
    pub lines: Vec<Vec<i64>>,
    /// Replaces the template style for this block.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<Style>,
    /// Deleted from the timeline: kept, so undo and unpin bring it back,
    /// but neither the preview nor the export draws it
    /// (docs/adr/0019-decisoes-da-sprint-8.md, item 16).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum CaptionsError {
    #[error(transparent)]
    Store(#[from] ae_store::StoreError),
    #[error("the subtitle template is not valid: {0}")]
    Template(#[from] TemplateError),
    #[error("the subtitles of operation {id} could not be read: {reason}")]
    Stored { id: i64, reason: String },
    #[error("word {0} is not in the transcript of this media")]
    UnknownWord(i64),
    #[error("a subtitle block needs at least one word")]
    EmptyBlock,
    #[error("word {0} is in two of the edited blocks")]
    SharedWord(i64),
    #[error("operation {0} is not a subtitle block of this media")]
    UnknownBlock(i64),
}
