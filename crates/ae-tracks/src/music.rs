//! Pieces of music on the music track (ADR 0019, item 4).

use ae_core::ops::{OpId, OpKind, OpState, Operation};
use ae_store::{Applied, Change, ProjectStore};
use serde::{Deserialize, Serialize};

use crate::beats::BeatGrid;
use crate::common::{self, Track, TracksError};
use crate::reference::FileRef;

pub const MIN_VOLUME_DB: f32 = -40.0;
pub const MAX_VOLUME_DB: f32 = 6.0;
pub const MAX_FADE_MS: u32 = 10_000;
/// Fade every edge of a piece gets, even with the user's fade at zero: a
/// sound cut in the middle of a wave clicks.
pub const EDGE_FADE_US: i64 = 10_000;

const WHAT: &str = "piece of music";

fn yes() -> bool {
    true
}

/// What a `Music` operation keeps besides its place on the timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MusicParams {
    pub file: FileRef,
    /// Where the piece starts inside the file.
    pub trim_us: i64,
    /// Relative to the level of the file.
    pub volume_db: f32,
    #[serde(default)]
    pub fade_in_ms: u32,
    #[serde(default)]
    pub fade_out_ms: u32,
    /// Whether the music goes down under the speech.
    #[serde(default = "yes")]
    pub ducked: bool,
    /// The beat of the file, found when it was added; absent when it has
    /// no steady beat (ADR 0019, item 17).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beats: Option<BeatGrid>,
}

/// A piece of music as it plays: its place in output time and its settings.
#[derive(Debug, Clone, PartialEq)]
pub struct MusicClip {
    pub op: OpId,
    pub start_us: i64,
    pub end_us: i64,
    pub params: MusicParams,
}

impl MusicClip {
    /// Length of the fade in and of the fade out, in microseconds: at least
    /// [`EDGE_FADE_US`], and together no longer than the piece.
    pub fn fades_us(&self) -> (i64, i64) {
        let length = (self.end_us - self.start_us).max(0);
        let fade = |ms: u32| (i64::from(ms) * 1000).max(EDGE_FADE_US);
        let (fade_in, fade_out) = (fade(self.params.fade_in_ms), fade(self.params.fade_out_ms));
        if fade_in + fade_out <= length {
            (fade_in, fade_out)
        } else {
            let share = length as f64 / (fade_in + fade_out) as f64;
            (
                (fade_in as f64 * share) as i64,
                (fade_out as f64 * share) as i64,
            )
        }
    }
}

/// The pieces of music of `operations` that are heard, in time order.
pub fn clips(operations: &[Operation]) -> Result<Vec<MusicClip>, TracksError> {
    let mut clips = operations
        .iter()
        .filter(|op| op.kind == OpKind::Music && op.state == OpState::Accepted)
        .map(|op| {
            Ok(MusicClip {
                op: op.id,
                start_us: op.range.start.0,
                end_us: op.range.end.0,
                params: common::params(op, WHAT)?,
            })
        })
        .collect::<Result<Vec<_>, TracksError>>()?;
    clips.sort_by_key(|clip| clip.start_us);
    Ok(clips)
}

/// Refuses a piece that would overlap another one on the music track.
fn check_free(
    store: &ProjectStore,
    track: Track<'_>,
    except: Option<OpId>,
    start_us: i64,
    end_us: i64,
) -> Result<(), TracksError> {
    let busy = common::on_timeline(store, track, OpKind::Music)?
        .into_iter()
        .filter(|op| Some(op.id) != except && op.state == OpState::Accepted)
        .any(|op| op.range.start.0 < end_us && start_us < op.range.end.0);
    if busy {
        Err(TracksError::Overlap)
    } else {
        Ok(())
    }
}

