//! Commands for what lives on the timeline of one media file: the music,
//! its ducking under the speech, and the overlays (B-roll, logo)
//! (docs/adr/0019-decisoes-da-sprint-8.md).

use std::path::Path;

use ae_core::ops::OpId;
use ae_core::project::MediaAsset;
use ae_store::ProjectStore;
use ae_tracks::beats;
use ae_tracks::ducking::{self, DuckingParams, RegionChoice};
use ae_tracks::music::{self, MusicClip};
use ae_tracks::overlay::{self, OverlayClip, Placement};
use ae_tracks::sequence_overlay::{self, sequence_overlays};
use ae_tracks::{probe_file, Track, TracksError};
use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::captions::asset_of;
use crate::dto::{CommandError, ErrorCode};
use crate::state::AppState;
use crate::stream::{url_for, MediaRegistry};

impl From<TracksError> for CommandError {
    fn from(error: TracksError) -> Self {
        let detail = error.to_string();
        match error {
            TracksError::Store(error) => error.into(),
            TracksError::Io(_) => Self::new(ErrorCode::Io, detail),
            TracksError::MissingFile(_)
            | TracksError::ChangedFile(_)
            | TracksError::ShortMusic(_) => Self::new(ErrorCode::MissingFile, detail),
            TracksError::CloudOnly(_) => Self::new(ErrorCode::CloudOnly, detail),
            TracksError::Media(_) | TracksError::NoSound(_) | TracksError::NoPicture(_) => {
                Self::new(ErrorCode::InvalidMedia, detail)
            }
            TracksError::NotThisKind(_) => Self::new(ErrorCode::Conflict, detail),
            TracksError::Overlap => Self::new(ErrorCode::Overlap, detail),
            TracksError::Invalid(_) => Self::new(ErrorCode::InvalidValue, detail),
            TracksError::Corrupt(..) | TracksError::Analysis(_) | TracksError::Unstorable(..) => {
                Self::new(ErrorCode::Corrupt, detail)
            }
            TracksError::NotAnalysed => Self::new(ErrorCode::NotAnalysed, detail),
        }
    }
}

/// A piece of music as the interface shows it. Times in milliseconds.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MusicView {
    pub id: u32,
    pub start_ms: u32,
    pub end_ms: u32,
    pub trim_ms: u32,
    /// Length of the whole file.
    pub file_ms: u32,
    pub volume_db: f32,
    pub fade_in_ms: u32,
    pub fade_out_ms: u32,
    pub ducked: bool,
    pub name: String,
    pub path: String,
    /// The file is not where it was added.
    pub missing: bool,
    pub url: String,
    /// The beats heard in the piece, in output milliseconds; empty when the
    /// music has no steady beat.
    pub beats_ms: Vec<u32>,
    /// Its tempo, when it has a beat.
    pub bpm: Option<f32>,
}

/// An overlay as the interface shows it.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OverlayView {
    pub id: u32,
    pub start_ms: u32,
    pub end_ms: u32,
    pub trim_ms: u32,
    /// Length of a video file; zero for a still picture.
    pub file_ms: u32,
    pub image: bool,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub opacity: f32,
    pub layer: u8,
    /// Height over width of the picture of the file.
    pub aspect: f32,
    pub name: String,
    pub path: String,
    pub missing: bool,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DuckingView {
    pub enabled: bool,
    pub depth_db: f32,
    pub attack_ms: u32,
    pub release_ms: u32,
}

/// A stretch where the music goes down, in milliseconds of the output
/// (fractions kept: the preview draws and plays the same curve).
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DuckRegionView {
    /// Source microsecond the adjustment of this region is anchored to.
    pub source_at_us: f64,
    pub attack_start_ms: f64,
    pub speech_start_ms: f64,
    pub speech_end_ms: f64,
    pub release_end_ms: f64,
    /// Zero when the region is turned off.
    pub depth_db: f32,
    pub adjusted: bool,
}

