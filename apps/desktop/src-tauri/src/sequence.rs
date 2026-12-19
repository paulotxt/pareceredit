//! The sequence of several videos (docs/adr/0025-decisoes-da-sprint-13.md):
//! what the timeline shows of it and the commands that edit it. Every
//! command is one step of the undo history of the project.

use ae_core::ops::{OpId, SourceRange};
use ae_core::project::{AssetId, MediaAsset};
use ae_core::sequence::{transition_windows, Transition, TransitionKind};
use ae_core::time::{FrameRate, Micros};
use ae_sequence::{Sequence, SequenceError};
use ae_store::ProjectStore;
use serde::{Deserialize, Serialize};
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
    /// The transition from the clip before; never on the first clip.
    pub entry: Option<TransitionView>,
    /// Its window as the export makes it, in frames of the sequence turned
    /// to microseconds: shorter than asked when a clip is short (ADR 0030,
    /// item 3); `None` when it does not fit or the rate is unknown.
    pub window: Option<WindowView>,
}

/// The window of a transition around its cut, in microseconds.
#[derive(Debug, Clone, Copy, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WindowView {
    pub before_us: f64,
    pub after_us: f64,
}

/// A transition into a clip, as asked for (ADR 0030, item 1).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TransitionView {
    pub kind: TransitionKindView,
    pub duration_us: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum TransitionKindView {
    Dissolve,
    Black,
}

impl From<TransitionKind> for TransitionKindView {
    fn from(kind: TransitionKind) -> Self {
        match kind {
            TransitionKind::Dissolve => Self::Dissolve,
            TransitionKind::Black => Self::Black,
        }
    }
}

impl From<TransitionKindView> for TransitionKind {
    fn from(kind: TransitionKindView) -> Self {
        match kind {
            TransitionKindView::Dissolve => Self::Dissolve,
            TransitionKindView::Black => Self::Black,
        }
    }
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

/// The subtitles of one clip, as the export of its segment draws them: in
/// the output time of the clip, on the frames of the sequence (ADR 0027,
/// item 1). The fields of [`crate::captions::CaptionsView`] the layer reads.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ClipCaptionsView {
    /// The scene of the clip as JSON; null when the subtitles are off.
    pub scene: Option<String>,
    pub width: u32,
    pub height: u32,
    /// The rate of the sequence.
    pub frame_rate: (u32, u32),
    pub kept_frames: Vec<crate::captions::FrameSpanView>,
}

/// A sound effect of one clip, as the preview plays it: from where it starts
/// in the time of the video, as the effects of one video are.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ClipEffectView {
    pub id: u32,
    pub source_ms: f64,
    pub trim_start_ms: f64,
    pub length_ms: f64,
    pub volume_db: f32,
    pub url: String,
}

/// A stretch of the video the clip leaves out, in milliseconds of the video:
/// before its entry, the cuts inside it, after its exit.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RemovedView {
    pub start: f64,
    pub end: f64,
}

/// What the preview of the sequence plays for one clip.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ClipPreviewView {
    pub clip_id: u32,
    pub asset_id: u32,
    /// Entry and exit in the time of the video, in microseconds: a clip
    /// split since keeps its id, not its stretch.
    pub start_us: f64,
    pub end_us: f64,
    /// Where the clip starts in the sequence, in microseconds.
    pub at_us: f64,
    /// Where the export starts its segment, in microseconds: the clock of
    /// the music of the sequence and its ducking (ADR 0027, item 9a).
    pub export_at_us: f64,
    pub captions: ClipCaptionsView,
    /// The framing, the zooms and the colour of its video, with the preset.
    pub frame: crate::frame::FrameView,
    /// The treated voice of its video, when its preview is ready.
    pub voice_url: Option<String>,
    /// Its video has a voice chain whose treated voice is not rendered yet
    /// (ADR 0027, note of item 6): the app asks for it.
    pub voice_pending: bool,
    pub effects: Vec<ClipEffectView>,
    /// The music of its video kept to the clip, in the output time of the
    /// clip, and where it goes down under the speech of the video (ADR
    /// 0029, item 8).
    pub music: Vec<crate::tracks::MusicView>,
    pub regions: Vec<crate::tracks::DuckRegionView>,
    /// The overlays of its video kept to the clip, in the output time of
    /// the clip, from the lowest layer up.
    pub overlays: Vec<crate::tracks::OverlayView>,
    /// What the clip leaves out of its video: from the time of the video to
    /// the output time of the clip, where the overlays are placed.
    pub removed: Vec<RemovedView>,
    /// The transition into the clip, in frames of the sequence, as the
    /// export makes it; null where there is none (ADR 0030, item 11).
    pub entry: Option<EntryWindowView>,
}

