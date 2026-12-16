//! The sequence of several videos (docs/adr/0025-decisoes-da-sprint-13.md):
//! what the timeline shows of it and the commands that edit it. Every
//! command is one step of the undo history of the project.

use ae_core::ops::{OpId, SourceRange};
use ae_core::project::{AssetId, MediaAsset};
use ae_core::time::Micros;
use ae_sequence::{Sequence, SequenceError};
use ae_store::ProjectStore;
use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::dto::{CommandError, ErrorCode};
use crate::state::AppState;

/// One clip, in the order of the sequence.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ClipView {
    pub id: u32,
    pub asset_id: u32,
    /// Entry and exit in the time of the video, in microseconds.
    pub start_us: f64,
    pub end_us: f64,
    /// Where the clip starts in the sequence, and how long it lasts there,
    /// once the cuts of its video are closed; in microseconds.
    pub at_us: f64,
    pub duration_us: f64,
}

/// A stretch of a video in microseconds.
#[derive(Debug, Clone, Copy, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StretchView {
    pub start_us: f64,
    pub end_us: f64,
}

/// A video of the sequence: its length and its accepted cuts, merged and
/// sorted, which close inside each of its clips. Sent once per video, not
/// once per clip.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SequenceVideoView {
    pub asset_id: u32,
    pub duration_us: f64,
    pub cuts: Vec<StretchView>,
}

/// The sequence and what undo and redo would do.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SequenceView {
    pub revision: u32,
    /// Empty when the project has no sequence.
    pub clips: Vec<ClipView>,
    pub duration_us: f64,
    /// The videos of the clips, each once.
    pub videos: Vec<SequenceVideoView>,
    pub undo: Option<String>,
    pub redo: Option<String>,
}

impl From<SequenceError> for CommandError {
    fn from(error: SequenceError) -> Self {
        let detail = error.to_string();
        match error {
            SequenceError::Store(error) => error.into(),
            SequenceError::UnknownClip(_) | SequenceError::AlreadyAssembled => {
                Self::new(ErrorCode::Conflict, detail)
            }
            SequenceError::UnknownVideo(_) => Self::new(ErrorCode::UnknownAsset, detail),
            SequenceError::NoVideos => Self::new(ErrorCode::NoVideos, detail),
            SequenceError::InvalidRange | SequenceError::InvalidSplit => {
                Self::new(ErrorCode::ShortClip, detail)
            }
            SequenceError::Corrupt(_) => Self::new(ErrorCode::Corrupt, detail),
        }
    }
}

/// Microseconds as a number of the interface: exact up to 2^53, about 285
/// years.
fn us(time: Micros) -> f64 {
    time.0 as f64
}

fn micros(value: f64) -> Micros {
    Micros(value.round() as i64)
}

pub(crate) fn view(store: &ProjectStore) -> Result<SequenceView, CommandError> {
    let sequence = Sequence::read(store)?;
    let state = store.undo_state()?;
    let id = |value: i64| u32::try_from(value).unwrap_or(u32::MAX);
    Ok(SequenceView {
        revision: u32::try_from(store.revision()?).unwrap_or(u32::MAX),
        clips: sequence
            .map
            .clips()
            .iter()
            .map(|placed| ClipView {
                id: id(placed.clip.id.0),
                asset_id: id(placed.clip.asset_id.0),
                start_us: us(placed.clip.source.start),
                end_us: us(placed.clip.source.end),
                at_us: us(placed.start),
                duration_us: us(placed.duration),
            })
            .collect(),
        duration_us: us(sequence.map.duration()),
        videos: {
            let mut ids: Vec<AssetId> = sequence.clips.iter().map(|clip| clip.asset_id).collect();
            ids.sort_unstable();
            ids.dedup();
            ids.into_iter()
                .filter_map(|asset| {
                    let map = sequence.maps.get(&asset)?;
                    Some(SequenceVideoView {
                        asset_id: id(asset.0),
                        duration_us: us(map.source_duration()),
                        cuts: map
                            .cuts()
                            .into_iter()
                            .map(|cut| StretchView {
                                start_us: us(cut.start),
                                end_us: us(cut.end),
                            })
                            .collect(),
                    })
                })
                .collect()
        },
        undo: state.undo.map(|command| command.kind),
        redo: state.redo.map(|command| command.kind),
    })
}

/// Runs `action` on the open project, on the blocking pool, and returns the
/// sequence as it is afterwards.
async fn edit(
    app: AppHandle,
    action: impl FnOnce(&mut ProjectStore) -> Result<(), CommandError> + Send + 'static,
) -> Result<SequenceView, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let mut guard = state.project();
        let open = guard
            .as_mut()
            .ok_or_else(|| CommandError::new(ErrorCode::NoProject, "no project is open"))?;
        action(&mut open.store)?;
        view(&open.store)
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