pub(crate) fn region_view(region: &ae_tracks::ducking::DuckRegion) -> DuckRegionView {
    DuckRegionView {
        source_at_us: region.source_at as f64,
        attack_start_ms: region.attack_start as f64 / 1000.0,
        speech_start_ms: region.speech_start as f64 / 1000.0,
        speech_end_ms: region.speech_end as f64 / 1000.0,
        release_end_ms: region.release_end as f64 / 1000.0,
        depth_db: region.depth_db,
        adjusted: region.adjusted,
    }
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TracksView {
    pub asset_id: u32,
    pub revision: u32,
    pub music: Vec<MusicView>,
    pub overlays: Vec<OverlayView>,
    pub ducking: DuckingView,
    pub regions: Vec<DuckRegionView>,
    /// The voice activity is not analysed yet: the music cannot go down
    /// under the speech until it is.
    pub waiting_for_analysis: bool,
    /// A file just added lives in a folder that OneDrive synchronises.
    pub in_onedrive: bool,
}

fn ms(us: i64) -> u32 {
    u32::try_from(us.max(0) / 1000).unwrap_or(u32::MAX)
}

fn us(ms: u32) -> i64 {
    i64::from(ms) * 1000
}

fn small(id: i64) -> u32 {
    u32::try_from(id).unwrap_or(u32::MAX)
}

fn file_url(app: &AppHandle, key: String, path: &str) -> String {
    app.state::<MediaRegistry>()
        .register(&key, Path::new(path).to_path_buf());
    url_for(&key)
}

pub(crate) fn music_view(app: &AppHandle, clip: &MusicClip) -> MusicView {
    let file = &clip.params.file;
    MusicView {
        id: small(clip.op.0),
        start_ms: ms(clip.start_us),
        end_ms: ms(clip.end_us),
        trim_ms: ms(clip.params.trim_us),
        file_ms: ms(file.duration_us),
        volume_db: clip.params.volume_db,
        fade_in_ms: clip.params.fade_in_ms,
        fade_out_ms: clip.params.fade_out_ms,
        ducked: clip.params.ducked,
        name: file.name(),
        path: file.path.clone(),
        missing: !Path::new(&file.path).is_file(),
        url: file_url(app, format!("music-{}", clip.op.0), &file.path),
        beats_ms: clip.params.beats.map_or_else(Vec::new, |grid| {
            let trim = clip.params.trim_us;
            grid.beats_in(trim, trim + clip.end_us - clip.start_us)
                .into_iter()
                .map(|at| ms(clip.start_us + at - trim))
                .collect()
        }),
        bpm: clip.params.beats.map(|grid| grid.bpm),
    }
}

pub(crate) fn overlay_view(app: &AppHandle, clip: &OverlayClip) -> OverlayView {
    let params = &clip.params;
    let file = &params.file;
    OverlayView {
        id: small(clip.op.0),
        start_ms: ms(clip.start_us),
        end_ms: ms(clip.end_us),
        trim_ms: ms(params.trim_us),
        file_ms: ms(file.duration_us),
        image: file.image,
        x: params.x,
        y: params.y,
        width: params.width,
        opacity: params.opacity,
        layer: params.layer,
        aspect: if file.width > 0 {
            file.height as f32 / file.width as f32
        } else {
            1.0
        },
        name: file.name(),
        path: file.path.clone(),
        missing: !Path::new(&file.path).is_file(),
        url: file_url(app, format!("overlay-{}", clip.op.0), &file.path),
    }
}

fn view(
    app: &AppHandle,
    store: &ProjectStore,
    asset: &MediaAsset,
    in_onedrive: bool,
) -> Result<TracksView, CommandError> {
    let state = app.state::<AppState>();
    let operations = store.operations(Some(asset.id))?;
    let map = ae_cuts::accepted_cuts(&operations, asset.probe.duration);
    let settings = ducking::settings(&operations)?;
    let (regions, waiting_for_analysis) =
        match ducking::for_asset(&operations, asset, &map, &state.paths.cache) {
            Ok(regions) => (regions, false),
            Err(TracksError::NotAnalysed) => (Vec::new(), true),
            Err(error) => return Err(error.into()),
        };
    Ok(TracksView {
        asset_id: small(asset.id.0),
        revision: u32::try_from(store.revision()?).unwrap_or(u32::MAX),
        music: music::clips(&operations)?
            .iter()
            .map(|clip| music_view(app, clip))
            .collect(),
        overlays: overlay::overlays(&operations)?
            .iter()
            .map(|clip| overlay_view(app, clip))
            .collect(),
        ducking: DuckingView {
            enabled: settings.enabled,
            depth_db: settings.depth_db,
            attack_ms: settings.attack_ms,
            release_ms: settings.release_ms,
        },
        regions: regions.iter().map(region_view).collect(),
        waiting_for_analysis,
        in_onedrive,
    })
}

/// Runs `action` on the open project, on the blocking pool, and returns the
/// tracks of `asset_id` as they are afterwards. `action` says whether a
/// file it added is in a OneDrive folder.
async fn tracks_edit(
    app: AppHandle,
    asset_id: u32,
    action: impl FnOnce(&AppHandle, &mut ProjectStore, &MediaAsset) -> Result<bool, CommandError>
        + Send
        + 'static,
) -> Result<TracksView, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let mut guard = state.project();
        let open = guard
            .as_mut()
            .ok_or_else(|| CommandError::new(ErrorCode::NoProject, "no project is open"))?;
        let asset = asset_of(&open.store, asset_id)?;
        let in_onedrive = action(&app, &mut open.store, &asset)?;
        view(&app, &open.store, &asset, in_onedrive)
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

#[tauri::command]
pub async fn tracks_view(app: AppHandle, asset_id: u32) -> Result<TracksView, CommandError> {
    tracks_edit(app, asset_id, |_, _, _| Ok(false)).await
}

/// Puts the whole of a sound file on the music track at `at_ms`.
#[tauri::command]
pub async fn add_music(
    app: AppHandle,
    asset_id: u32,
    path: String,
    at_ms: u32,
) -> Result<TracksView, CommandError> {
    tracks_edit(app, asset_id, move |app, store, asset| {
        let tools = &app.state::<AppState>().tools;
        let added = probe_file(&tools.ffprobe, Path::new(&path))?;
        // A piece without a steady beat simply has no beat marks.
        let beats = beats::detect(&tools.ffmpeg, Path::new(&path))?;
        music::add_music(store, asset, added.file, beats, us(at_ms))?;
        Ok(added.in_onedrive)
    })
    .await
}

/// Moves or trims a piece of music.
#[tauri::command]
pub async fn set_music_span(
    app: AppHandle,
    asset_id: u32,
    music_id: u32,
    start_ms: u32,
    end_ms: u32,
    trim_ms: u32,
) -> Result<TracksView, CommandError> {
    tracks_edit(app, asset_id, move |_, store, asset| {
        music::set_music_span(
            store,
            asset,
            OpId(i64::from(music_id)),
            us(start_ms),
            us(end_ms),
            us(trim_ms),
        )?;
        Ok(false)
    })
    .await
}

#[tauri::command]
pub async fn set_music_volume(
    app: AppHandle,
    asset_id: u32,
    music_id: u32,
    volume_db: f32,
) -> Result<TracksView, CommandError> {
    tracks_edit(app, asset_id, move |_, store, asset| {
        music::set_music_volume(store, asset, OpId(i64::from(music_id)), volume_db)?;
        Ok(false)
    })
    .await
}

#[tauri::command]
pub async fn set_music_fades(
    app: AppHandle,
    asset_id: u32,
    music_id: u32,
    fade_in_ms: u32,
    fade_out_ms: u32,
) -> Result<TracksView, CommandError> {
    tracks_edit(app, asset_id, move |_, store, asset| {
        music::set_music_fades(
            store,
            asset,
            OpId(i64::from(music_id)),
            fade_in_ms,
            fade_out_ms,
        )?;
        Ok(false)
    })
    .await
}

#[tauri::command]
pub async fn set_music_ducked(
    app: AppHandle,
    asset_id: u32,
    music_id: u32,
    ducked: bool,
) -> Result<TracksView, CommandError> {
    tracks_edit(app, asset_id, move |_, store, asset| {
        music::set_music_ducked(store, asset, OpId(i64::from(music_id)), ducked)?;
        Ok(false)
    })
    .await
}

#[tauri::command]
pub async fn delete_music(
    app: AppHandle,
    asset_id: u32,
    music_id: u32,
) -> Result<TracksView, CommandError> {
    tracks_edit(app, asset_id, move |_, store, asset| {
        music::delete_music(store, asset, OpId(i64::from(music_id)))?;
        Ok(false)
    })
    .await
}

/// The settings of the ducking of the video.
#[tauri::command]
pub async fn set_ducking(
    app: AppHandle,
    asset_id: u32,
    enabled: bool,
    depth_db: f32,
    attack_ms: u32,
    release_ms: u32,
) -> Result<TracksView, CommandError> {
    tracks_edit(app, asset_id, move |_, store, asset| {
        ducking::set_ducking(
            store,
            asset,
            DuckingParams {
                enabled,
                depth_db,
                attack_ms,
                release_ms,
            },
        )?;
        Ok(false)
    })
    .await
}

/// Adjusts one region: `choice` is `depth` (with `depth_db`), `off`, or
/// `default` to take the adjustment away.
#[tauri::command]
pub async fn adjust_duck_region(
    app: AppHandle,
    asset_id: u32,
    source_at_us: f64,
    choice: String,
    depth_db: Option<f32>,
) -> Result<TracksView, CommandError> {
    let choice = region_choice(&choice, depth_db)?;
    tracks_edit(app, asset_id, move |_, store, asset| {
        ducking::adjust_region(store, asset, source_at_us.round() as i64, choice)?;
        Ok(false)
    })
    .await
}

/// The choice of the interface for one region: `default` takes the
/// adjustment away.
fn region_choice(
    choice: &str,
    depth_db: Option<f32>,
) -> Result<Option<RegionChoice>, CommandError> {
    match (choice, depth_db) {
        ("default", _) => Ok(None),
        ("off", _) => Ok(Some(RegionChoice::Off)),
        ("depth", Some(depth_db)) => Ok(Some(RegionChoice::Depth { depth_db })),
        _ => Err(CommandError::new(
            ErrorCode::InvalidValue,
            format!("region choice {choice}"),
        )),
    }
}

/// Lays a video or a still picture over the video from `at_ms`.
#[tauri::command]
pub async fn add_overlay(
    app: AppHandle,
    asset_id: u32,
    path: String,
    at_ms: u32,
) -> Result<TracksView, CommandError> {
    tracks_edit(app, asset_id, move |app, store, asset| {
        let ffprobe = app.state::<AppState>().tools.ffprobe.clone();
        let added = probe_file(&ffprobe, Path::new(&path))?;
        overlay::add_overlay(store, asset, added.file, us(at_ms))?;
        Ok(added.in_onedrive)
    })
    .await
}

#[tauri::command]
pub async fn set_overlay_span(
    app: AppHandle,
    asset_id: u32,
    overlay_id: u32,
    start_ms: u32,
    end_ms: u32,
    trim_ms: u32,
) -> Result<TracksView, CommandError> {
    tracks_edit(app, asset_id, move |_, store, asset| {
        overlay::set_overlay_span(
            store,
            asset,
            OpId(i64::from(overlay_id)),
            us(start_ms),
            us(end_ms),
            us(trim_ms),
        )?;
        Ok(false)
    })
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn set_overlay_placement(
    app: AppHandle,
    asset_id: u32,
    overlay_id: u32,
    x: f32,
    y: f32,
    width: f32,
    opacity: f32,
    layer: u8,
) -> Result<TracksView, CommandError> {
    tracks_edit(app, asset_id, move |_, store, asset| {
        overlay::set_overlay_placement(
            store,
            asset,
            OpId(i64::from(overlay_id)),
            Placement {
                x,
                y,
                width,
                opacity,
                layer,
            },
        )?;
        Ok(false)
    })
    .await
}

#[tauri::command]
pub async fn delete_overlay(
    app: AppHandle,
    asset_id: u32,
    overlay_id: u32,
) -> Result<TracksView, CommandError> {
    tracks_edit(app, asset_id, move |_, store, asset| {
        overlay::delete_overlay(store, asset, OpId(i64::from(overlay_id)))?;
        Ok(false)
    })
    .await
}

/// A stretch where the music of the sequence goes down, on the timeline of
/// the sequence, with the speech it is held to (ADR 0029, items 9 and 17).
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SequenceRegionView {
    /// The video whose speech starts the region; its adjustment is held to
    /// it and to `region.source_at_us`.
    pub asset_id: u32,
    /// In milliseconds of the timeline of the sequence.
    pub region: DuckRegionView,
}

/// The picture of an overlay of the sequence.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SequenceImageView {
    /// Height over width of the picture of the file.
    pub aspect: f32,
    pub name: String,
    pub path: String,
    pub missing: bool,
    pub url: String,
}

/// The text of an overlay of the sequence (ADR 0031, item 4).
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SequenceTextView {
    pub content: String,
    pub template: String,
    /// Size of the font, as a fraction of the frame height.
    pub size: f32,
}

/// An overlay of the sequence (ADR 0031): a picture or a text, in the time
/// of the sequence, placed by fractions of the frame of the sequence.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SequenceOverlayView {
    pub id: u32,
    pub start_ms: u32,
    pub end_ms: u32,
    /// The fades as the export makes them: shared out when they do not fit.
    pub fade_in_ms: u32,
    pub fade_out_ms: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub opacity: f32,
    pub layer: u8,
    pub image: Option<SequenceImageView>,
    pub text: Option<SequenceTextView>,
}