/// A transition as the export makes it: `before` frames of the clip leaving
/// and `after` frames of this one, around the cut.
#[derive(Debug, Clone, Copy, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EntryWindowView {
    pub kind: TransitionKindView,
    pub before: u32,
    pub after: u32,
}

/// The layers of every clip and the music of the sequence for its preview
/// (ADR 0027, items 1 and 2).
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SequencePreviewView {
    pub revision: u32,
    pub width: u32,
    pub height: u32,
    pub frame_rate: (u32, u32),
    pub clips: Vec<ClipPreviewView>,
    /// The music of the sequence, in sequence time.
    pub music: Vec<crate::tracks::MusicView>,
    /// Where the music of the sequence goes down, in milliseconds of the
    /// sequence.
    pub regions: Vec<crate::tracks::DuckRegionView>,
    /// The videos whose speech is not analysed yet: the music does not go
    /// down under their clips.
    pub not_analysed: Vec<String>,
    /// The overlays of the sequence in the time of the export, from the
    /// lowest layer up (ADR 0031, item 14).
    pub overlays: Vec<PreviewOverlayView>,
}

/// An overlay of the sequence as the preview draws it: in microseconds of
/// the export, as the export places it, so the formula of ADR 0031, item 10
/// gives the same frames.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PreviewOverlayView {
    pub id: u32,
    pub start_us: f64,
    pub end_us: f64,
    /// The fades as the export makes them.
    pub fade_in_us: f64,
    pub fade_out_us: f64,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub opacity: f32,
    pub layer: u8,
    pub image: Option<crate::tracks::SequenceImageView>,
    /// A text: the scene the engine of the subtitles draws it with, in
    /// JSON, the same as the export's (ADR 0031, item 13).
    pub scene: Option<String>,
}