/// Puts the whole of `file` on the music track at `at_us`.
pub fn add_music<'a>(
    store: &mut ProjectStore,
    track: impl Into<Track<'a>>,
    file: FileRef,
    beats: Option<BeatGrid>,
    at_us: i64,
) -> Result<Applied, TracksError> {
    let track = track.into();
    if !file.has_audio {
        return Err(TracksError::NoSound(file.path));
    }
    let end_us = at_us + file.duration_us;
    common::check_span(at_us, end_us, 0, Some(file.duration_us))?;
    check_free(store, track, None, at_us, end_us)?;
    let params = MusicParams {
        file,
        trim_us: 0,
        volume_db: 0.0,
        fade_in_ms: 0,
        fade_out_ms: 0,
        ducked: true,
        beats,
    };
    let op = common::manual_on_timeline(
        track,
        OpKind::Music,
        at_us,
        end_us,
        common::json(&params, WHAT)?,
    );
    Ok(store.apply("music.add", vec![Change::Insert { op }])?)
}

fn edit(
    store: &mut ProjectStore,
    track: Track<'_>,
    id: OpId,
    kind: &str,
    change: impl FnOnce(&mut MusicParams),
) -> Result<Applied, TracksError> {
    let before = common::find(store, track, id, OpKind::Music, WHAT)?;
    let mut params: MusicParams = common::params(&before, WHAT)?;
    change(&mut params);
    let after = common::moved(
        &before,
        before.range.start.0,
        before.range.end.0,
        common::json(&params, WHAT)?,
    );
    common::update(store, kind, before, after)
}

/// Moves or trims a piece: its place on the timeline and where it starts
/// inside the file. Moving keeps `trim_us`; trimming the start moves both.
pub fn set_music_span<'a>(
    store: &mut ProjectStore,
    track: impl Into<Track<'a>>,
    id: OpId,
    start_us: i64,
    end_us: i64,
    trim_us: i64,
) -> Result<Applied, TracksError> {
    let track = track.into();
    let before = common::find(store, track, id, OpKind::Music, WHAT)?;
    let mut params: MusicParams = common::params(&before, WHAT)?;
    common::check_span(start_us, end_us, trim_us, Some(params.file.duration_us))?;
    check_free(store, track, Some(id), start_us, end_us)?;
    params.trim_us = trim_us;
    let after = common::moved(&before, start_us, end_us, common::json(&params, WHAT)?);
    common::update(store, "music.span", before, after)
}

pub fn set_music_volume<'a>(
    store: &mut ProjectStore,
    track: impl Into<Track<'a>>,
    id: OpId,
    volume_db: f32,
) -> Result<Applied, TracksError> {
    let track = track.into();
    if !volume_db.is_finite() {
        return Err(TracksError::Invalid("the volume is not a number"));
    }
    edit(store, track, id, "music.volume", |params| {
        params.volume_db = volume_db.clamp(MIN_VOLUME_DB, MAX_VOLUME_DB);
    })
}

pub fn set_music_fades<'a>(
    store: &mut ProjectStore,
    track: impl Into<Track<'a>>,
    id: OpId,
    fade_in_ms: u32,
    fade_out_ms: u32,
) -> Result<Applied, TracksError> {
    let track = track.into();
    edit(store, track, id, "music.fades", |params| {
        params.fade_in_ms = fade_in_ms.min(MAX_FADE_MS);
        params.fade_out_ms = fade_out_ms.min(MAX_FADE_MS);
    })
}

pub fn set_music_ducked<'a>(
    store: &mut ProjectStore,
    track: impl Into<Track<'a>>,
    id: OpId,
    ducked: bool,
) -> Result<Applied, TracksError> {
    let track = track.into();
    edit(store, track, id, "music.ducked", |params| {
        params.ducked = ducked
    })
}

pub fn delete_music<'a>(
    store: &mut ProjectStore,
    track: impl Into<Track<'a>>,
    id: OpId,
) -> Result<Applied, TracksError> {
    let track = track.into();
    let op = common::find(store, track, id, OpKind::Music, WHAT)?;
    common::delete(store, "music.delete", op)
}