/// The picture of the overlay `op` of the sequence, with its address.
pub(crate) fn sequence_image_view(
    app: &AppHandle,
    op: OpId,
    file: &ae_tracks::FileRef,
) -> SequenceImageView {
    SequenceImageView {
        aspect: if file.width > 0 {
            file.height as f32 / file.width as f32
        } else {
            1.0
        },
        name: file.name(),
        path: file.path.clone(),
        missing: !Path::new(&file.path).is_file(),
        url: file_url(app, format!("sequence-overlay-{}", op.0), &file.path),
    }
}

fn sequence_overlay_view(
    app: &AppHandle,
    overlay: &ae_tracks::sequence_overlay::SequenceOverlay,
) -> SequenceOverlayView {
    let params = &overlay.params;
    let (fade_in_us, fade_out_us) = overlay.fades_us();
    SequenceOverlayView {
        id: small(overlay.op.0),
        start_ms: ms(overlay.start_us),
        end_ms: ms(overlay.end_us),
        fade_in_ms: ms(fade_in_us),
        fade_out_ms: ms(fade_out_us),
        x: params.x,
        y: params.y,
        width: params.width,
        opacity: params.opacity,
        layer: params.layer,
        image: params
            .file
            .as_ref()
            .map(|file| sequence_image_view(app, overlay.op, file)),
        text: params.text.as_ref().map(|text| SequenceTextView {
            content: text.content.clone(),
            template: text.template.clone(),
            size: text.size,
        }),
    }
}