fn asset_of(store: &ProjectStore, asset_id: u32) -> Result<MediaAsset, CommandError> {
    store
        .assets()?
        .into_iter()
        .find(|asset| asset.id == AssetId(i64::from(asset_id)))
        .ok_or_else(|| CommandError::new(ErrorCode::UnknownAsset, asset_id.to_string()))
}

fn clip(id: u32) -> OpId {
    OpId(i64::from(id))
}

/// A stretch of a video given by the interface; its end is kept inside the
/// video, which the interface may round past.
fn stretch(asset: &MediaAsset, start_us: f64, end_us: f64) -> SourceRange {
    SourceRange::new(
        micros(start_us).max(Micros::ZERO),
        micros(end_us).min(asset.probe.duration),
    )
}

#[tauri::command]
pub async fn sequence_view(app: AppHandle) -> Result<SequenceView, CommandError> {
    edit(app, |_| Ok(())).await
}

/// "Montar sequência": every video of the project, whole, in import order.
#[tauri::command]
pub async fn assemble_sequence(app: AppHandle) -> Result<SequenceView, CommandError> {
    edit(app, |store| {
        let applied = ae_sequence::assemble(store)?;
        tracing::info!(clips = applied.changes.len(), "sequence assembled");
        Ok(())
    })
    .await
}

/// Starts the sequence with these videos, each whole, in this order: a
/// video dragged onto the timeline of a project without a sequence, with
/// the one on screen (ADR 0025, item 6).
#[tauri::command]
pub async fn start_sequence(
    app: AppHandle,
    asset_ids: Vec<u32>,
) -> Result<SequenceView, CommandError> {
    edit(app, move |store| {
        let videos = asset_ids
            .iter()
            .map(|id| asset_of(store, *id))
            .collect::<Result<Vec<_>, _>>()?;
        ae_sequence::start(store, &videos, "sequence.drop")?;
        Ok(())
    })
    .await
}

/// "Desfazer a sequência": the clips and the music of the sequence go; the
/// cuts of each video stay.
#[tauri::command]
pub async fn clear_sequence(app: AppHandle) -> Result<SequenceView, CommandError> {
    edit(app, |store| {
        ae_sequence::clear(store)?;
        tracing::info!("sequence taken apart");
        Ok(())
    })
    .await
}

/// Puts a stretch of a video in the sequence at `index` (past the end: at
/// the end).
#[tauri::command]
pub async fn insert_clip(
    app: AppHandle,
    asset_id: u32,
    start_us: f64,
    end_us: f64,
    index: u32,
) -> Result<SequenceView, CommandError> {
    edit(app, move |store| {
        let asset = asset_of(store, asset_id)?;
        let range = stretch(&asset, start_us, end_us);
        ae_sequence::insert(store, &asset, range, index as usize)?;
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn move_clip(
    app: AppHandle,
    clip_id: u32,
    index: u32,
) -> Result<SequenceView, CommandError> {
    edit(app, move |store| {
        ae_sequence::move_clip(store, clip(clip_id), index as usize)?;
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn trim_clip(
    app: AppHandle,
    clip_id: u32,
    start_us: f64,
    end_us: f64,
) -> Result<SequenceView, CommandError> {
    edit(app, move |store| {
        let sequence = Sequence::read(store)?;
        let asset_id = sequence
            .clips
            .iter()
            .find(|found| found.id == clip(clip_id))
            .map(|found| found.asset_id)
            .ok_or_else(|| CommandError::from(SequenceError::UnknownClip(i64::from(clip_id))))?;
        let asset = asset_of(store, u32::try_from(asset_id.0).unwrap_or(u32::MAX))?;
        ae_sequence::trim(store, clip(clip_id), stretch(&asset, start_us, end_us))?;
        Ok(())
    })
    .await
}

/// Splits a clip at an instant of its video.
#[tauri::command]
pub async fn split_clip(
    app: AppHandle,
    clip_id: u32,
    at_us: f64,
) -> Result<SequenceView, CommandError> {
    edit(app, move |store| {
        ae_sequence::split(store, clip(clip_id), micros(at_us))?;
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn delete_clips(
    app: AppHandle,
    clip_ids: Vec<u32>,
) -> Result<SequenceView, CommandError> {
    edit(app, move |store| {
        let ids: Vec<OpId> = clip_ids.into_iter().map(clip).collect();
        ae_sequence::delete(store, &ids)?;
        Ok(())
    })
    .await
}

/// Takes a stretch of sequence time out of the sequence.
#[tauri::command]
pub async fn cut_sequence(
    app: AppHandle,
    start_us: f64,
    end_us: f64,
) -> Result<SequenceView, CommandError> {
    edit(app, move |store| {
        ae_sequence::cut(store, micros(start_us), micros(end_us))?;
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn undo_sequence(app: AppHandle) -> Result<SequenceView, CommandError> {
    edit(app, |store| {
        store.undo()?;
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn redo_sequence(app: AppHandle) -> Result<SequenceView, CommandError> {
    edit(app, |store| {
        store.redo()?;
        Ok(())
    })
    .await
}