fn preview_view(
    app: &AppHandle,
    store: &ProjectStore,
    preset: ae_export::ExportPreset,
) -> Result<SequencePreviewView, CommandError> {
    let state = app.state::<AppState>();
    let sounds = crate::effects::catalog(&state.paths)?;
    let preview = ae_batch::sequence_preview(store, &sounds, &state.paths.cache, preset)
        .map_err(crate::commands::batch_command_error)?;
    let ratio = preview.rate.as_rational();
    let rate = (
        u32::try_from(ratio.num()).unwrap_or(30),
        u32::try_from(ratio.den()).unwrap_or(1),
    );
    let id = |value: i64| u32::try_from(value).unwrap_or(u32::MAX);
    let mut clips = Vec::new();
    for clip in &preview.clips {
        let (width, height, _) = crate::captions::caption_plan(store, &clip.asset)?;
        let scene = clip
            .edits
            .scene
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?;
        let audio = crate::audio::view(app, &state.paths, store, &clip.asset)?;
        let voice_pending = audio.chain.is_some() && audio.has_audio && audio.preview.is_none();
        let voice_url = if audio.chain.is_some() {
            audio.preview.map(|preview| preview.url)
        } else {
            None
        };
        let effects = ae_effects::bus::audible(&clip.edits.effects)
            .into_iter()
            .filter(|effect| !effect.missing)
            .filter_map(|effect| {
                let entry = sounds.get(&effect.sound)?;
                let source = clip
                    .edits
                    .cuts
                    .to_source(Micros(effect.start_us))
                    .map_or(effect.start_us, |at| at.0);
                Some(ClipEffectView {
                    id: id(effect.op.0),
                    source_ms: source as f64 / 1000.0,
                    trim_start_ms: effect.trim_start_us as f64 / 1000.0,
                    length_ms: effect.length_us as f64 / 1000.0,
                    volume_db: effect.volume_db,
                    url: crate::effects::sound_url(app, &effect.sound, &entry.path),
                })
            })
            .collect();
        clips.push(ClipPreviewView {
            clip_id: id(clip.clip_id.0),
            asset_id: id(clip.asset.id.0),
            start_us: us(clip.source.start),
            end_us: us(clip.source.end),
            at_us: clip.start_us as f64,
            export_at_us: clip.export_at_us as f64,
            captions: ClipCaptionsView {
                scene,
                width,
                height,
                frame_rate: rate,
                kept_frames: clip
                    .kept_frames
                    .iter()
                    .map(|span| crate::captions::FrameSpanView {
                        start: u32::try_from(span.start).unwrap_or(u32::MAX),
                        end: u32::try_from(span.end).unwrap_or(u32::MAX),
                    })
                    .collect(),
            },
            frame: crate::frame::view(app, store, &clip.asset, preset)?,
            voice_url,
            voice_pending,
            effects,
            music: clip
                .edits
                .music
                .iter()
                .map(|piece| crate::tracks::music_view(app, piece))
                .collect(),
            regions: clip
                .edits
                .ducking
                .iter()
                .map(crate::tracks::region_view)
                .collect(),
            overlays: clip
                .edits
                .overlays
                .iter()
                .map(|overlay| crate::tracks::overlay_view(app, overlay))
                .collect(),
            removed: clip
                .edits
                .cuts
                .cuts()
                .iter()
                .map(|range| RemovedView {
                    start: range.start.0 as f64 / 1000.0,
                    end: range.end.0 as f64 / 1000.0,
                })
                .collect(),
            entry: clip.entry.map(|window| EntryWindowView {
                kind: window.kind.into(),
                before: u32::try_from(window.before).unwrap_or(0),
                after: u32::try_from(window.after).unwrap_or(0),
            }),
        });
    }
    Ok(SequencePreviewView {
        revision: u32::try_from(store.revision()?).unwrap_or(u32::MAX),
        width: preview.size.0,
        height: preview.size.1,
        frame_rate: rate,
        clips,
        music: preview
            .music
            .iter()
            .map(|clip| crate::tracks::music_view(app, clip))
            .collect(),
        regions: preview
            .regions
            .iter()
            .map(crate::tracks::region_view)
            .collect(),
        not_analysed: preview.not_analysed,
        overlays: preview
            .overlays
            .iter()
            .map(|overlay| preview_overlay_view(app, overlay))
            .collect::<Result<_, _>>()?,
    })
}

fn preview_overlay_view(
    app: &AppHandle,
    overlay: &ae_tracks::sequence_overlay::SequenceOverlay,
) -> Result<PreviewOverlayView, CommandError> {
    let params = &overlay.params;
    let (fade_in, fade_out) = overlay.fades_us();
    let scene = params
        .text
        .as_ref()
        .map(|text| {
            let scene = ae_tracks::sequence_overlay::text_scene(text, params.y, params.width)?;
            serde_json::to_string(&scene)
                .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))
        })
        .transpose()?;
    Ok(PreviewOverlayView {
        id: u32::try_from(overlay.op.0).unwrap_or(u32::MAX),
        start_us: overlay.start_us as f64,
        end_us: overlay.end_us as f64,
        fade_in_us: fade_in as f64,
        fade_out_us: fade_out as f64,
        x: params.x,
        y: params.y,
        width: params.width,
        opacity: params.opacity,
        layer: params.layer,
        image: params
            .file
            .as_ref()
            .map(|file| crate::tracks::sequence_image_view(app, overlay.op, file)),
        scene,
    })
}