/// The music of the sequence and its ducking (ADR 0025, item 18), and its
/// overlays (ADR 0031).
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SequenceTracksView {
    pub revision: u32,
    /// In sequence time.
    pub music: Vec<MusicView>,
    /// In sequence time, from the lowest layer up.
    pub overlays: Vec<SequenceOverlayView>,
    pub ducking: DuckingView,
    /// Where the music goes down, on the timeline of the sequence: read as
    /// the export reads it, then moved back from the time of the export.
    pub regions: Vec<SequenceRegionView>,
    /// A file just added lives in a folder that OneDrive synchronises.
    pub in_onedrive: bool,
}

fn sequence_view(
    app: &AppHandle,
    store: &ProjectStore,
    in_onedrive: bool,
) -> Result<SequenceTracksView, CommandError> {
    let operations = ae_tracks::sequence_operations(store)?;
    let settings = ducking::settings(&operations)?;
    let clips = music::clips(&operations)?;
    Ok(SequenceTracksView {
        revision: u32::try_from(store.revision()?).unwrap_or(u32::MAX),
        regions: sequence_regions(app, store, &settings, &clips)?,
        music: clips.iter().map(|clip| music_view(app, clip)).collect(),
        overlays: sequence_overlays(&operations)?
            .iter()
            .map(|overlay| sequence_overlay_view(app, overlay))
            .collect(),
        ducking: DuckingView {
            enabled: settings.enabled,
            depth_db: settings.depth_db,
            attack_ms: settings.attack_ms,
            release_ms: settings.release_ms,
        },
        in_onedrive,
    })
}

