//! Errors and the helpers shared by the operations of the timeline.

use ae_core::ops::{Anchor, OpId, OpKind, OpState, Operation, Origin, SourceRange};
use ae_core::project::MediaAsset;
use ae_core::time::Micros;
use ae_media::MediaError;
use ae_store::{Applied, Change, ProjectStore, StoreError};
use serde::de::DeserializeOwned;
use serde::Serialize;

#[derive(Debug, thiserror::Error)]
pub enum TracksError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Media(#[from] MediaError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("the file {0} is missing: add it again")]
    MissingFile(String),
    #[error("the file {0} changed since it was added: add it again")]
    ChangedFile(String),
    #[error("the file {0} is only in the cloud: download it to this computer first")]
    CloudOnly(String),
    #[error("{0} has no sound to use as music")]
    NoSound(String),
    #[error("{0} has no picture to lay over the video")]
    NoPicture(String),
    #[error("the music {0} ended before its place on the timeline")]
    ShortMusic(String),
    #[error("the operation is not a {0} of this video")]
    NotThisKind(&'static str),
    #[error("two pieces of music cannot overlap on the music track")]
    Overlap,
    #[error("{0}")]
    Invalid(&'static str),
    #[error("the stored {0} cannot be read: {1}")]
    Corrupt(&'static str, String),
    #[error("the voice activity of this video is not analysed yet: the music cannot go down under the speech")]
    NotAnalysed,
    #[error("the voice activity of this video cannot be read: {0}")]
    Analysis(String),
    #[error("the {0} cannot be stored: {1}")]
    Unstorable(&'static str, String),
}

/// The parameters of an operation as stored. Serialising these plain
/// structs does not fail; if it ever did, the error says so instead of
/// storing parameters that could not be read back.
pub(crate) fn json(
    value: &impl Serialize,
    what: &'static str,
) -> Result<serde_json::Value, TracksError> {
    serde_json::to_value(value).map_err(|error| TracksError::Unstorable(what, error.to_string()))
}

/// The parameters of `op`, or an error that says what could not be read.
pub(crate) fn params<T: DeserializeOwned>(
    op: &Operation,
    what: &'static str,
) -> Result<T, TracksError> {
    serde_json::from_value(op.params.clone())
        .map_err(|error| TracksError::Corrupt(what, error.to_string()))
}

/// Whose timeline a track is on: the edited timeline of one video, or the
/// sequence of several videos (ADR 0025, item 18).
#[derive(Debug, Clone, Copy)]
pub enum Track<'a> {
    Video(&'a MediaAsset),
    Sequence,
}

impl<'a> From<&'a MediaAsset> for Track<'a> {
    fn from(asset: &'a MediaAsset) -> Self {
        Self::Video(asset)
    }
}

impl Track<'_> {
    fn anchor(self, at: Micros) -> Anchor {
        match self {
            Self::Video(asset) => Anchor::Timeline {
                asset_id: asset.id,
                at,
            },
            Self::Sequence => Anchor::Sequence { at },
        }
    }
}

/// The operations of the sequence of several videos: its music and its
/// ducking settings, which belong to no video.
pub fn sequence_operations(store: &ProjectStore) -> Result<Vec<Operation>, StoreError> {
    Ok(store
        .operations(None)?
        .into_iter()
        .filter(|op| matches!(op.anchor, Anchor::Sequence { .. }))
        .collect())
}

/// The operations of `kind` on the timeline of `track`.
pub(crate) fn on_timeline<'a>(
    store: &ProjectStore,
    track: impl Into<Track<'a>>,
    kind: OpKind,
) -> Result<Vec<Operation>, StoreError> {
    let operations = match track.into() {
        Track::Video(asset) => store
            .operations(Some(asset.id))?
            .into_iter()
            .filter(|op| matches!(op.anchor, Anchor::Timeline { .. }))
            .collect(),
        Track::Sequence => sequence_operations(store)?,
    };
    Ok(operations
        .into_iter()
        .filter(|op| op.kind == kind)
        .collect())
}

/// The operation `id` of `kind` on the timeline of `track`.
pub(crate) fn find<'a>(
    store: &ProjectStore,
    track: impl Into<Track<'a>>,
    id: OpId,
    kind: OpKind,
    what: &'static str,
) -> Result<Operation, TracksError> {
    on_timeline(store, track, kind)?
        .into_iter()
        .find(|op| op.id == id)
        .ok_or(TracksError::NotThisKind(what))
}

/// A new operation of the user on the timeline of `track`: manual,
/// accepted and pinned, from `start_us` to `end_us` in output time.
pub(crate) fn manual_on_timeline<'a>(
    track: impl Into<Track<'a>>,
    kind: OpKind,
    start_us: i64,
    end_us: i64,
    params: serde_json::Value,
) -> Operation {
    Operation {
        id: OpId(0),
        kind,
        anchor: track.into().anchor(Micros(start_us)),
        range: SourceRange::new(Micros(start_us), Micros(end_us)),
        params,
        origin: Origin::Manual,
        state: OpState::Accepted,
        pinned: true,
        confidence: None,
        revision: 0,
    }
}

/// `before` with a new place on the timeline and new parameters.
pub(crate) fn moved(
    before: &Operation,
    start_us: i64,
    end_us: i64,
    params: serde_json::Value,
) -> Operation {
    let anchor = match before.anchor {
        Anchor::Timeline { asset_id, .. } => Anchor::Timeline {
            asset_id,
            at: Micros(start_us),
        },
        Anchor::Sequence { .. } => Anchor::Sequence {
            at: Micros(start_us),
        },
        other => other,
    };
    Operation {
        anchor,
        range: SourceRange::new(Micros(start_us), Micros(end_us)),
        params,
        pinned: true,
        ..before.clone()
    }
}

pub(crate) fn update(
    store: &mut ProjectStore,
    kind: &str,
    before: Operation,
    after: Operation,
) -> Result<Applied, TracksError> {
    Ok(store.apply(kind, vec![Change::Update { before, after }])?)
}

pub(crate) fn delete(
    store: &mut ProjectStore,
    kind: &str,
    op: Operation,
) -> Result<Applied, TracksError> {
    Ok(store.apply(kind, vec![Change::Delete { op }])?)
}

/// Checks a place on the timeline and in the file: `start_us` not before
/// the timeline, a stretch of at least 0.1 s, `trim_us` inside the file
/// and the stretch no longer than what is left of the file after `trim_us`
/// (`None`: a still picture, as long as wanted).
pub(crate) fn check_span(
    start_us: i64,
    end_us: i64,
    trim_us: i64,
    file_duration_us: Option<i64>,
) -> Result<(), TracksError> {
    if start_us < 0 {
        return Err(TracksError::Invalid("the start is before the timeline"));
    }
    if end_us - start_us < MIN_LENGTH_US {
        return Err(TracksError::Invalid("the piece is shorter than 0.1 s"));
    }
    if trim_us < 0 {
        return Err(TracksError::Invalid(
            "the start inside the file is negative",
        ));
    }
    if let Some(duration) = file_duration_us {
        if end_us - start_us > duration - trim_us {
            return Err(TracksError::Invalid("the piece is longer than the file"));
        }
    }
    Ok(())
}

/// Shortest piece on the timeline.
pub const MIN_LENGTH_US: i64 = 100_000;
