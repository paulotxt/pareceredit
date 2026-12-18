//! Non-destructive edits (docs/ESPECIFICACAO.md section 4).
//!
//! An operation never changes the media: it says what to do with a stretch of
//! the source when the timeline is derived. Times are always those of the
//! original media.

use serde::{Deserialize, Serialize};

use crate::project::AssetId;
use crate::time::Micros;

/// Identifier of an operation inside one project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct OpId(pub i64);

/// `[start, end)` in the time of the original media.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SourceRange {
    pub start: Micros,
    pub end: Micros,
}

impl SourceRange {
    pub const fn new(start: Micros, end: Micros) -> Self {
        Self { start, end }
    }

    pub fn duration(self) -> Micros {
        self.end - self.start
    }

    pub fn is_empty(self) -> bool {
        self.end <= self.start
    }

    pub fn contains(self, time: Micros) -> bool {
        self.start <= time && time < self.end
    }

    /// True when the two ranges share at least one instant.
    pub fn overlaps(self, other: Self) -> bool {
        self.start < other.end && other.start < self.end
    }

    /// The part common to both ranges, if any.
    pub fn intersection(self, other: Self) -> Option<Self> {
        let range = Self::new(self.start.max(other.start), self.end.min(other.end));
        (!range.is_empty()).then_some(range)
    }
}

/// What an operation is attached to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Anchor {
    /// A moment of the media: follows the content and goes away if it is cut.
    Source { asset_id: AssetId, at: Micros },
    /// A transcribed word of a media file.
    Word { asset_id: AssetId, word_id: i64 },
    /// A moment of the edited timeline of a media file: music, logo,
    /// B-roll. The range of such an operation is in output time, not in
    /// source time (ADR 0019, items 1 and 2).
    Timeline { asset_id: AssetId, at: Micros },
    /// A moment of the sequence of several videos: its music. The range is
    /// in sequence time, and the operation belongs to no video (ADR 0025,
    /// item 5).
    Sequence { at: Micros },
}

impl Anchor {
    /// The video the operation belongs to; `None` for the sequence.
    pub fn asset_id(&self) -> Option<AssetId> {
        match *self {
            Self::Source { asset_id, .. }
            | Self::Word { asset_id, .. }
            | Self::Timeline { asset_id, .. } => Some(asset_id),
            Self::Sequence { .. } => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpKind {
    Cut,
    CaptionBlock,
    CaptionStyle,
    AudioChain,
    Volume,
    Ducking,
    Sfx,
    /// A word the user marked as a highlight or an impact (ADR 0017).
    Emphasis,
    Music,
    Overlay,
    Zoom,
    Reframe,
    Lut,
    /// The sound of an external recorder lined up with the video, which
    /// replaces the camera's sound (ADR 0022, item 13).
    ExternalAudio,
    /// The brand kit applied to the video: its name, its folder, the
    /// opener and the closer and the glossary (ADR 0022, items 14 to 19).
    Brand,
    /// A clip of the sequence of several videos: a stretch of one video,
    /// in source time, with its place in the order (ADR 0025, item 1).
    Clip,
}

/// Who created an operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Origin {
    /// A module, in one of its runs. Replaced when the module runs again,
    /// unless the user pinned it.
    Auto { run_id: i64, module: String },
    /// The user. Never touched by a module.
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpState {
    /// Proposed by a module; has no effect until accepted.
    Suggested,
    Accepted,
    /// Refused by the user. Kept so the same region is not suggested again.
    Rejected,
}

/// One edit. `params` holds what is specific to the kind, for example the
/// attenuation of a breath.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Operation {
    pub id: OpId,
    pub kind: OpKind,
    pub anchor: Anchor,
    pub range: SourceRange,
    pub params: serde_json::Value,
    pub origin: Origin,
    pub state: OpState,
    /// Adjusted by hand: a module that runs again leaves it alone.
    pub pinned: bool,
    pub confidence: Option<f32>,
    /// Revision of the project in which the operation last changed.
    pub revision: u64,
}

impl Operation {
    /// Whether a module that runs again may replace this operation: only its
    /// own suggestions and accepted results that the user did not adjust.
    pub fn is_replaceable_by(&self, module: &str) -> bool {
        let same_module =
            matches!(&self.origin, Origin::Auto { module: owner, .. } if owner == module);
        same_module && !self.pinned && self.state != OpState::Rejected
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(start: i64, end: i64) -> SourceRange {
        SourceRange::new(Micros(start), Micros(end))
    }

    #[test]
    fn ranges_are_half_open() {
        let piece = range(10, 20);
        assert!(piece.contains(Micros(10)));
        assert!(!piece.contains(Micros(20)));
        assert!(!piece.overlaps(range(20, 30)));
        assert!(piece.overlaps(range(19, 30)));
        assert_eq!(piece.intersection(range(15, 40)), Some(range(15, 20)));
        assert_eq!(piece.intersection(range(20, 40)), None);
        assert!(range(5, 5).is_empty());
    }

    #[test]
    fn only_unpinned_results_of_the_same_module_are_replaceable() {
        let auto = Operation {
            id: OpId(1),
            kind: OpKind::Cut,
            anchor: Anchor::Source {
                asset_id: AssetId(1),
                at: Micros(0),
            },
            range: range(0, 10),
            params: serde_json::Value::Null,
            origin: Origin::Auto {
                run_id: 1,
                module: "cuts".into(),
            },
            state: OpState::Accepted,
            pinned: false,
            confidence: Some(0.9),
            revision: 1,
        };
        assert!(auto.is_replaceable_by("cuts"));
        assert!(!auto.is_replaceable_by("captions"));
        assert!(!Operation {
            pinned: true,
            ..auto.clone()
        }
        .is_replaceable_by("cuts"));
        assert!(!Operation {
            state: OpState::Rejected,
            ..auto.clone()
        }
        .is_replaceable_by("cuts"));
        assert!(!Operation {
            origin: Origin::Manual,
            ..auto
        }
        .is_replaceable_by("cuts"));
    }

    #[test]
    fn the_stored_form_is_stable() {
        let anchor = Anchor::Source {
            asset_id: AssetId(3),
            at: Micros(1_500_000),
        };
        assert_eq!(
            serde_json::to_string(&anchor).unwrap(),
            r#"{"type":"source","asset_id":3,"at":1500000}"#
        );
        let origin = Origin::Auto {
            run_id: 7,
            module: "cuts".into(),
        };
        assert_eq!(
            serde_json::to_string(&origin).unwrap(),
            r#"{"type":"auto","run_id":7,"module":"cuts"}"#
        );
        assert_eq!(
            serde_json::to_string(&OpKind::CaptionBlock).unwrap(),
            r#""caption_block""#
        );
    }
}