/// The regions of the music of the sequence, on its timeline: none when no
/// piece goes down or the sequence has no clip.
fn sequence_regions(
    app: &AppHandle,
    store: &ProjectStore,
    settings: &DuckingParams,
    clips: &[MusicClip],
) -> Result<Vec<SequenceRegionView>, CommandError> {
    if !settings.enabled
        || !clips.iter().any(|clip| clip.params.ducked)
        || ae_sequence::Sequence::read(store)?.clips.is_empty()
    {
        return Ok(Vec::new());
    }
    let state = app.state::<AppState>();
    let sounds = crate::effects::catalog(&state.paths)?;
    let preview = ae_batch::sequence_preview(
        store,
        &sounds,
        &state.paths.cache,
        ae_export::ExportPreset::Original,
    )
    .map_err(crate::commands::batch_command_error)?;
    Ok(preview
        .regions
        .iter()
        .zip(&preview.region_assets)
        .filter_map(|(region, asset)| {
            let asset = u32::try_from(asset.as_ref()?.0).ok()?;
            let moved = |at: i64| preview.to_timeline(at);
            let on_timeline = ae_tracks::ducking::DuckRegion {
                attack_start: moved(region.attack_start),
                speech_start: moved(region.speech_start),
                speech_end: moved(region.speech_end),
                release_end: moved(region.release_end),
                ..*region
            };
            Some(SequenceRegionView {
                asset_id: asset,
                region: region_view(&on_timeline),
            })
        })
        .collect())
}