/// The preview of the sequence with the export preset `preset`: the layers
/// of each clip, read as the export reads them, and where the music of the
/// sequence goes down.
#[tauri::command]
pub async fn sequence_preview(
    app: AppHandle,
    preset: String,
) -> Result<SequencePreviewView, CommandError> {
    let preset = crate::frame::preset_of(&preset)?;
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let guard = state.project();
        let open = guard
            .as_ref()
            .ok_or_else(|| CommandError::new(ErrorCode::NoProject, "no project is open"))?;
        preview_view(&app, &open.store, preset)
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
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
            SequenceError::FirstClip | SequenceError::InvalidTransition => {
                Self::new(ErrorCode::InvalidTransition, detail)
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

/// The window of the transition into each clip, as the export makes it
/// (`ae_batch::program`): at the rate of the sequence, between the nearest
/// clips that keep frames.
fn windows(store: &ProjectStore, sequence: &Sequence) -> Vec<Option<WindowView>> {
    let none = vec![None; sequence.clips.len()];
    if sequence.clips.iter().all(|clip| clip.entry.is_none()) {
        return none;
    }
    let first = sequence.clips.first().and_then(|clip| {
        store
            .assets()
            .ok()?
            .into_iter()
            .find(|asset| asset.id == clip.asset_id)
    });
    let rate = ae_batch::sequence_format(store, first.as_ref())
        .ok()
        .flatten()
        .and_then(|format| format.rate())
        .and_then(|rate| FrameRate::try_from(rate).ok());
    let Some(rate) = rate else {
        return none;
    };
    let length = |frames: i64| {
        let ratio = rate.as_rational();
        (i128::from(frames) * i128::from(ratio.den()) * 1_000_000 / i128::from(ratio.num())) as f64
    };
    let frames: Vec<i64> = sequence
        .clips
        .iter()
        .map(|clip| {
            sequence.maps.get(&clip.asset_id).map_or(0, |map| {
                map.within(clip.source)
                    .kept_frames(rate)
                    .iter()
                    .map(|span| span.end - span.start)
                    .sum()
            })
        })
        .collect();
    let entries: Vec<Option<Transition>> = sequence.clips.iter().map(|clip| clip.entry).collect();
    transition_windows(&entries, &frames, rate)
        .into_iter()
        .map(|window| {
            window.map(|window| WindowView {
                before_us: length(window.before),
                after_us: length(window.after),
            })
        })
        .collect()
}

pub(crate) fn view(store: &ProjectStore) -> Result<SequenceView, CommandError> {
    let sequence = Sequence::read(store)?;
    let state = store.undo_state()?;
    let windows = windows(store, &sequence);
    let id = |value: i64| u32::try_from(value).unwrap_or(u32::MAX);
    Ok(SequenceView {
        revision: u32::try_from(store.revision()?).unwrap_or(u32::MAX),
        clips: sequence
            .map
            .clips()
            .iter()
            .enumerate()
            .map(|(index, placed)| ClipView {
                id: id(placed.clip.id.0),
                asset_id: id(placed.clip.asset_id.0),
                start_us: us(placed.clip.source.start),
                end_us: us(placed.clip.source.end),
                at_us: us(placed.start),
                duration_us: us(placed.duration),
                entry: placed
                    .clip
                    .entry
                    .filter(|_| index > 0)
                    .map(|entry| TransitionView {
                        kind: entry.kind.into(),
                        duration_us: us(entry.duration),
                    }),
                window: windows.get(index).copied().flatten(),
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

/// Sets the transition into a clip from the clip before it (ADR 0030,
/// item 4).
#[tauri::command]
pub async fn set_transition(
    app: AppHandle,
    clip_id: u32,
    transition: TransitionView,
) -> Result<SequenceView, CommandError> {
    edit(app, move |store| {
        ae_sequence::set_transition(
            store,
            clip(clip_id),
            Transition {
                kind: transition.kind.into(),
                duration: micros(transition.duration_us),
            },
        )?;
        Ok(())
    })
    .await
}

/// Takes the transition into a clip away.
#[tauri::command]
pub async fn clear_transition(app: AppHandle, clip_id: u32) -> Result<SequenceView, CommandError> {
    edit(app, move |store| {
        ae_sequence::clear_transition(store, clip(clip_id))?;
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

/// The format of the sequence (ADR 0025, item 11).
#[derive(Debug, Clone, Copy, Serialize, serde::Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SequenceFormatView {
    pub width: u32,
    pub height: u32,
    pub rate_num: u32,
    pub rate_den: u32,
    /// Chosen in the project settings; otherwise it follows the first clip.
    pub chosen: bool,
}

/// The format of the sequence, `None` without clips.
#[tauri::command]
pub async fn sequence_format(app: AppHandle) -> Result<Option<SequenceFormatView>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        state.with_project(|open| format_view(&open.store))
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

fn format_view(store: &ProjectStore) -> Result<Option<SequenceFormatView>, CommandError> {
    let first = Sequence::read(store)?
        .clips
        .first()
        .map(|clip| asset_of(store, u32::try_from(clip.asset_id.0).unwrap_or(u32::MAX)))
        .transpose()?;
    let chosen = store
        .setting(ae_batch::FORMAT_KEY)?
        .is_some_and(|value| !value.is_null());
    let format = ae_batch::sequence_format(store, first.as_ref())
        .map_err(crate::commands::batch_command_error)?;
    Ok(format.and_then(|format| {
        Some(SequenceFormatView {
            width: format.width,
            height: format.height,
            rate_num: u32::try_from(format.frame_rate.0).ok()?,
            rate_den: u32::try_from(format.frame_rate.1).ok()?,
            chosen,
        })
    }))
}

/// Chooses the format of the sequence, or (`None`) lets it follow the first
/// clip again. Not a step of the undo history, like the other settings.
#[tauri::command]
pub async fn set_sequence_format(
    app: AppHandle,
    format: Option<SequenceFormatView>,
) -> Result<Option<SequenceFormatView>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        state.with_project(|open| {
            let format = format.map(|view| ae_batch::SequenceFormat {
                width: view.width,
                height: view.height,
                frame_rate: (i64::from(view.rate_num), i64::from(view.rate_den)),
            });
            ae_batch::set_sequence_format(&open.store, format).map_err(|error| {
                CommandError::new(ErrorCode::InvalidExportSettings, ae_batch::describe(&error))
            })?;
            tracing::info!(?format, "sequence format set");
            format_view(&open.store)
        })
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

/// Starts the export of the sequence to `output_path` and returns the task
/// id: one segment per clip, joined by copy, the sound finished once
/// (ADR 0025, item 14).
#[tauri::command]
pub async fn export_sequence(
    app: AppHandle,
    output_path: String,
    options: crate::batch::ExportOptionsView,
) -> Result<u32, CommandError> {
    use ae_tasks::{Priority, ResourceClass, TaskError, TaskSpec};

    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let settings = crate::batch::settings_from(&options)?;
        let sounds = crate::effects::catalog(&state.paths)?;
        // Read now: what is exported is the sequence as it was when asked.
        let edits = state.with_project(|open| {
            ae_batch::read_sequence_edits(&open.store, &sounds, &state.paths.cache)
                .map_err(crate::commands::batch_command_error)
        })?;
        for (_, clip) in &edits.clips {
            if let Some(effect) = ae_effects::bus::audible(&clip.effects)
                .into_iter()
                .find(|effect| effect.missing)
            {
                return Err(CommandError::new(
                    ErrorCode::MissingSound,
                    effect.sound.clone(),
                ));
            }
        }
        if let Some(brand) = &edits.brand {
            ae_brand::check_brand(brand)?;
        }
        let needs_fonts = edits.clips.iter().any(|(_, clip)| clip.scene.is_some());
        let fonts = if needs_fonts {
            ae_captions::all_fonts(&state.paths.fonts())?
        } else {
            Vec::new()
        };
        for scene in edits
            .clips
            .iter()
            .filter_map(|(_, clip)| clip.scene.as_ref())
        {
            ae_export::check_fonts(&ae_export::Subtitles {
                scene,
                fonts: &fonts,
            })
            .map_err(|error| CommandError::new(ErrorCode::MissingFont, error.to_string()))?;
        }
        let mut output = std::path::PathBuf::from(output_path);
        if output
            .extension()
            .is_none_or(|extension| !extension.eq_ignore_ascii_case("mp4"))
        {
            output.as_mut_os_string().push(".mp4");
        }
        // Before the task, so the message comes at once; the export checks
        // the same files again.
        for source in edits.inputs() {
            if ae_export::is_same_file(source, &output)? {
                return Err(CommandError::new(
                    ErrorCode::WouldOverwriteSource,
                    source.display().to_string(),
                ));
            }
        }
        let subject = output
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let spec = TaskSpec {
            label: crate::dto::TaskKind::Export.label(&subject),
            priority: Priority::Render,
            class: ResourceClass::Encode,
            user_initiated: true,
        };
        let task_app = app.clone();
        let id = state.tasks.submit(spec, move |context| {
            let state = task_app.state::<AppState>();
            context.progress(0.0, "encoding");
            let models = ae_transcribe::ModelStore::new(state.paths.local.join("models"));
            let luts = state.paths.luts();
            let env = ae_batch::Environment {
                ffmpeg: &state.tools.ffmpeg,
                ffprobe: &state.tools.ffprobe,
                cache: &state.paths.cache,
                models: &models,
                fonts: &fonts,
                encoders: &state.encoders(),
                use_gpu: false,
                sounds: &sounds,
                luts: &luts,
            };
            let exported = ae_batch::export_sequence_edits(
                &edits,
                &output,
                settings,
                &env,
                context.cancel_token(),
                |fraction| context.progress(fraction * 0.98, "encoding"),
            );
            match exported {
                Ok(exported) => {
                    tracing::info!(output = %output.display(), report = ?exported.report,
                        segments = exported.segments, "sequence export finished");
                    Ok(())
                }
                Err(_) if context.cancel_token().is_cancelled() => Err(TaskError::Cancelled),
                Err(error) => Err(TaskError::Failed(ae_batch::describe(&error))),
            }
        });
        Ok(u32::try_from(id.0).unwrap_or(u32::MAX))
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_core::media::{MediaFlags, MediaInfo, VideoStream};
    use ae_core::time::Rational;

    fn video(store: &mut ProjectStore, path: &str, duration: Micros) -> MediaAsset {
        let info = MediaInfo {
            container: "mp4".into(),
            duration,
            start_time: Micros::ZERO,
            size_bytes: 1,
            video: Some(VideoStream {
                index: 0,
                codec: "h264".into(),
                width: 1280,
                height: 720,
                pix_fmt: Some("yuv420p".into()),
                frame_rate: Rational::new(30, 1).ok(),
                avg_frame_rate: Rational::new(30, 1).ok(),
                color_transfer: None,
                color_primaries: None,
                color_space: None,
                color_range: None,
                rotation: 0,
                dolby_vision: false,
                duration: None,
            }),
            audio: Vec::new(),
        };
        store
            .add_asset(ae_store::NewAsset {
                original_path: path,
                fast_hash: path,
                probe: &info,
                flags: MediaFlags::default(),
            })
            .unwrap()
    }

    #[test]
    fn the_timeline_gets_the_window_of_each_transition_as_the_export_makes_it() {
        let dir = std::env::temp_dir().join(format!(
            "pareceredit-janelas-transicao-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut store =
            ProjectStore::create(&dir.join("projeto.autoedit"), "projeto", "test").unwrap();
        // 10 s, then 0.2 s (6 frames), then 10 s, at 30 fps.
        video(&mut store, "C:\\v\\a.mp4", Micros::from_secs(10));
        video(&mut store, "C:\\v\\b.mp4", Micros::from_millis(200));
        video(&mut store, "C:\\v\\c.mp4", Micros::from_secs(10));
        ae_sequence::assemble(&mut store).unwrap();
        let clips = Sequence::read(&store).unwrap().clips;
        let second = Transition {
            kind: TransitionKind::Dissolve,
            duration: Micros::from_secs(1),
        };
        ae_sequence::set_transition(&mut store, clips[1].id, second).unwrap();
        let shown = view(&store).unwrap();
        // Into the short clip: 2 frames on each side of 1 s asked for.
        let window = shown.clips[1].window.unwrap();
        assert_eq!((window.before_us, window.after_us), (66_666.0, 66_666.0));
        assert!(shown.clips[0].window.is_none() && shown.clips[2].window.is_none());

        let third = Transition {
            kind: TransitionKind::Black,
            duration: Micros::from_millis(500),
        };
        ae_sequence::set_transition(&mut store, clips[2].id, third).unwrap();
        let shown = view(&store).unwrap();
        // Out of the short clip, which gives each transition at most
        // ⌊(6 − 1)/2⌋ = 2 frames: the 15 frames asked for shrink to 5, 2
        // before the cut and 3 after it.
        let window = shown.clips[2].window.unwrap();
        assert_eq!((window.before_us, window.after_us), (66_666.0, 100_000.0));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
