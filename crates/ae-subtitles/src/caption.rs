//! A subtitle block ready to be drawn: its lines of words, all times in the
//! output (edited) timeline, in microseconds.

use serde::{Deserialize, Serialize};

use crate::template::{Style, Template};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct CaptionWord {
    pub text: String,
    pub start_us: i64,
    pub end_us: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct Caption {
    pub start_us: i64,
    pub end_us: i64,
    /// The lines of the block, top to bottom. Line breaks are decided by the
    /// segmenter, never by the renderer, so every output agrees on them.
    pub lines: Vec<Vec<CaptionWord>>,
    /// Style of this block only, replacing the template's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<Style>,
}

impl Caption {
    /// All words of the block in reading order.
    pub fn words(&self) -> impl Iterator<Item = &CaptionWord> {
        self.lines.iter().flatten()
    }

    /// The text of the block, one line per line.
    pub fn text(&self) -> String {
        self.lines
            .iter()
            .map(|line| {
                line.iter()
                    .map(|word| word.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Whether the block is on screen at `at_us`.
    pub fn shows_at(&self, at_us: i64) -> bool {
        self.start_us <= at_us && at_us < self.end_us
    }
}

/// Everything the renderer needs for a video: the template and the blocks,
/// sorted by start time and not overlapping.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct Scene {
    pub template: Template,
    pub captions: Vec<Caption>,
}

impl Scene {
    /// The block on screen at `at_us`, if any.
    pub fn caption_at(&self, at_us: i64) -> Option<&Caption> {
        self.index_at(at_us)
            .and_then(|index| self.captions.get(index))
    }

    /// Index of the block on screen at `at_us`, if any.
    pub(crate) fn index_at(&self, at_us: i64) -> Option<usize> {
        let after = self
            .captions
            .partition_point(|caption| caption.start_us <= at_us);
        after
            .checked_sub(1)
            .filter(|&index| self.captions[index].shows_at(at_us))
    }
}