/// Runs `action` on the open project, on the blocking pool, and returns the
/// music of the sequence as it is afterwards; `action` says whether a file
/// it added is in a OneDrive folder.
async fn sequence_edit(
    app: AppHandle,
    action: impl FnOnce(&AppHandle, &mut ProjectStore) -> Result<bool, CommandError> + Send + 'static,
) -> Result<SequenceTracksView, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let mut guard = state.project();
        let open = guard
            .as_mut()
            .ok_or_else(|| CommandError::new(ErrorCode::NoProject, "no project is open"))?;
        let in_onedrive = action(&app, &mut open.store)?;
        sequence_view(&app, &open.store, in_onedrive)
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

#[tauri::command]
pub async fn sequence_tracks_view(app: AppHandle) -> Result<SequenceTracksView, CommandError> {
    sequence_edit(app, |_, _| Ok(false)).await
}

/// Puts the whole of a sound file on the music track of the sequence at
/// `at_ms` of the sequence.
#[tauri::command]
pub async fn add_sequence_music(
    app: AppHandle,
    path: String,
    at_ms: u32,
) -> Result<SequenceTracksView, CommandError> {
    sequence_edit(app, move |app, store| {
        let tools = &app.state::<AppState>().tools;
        let added = probe_file(&tools.ffprobe, Path::new(&path))?;
        let beats = beats::detect(&tools.ffmpeg, Path::new(&path))?;
        music::add_music(store, Track::Sequence, added.file, beats, us(at_ms))?;
        Ok(added.in_onedrive)
    })
    .await
}

/// Moves or trims a piece of the music of the sequence.
#[tauri::command]
pub async fn set_sequence_music_span(
    app: AppHandle,
    music_id: u32,
    start_ms: u32,
    end_ms: u32,
    trim_ms: u32,
) -> Result<SequenceTracksView, CommandError> {
    sequence_edit(app, move |_, store| {
        music::set_music_span(
            store,
            Track::Sequence,
            OpId(i64::from(music_id)),
            us(start_ms),
            us(end_ms),
            us(trim_ms),
        )?;
        Ok(false)
    })
    .await
}

#[tauri::command]
pub async fn set_sequence_music_volume(
    app: AppHandle,
    music_id: u32,
    volume_db: f32,
) -> Result<SequenceTracksView, CommandError> {
    sequence_edit(app, move |_, store| {
        music::set_music_volume(store, Track::Sequence, OpId(i64::from(music_id)), volume_db)?;
        Ok(false)
    })
    .await
}

#[tauri::command]
pub async fn set_sequence_music_fades(
    app: AppHandle,
    music_id: u32,
    fade_in_ms: u32,
    fade_out_ms: u32,
) -> Result<SequenceTracksView, CommandError> {
    sequence_edit(app, move |_, store| {
        music::set_music_fades(
            store,
            Track::Sequence,
            OpId(i64::from(music_id)),
            fade_in_ms,
            fade_out_ms,
        )?;
        Ok(false)
    })
    .await
}

#[tauri::command]
pub async fn set_sequence_music_ducked(
    app: AppHandle,
    music_id: u32,
    ducked: bool,
) -> Result<SequenceTracksView, CommandError> {
    sequence_edit(app, move |_, store| {
        music::set_music_ducked(store, Track::Sequence, OpId(i64::from(music_id)), ducked)?;
        Ok(false)
    })
    .await
}

#[tauri::command]
pub async fn delete_sequence_music(
    app: AppHandle,
    music_id: u32,
) -> Result<SequenceTracksView, CommandError> {
    sequence_edit(app, move |_, store| {
        music::delete_music(store, Track::Sequence, OpId(i64::from(music_id)))?;
        Ok(false)
    })
    .await
}

/// The end of the sequence, which a new overlay does not pass.
fn sequence_end_us(store: &ProjectStore) -> Result<i64, CommandError> {
    Ok(ae_sequence::Sequence::read(store)?.map.duration().0)
}

/// Lays a still picture over the sequence from `at_ms` (ADR 0031, item 7).
#[tauri::command]
pub async fn add_sequence_image(
    app: AppHandle,
    path: String,
    at_ms: u32,
) -> Result<SequenceTracksView, CommandError> {
    sequence_edit(app, move |app, store| {
        let ffprobe = app.state::<AppState>().tools.ffprobe.clone();
        let added = probe_file(&ffprobe, Path::new(&path))?;
        if !added.file.image {
            return Err(CommandError::new(
                ErrorCode::InvalidValue,
                "an overlay of the sequence is a still picture or a text",
            ));
        }
        let end = sequence_end_us(store)?;
        sequence_overlay::add_sequence_image(store, added.file, us(at_ms), end)?;
        Ok(added.in_onedrive)
    })
    .await
}

/// Lays a text over the sequence from `at_ms` (ADR 0031, item 7).
#[tauri::command]
pub async fn add_sequence_text(
    app: AppHandle,
    content: String,
    at_ms: u32,
) -> Result<SequenceTracksView, CommandError> {
    sequence_edit(app, move |_, store| {
        let end = sequence_end_us(store)?;
        sequence_overlay::add_sequence_text(store, &content, us(at_ms), end)?;
        Ok(false)
    })
    .await
}

/// Moves or trims an overlay of the sequence.
#[tauri::command]
pub async fn set_sequence_overlay_span(
    app: AppHandle,
    overlay_id: u32,
    start_ms: u32,
    end_ms: u32,
) -> Result<SequenceTracksView, CommandError> {
    sequence_edit(app, move |_, store| {
        sequence_overlay::set_sequence_overlay_span(
            store,
            OpId(i64::from(overlay_id)),
            us(start_ms),
            us(end_ms),
        )?;
        Ok(false)
    })
    .await
}

/// Places an overlay of the sequence on the frame and on a layer.
#[tauri::command]
pub async fn set_sequence_overlay_placement(
    app: AppHandle,
    overlay_id: u32,
    x: f32,
    y: f32,
    width: f32,
    opacity: f32,
    layer: u8,
) -> Result<SequenceTracksView, CommandError> {
    sequence_edit(app, move |_, store| {
        sequence_overlay::set_sequence_overlay_placement(
            store,
            OpId(i64::from(overlay_id)),
            Placement {
                x,
                y,
                width,
                opacity,
                layer,
            },
        )?;
        Ok(false)
    })
    .await
}

#[tauri::command]
pub async fn set_sequence_overlay_fades(
    app: AppHandle,
    overlay_id: u32,
    fade_in_ms: u32,
    fade_out_ms: u32,
) -> Result<SequenceTracksView, CommandError> {
    sequence_edit(app, move |_, store| {
        sequence_overlay::set_sequence_overlay_fades(
            store,
            OpId(i64::from(overlay_id)),
            fade_in_ms,
            fade_out_ms,
        )?;
        Ok(false)
    })
    .await
}

/// Changes the text of an overlay of the sequence, its template and its size.
#[tauri::command]
pub async fn set_sequence_overlay_text(
    app: AppHandle,
    overlay_id: u32,
    content: String,
    template: String,
    size: f32,
) -> Result<SequenceTracksView, CommandError> {
    sequence_edit(app, move |_, store| {
        sequence_overlay::set_sequence_overlay_text(
            store,
            OpId(i64::from(overlay_id)),
            sequence_overlay::TextParams {
                content,
                template,
                size,
            },
        )?;
        Ok(false)
    })
    .await
}

#[tauri::command]
pub async fn delete_sequence_overlay(
    app: AppHandle,
    overlay_id: u32,
) -> Result<SequenceTracksView, CommandError> {
    sequence_edit(app, move |_, store| {
        sequence_overlay::delete_sequence_overlay(store, OpId(i64::from(overlay_id)))?;
        Ok(false)
    })
    .await
}

/// Adjusts one region of the music of the sequence, held to the speech of
/// `asset_id` at `source_at_us`: `choice` is `depth` (with `depth_db`),
/// `off`, or `default` to take the adjustment away (ADR 0029, item 10).
#[tauri::command]
pub async fn adjust_sequence_duck_region(
    app: AppHandle,
    asset_id: u32,
    source_at_us: f64,
    choice: String,
    depth_db: Option<f32>,
) -> Result<SequenceTracksView, CommandError> {
    let choice = region_choice(&choice, depth_db)?;
    sequence_edit(app, move |_, store| {
        let asset = asset_of(store, asset_id)?;
        ducking::adjust_sequence_region(store, &asset, source_at_us.round() as i64, choice)?;
        Ok(false)
    })
    .await
}

/// The settings of the ducking of the music of the sequence.
#[tauri::command]
pub async fn set_sequence_ducking(
    app: AppHandle,
    enabled: bool,
    depth_db: f32,
    attack_ms: u32,
    release_ms: u32,
) -> Result<SequenceTracksView, CommandError> {
    sequence_edit(app, move |_, store| {
        ducking::set_ducking(
            store,
            Track::Sequence,
            DuckingParams {
                enabled,
                depth_db,
                attack_ms,
                release_ms,
            },
        )?;
        Ok(false)
    })
    .await
}
