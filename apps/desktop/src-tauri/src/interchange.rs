//! What the app hands to other editors and to the final export: the edit
//! as FCPXML, EDL or Premiere XML, the subtitles alone with alpha, and a
//! sound recorded apart lined up with the video
//! (docs/adr/0022-decisoes-da-sprint-10.md).

use std::path::{Path, PathBuf};

use ae_audio::{ExternalSound, SyncError, SyncRequest};
use ae_batch::{describe, export_caption_video_of, read_edits, AssetEdits, Environment};
use ae_core::project::MediaAsset;
use ae_export::{check_fonts, is_same_file, Subtitles};
use ae_interop::Format;
use ae_tasks::{Priority, ResourceClass, TaskError, TaskSpec};
use ae_transcribe::ModelStore;
use serde::Deserialize;
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::batch::{settings_from, ExportOptionsView};
use crate::captions::asset_of;
use crate::commands::batch_command_error;
use crate::dto::{AppEvent, CommandError, ErrorCode, TaskKind};
use crate::state::AppState;

/// The formats other editors read.
#[derive(Debug, Clone, Copy, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum InterchangeFormat {
    /// Final Cut Pro and DaVinci Resolve.
    Fcpxml,
    /// CMX 3600, read by nearly every editor.
    Edl,
    /// Premiere Pro (xmeml).
    Premiere,
}

impl From<InterchangeFormat> for Format {
    fn from(format: InterchangeFormat) -> Self {
        match format {
            InterchangeFormat::Fcpxml => Format::Fcpxml,
            InterchangeFormat::Edl => Format::Edl,
            InterchangeFormat::Premiere => Format::Premiere,
        }
    }
}

fn id_of(id: impl TryInto<u32>) -> u32 {
    id.try_into().unwrap_or(u32::MAX)
}

/// The asset `asset_id` and its edits as they are now.
fn asset_and_edits(
    state: &AppState,
    asset_id: u32,
) -> Result<(MediaAsset, AssetEdits), CommandError> {
    let sounds = crate::effects::catalog(&state.paths)?;
    state.with_project(|open| {
        let asset = asset_of(&open.store, asset_id)?;
        let edits = read_edits(&open.store, &asset, &sounds, &state.paths.cache)
            .map_err(batch_command_error)?;
        Ok((asset, edits))
    })
}

/// `output` with `extension` when it has another one, refused when it is
/// the source itself.
fn output_for(asset: &MediaAsset, output: &str, extension: &str) -> Result<PathBuf, CommandError> {
    let mut output = PathBuf::from(output);
    if output
        .extension()
        .is_none_or(|current| !current.eq_ignore_ascii_case(extension))
    {
        output.as_mut_os_string().push(".");
        output.as_mut_os_string().push(extension);
    }
    if is_same_file(Path::new(&asset.original_path), &output)? {
        return Err(CommandError::new(
            ErrorCode::WouldOverwriteSource,
            asset.original_path.clone(),
        ));
    }
    Ok(output)
}

/// Writes the cuts of `asset_id` as a file for another editor and returns
/// where. Only the cuts go in; the file names the original, which is only
/// read. Quick: no task.
#[tauri::command]
pub async fn export_interchange(
    app: AppHandle,
    asset_id: u32,
    output_path: String,
    format: InterchangeFormat,
) -> Result<String, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let (asset, edits) = asset_and_edits(&state, asset_id)?;
        let format = Format::from(format);
        let output = output_for(&asset, &output_path, format.extension())?;
        let text = ae_batch::interchange(&state.tools.ffprobe, &asset, &edits, format)
            .map_err(batch_command_error)?;
        ae_media::write_atomically(&output, |part| std::fs::write(part, text.as_bytes()))?;
        tracing::info!(output = %output.display(), ?format, "interchange file written");
        Ok(output.to_string_lossy().into_owned())
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

/// Writes the sequence of the project as a file for another editor and
/// returns where (ADR 0025, item 21). Only the cuts of each clip go in; the
/// file names the originals, which are only read, and never goes over one
/// of them. Quick: no task.
#[tauri::command]
pub async fn export_sequence_interchange(
    app: AppHandle,
    output_path: String,
    format: InterchangeFormat,
) -> Result<String, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let sounds = crate::effects::catalog(&state.paths)?;
        let format = Format::from(format);
        let (output, text) = state.with_project(|open| {
            let assets = open.store.assets()?;
            let mut output = PathBuf::new();
            for asset in &assets {
                output = output_for(asset, &output_path, format.extension())?;
            }
            if assets.is_empty() {
                return Err(CommandError::new(
                    ErrorCode::Internal,
                    "the project has no video",
                ));
            }
            let text = ae_batch::sequence_interchange(
                &state.tools.ffprobe,
                &open.store,
                &sounds,
                &state.paths.cache,
                format,
            )
            .map_err(batch_command_error)?;
            Ok((output, text))
        })?;
        ae_media::write_atomically(&output, |part| std::fs::write(part, text.as_bytes()))?;
        tracing::info!(output = %output.display(), ?format, "sequence interchange file written");
        Ok(output.to_string_lossy().into_owned())
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

/// Starts writing the subtitles of `asset_id` alone, as ProRes 4444 with
/// alpha, at the size and rate of its export with `options`. Returns the
/// task id.
#[tauri::command]
pub async fn export_caption_video(
    app: AppHandle,
    asset_id: u32,
    output_path: String,
    options: ExportOptionsView,
) -> Result<u32, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let settings = settings_from(&options)?;
        let (asset, edits) = asset_and_edits(&state, asset_id)?;
        // Said now, before a task starts.
        let Some(scene) = edits
            .scene
            .as_ref()
            .filter(|scene| !scene.captions.is_empty())
        else {
            return Err(CommandError::new(
                ErrorCode::NoCaptions,
                asset_id.to_string(),
            ));
        };
        if settings.plan(&asset.probe, &asset.flags).is_none() {
            return Err(CommandError::new(
                ErrorCode::InvalidExportSettings,
                format!("{options:?}"),
            ));
        }
        let fonts = ae_captions::all_fonts(&state.paths.fonts())?;
        check_fonts(&Subtitles {
            scene,
            fonts: &fonts,
        })
        .map_err(|error| CommandError::new(ErrorCode::MissingFont, error.to_string()))?;
        let output = output_for(&asset, &output_path, "mov")?;
        let subject = output
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let spec = TaskSpec {
            label: TaskKind::CaptionVideo.label(&subject),
            priority: Priority::Render,
            class: ResourceClass::Encode,
            user_initiated: true,
        };
        let task_app = app.clone();
        let id = state.tasks.submit(spec, move |context| {
            let state = task_app.state::<AppState>();
            context.progress(0.0, "encoding");
            let models = ModelStore::new(state.paths.local.join("models"));
            let sounds = crate::effects::catalog(&state.paths)
                .map_err(|error| TaskError::Failed(error.detail))?;
            let luts = state.paths.luts();
            let env = Environment {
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
            let written = export_caption_video_of(
                &asset,
                &edits,
                &output,
                settings,
                &env,
                context.cancel_token(),
                |fraction| context.progress(fraction * 0.95, "encoding"),
            );
            match written {
                Ok(report) => {
                    tracing::info!(output = %output.display(), ?report, "caption video written");
                    Ok(())
                }
                Err(_) if context.cancel_token().is_cancelled() => Err(TaskError::Cancelled),
                Err(error) => Err(TaskError::Failed(describe(&error))),
            }
        });
        Ok(id_of(id.0))
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

/// Starts lining up the sound recorded apart in `path` with the camera's
/// sound of `asset_id`; once found, it takes the camera's place in the
/// project (one undoable step) and `AppEvent::Edited` says so. Returns the
/// task id.
#[tauri::command]
pub async fn sync_external_audio(
    app: AppHandle,
    asset_id: u32,
    path: String,
) -> Result<u32, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let (asset, project_path) =
            state.with_project(|open| Ok((asset_of(&open.store, asset_id)?, open.path.clone())))?;
        if asset.probe.audio.is_empty() {
            return Err(CommandError::new(ErrorCode::NoAudio, asset_id.to_string()));
        }
        let external = PathBuf::from(&path);
        let probed = ae_media::probe(&state.tools.ffprobe, &external)
            .map_err(|error| CommandError::new(ErrorCode::InvalidMedia, error.to_string()))?;
        if probed.audio.is_empty() {
            return Err(CommandError::new(ErrorCode::NoAudio, path));
        }
        let subject = external
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let spec = TaskSpec {
            label: TaskKind::Sync.label(&subject),
            priority: Priority::Preview,
            class: ResourceClass::CpuHeavy,
            user_initiated: true,
        };
        let task_app = app.clone();
        let id = state.tasks.submit(spec, move |context| {
            let state = task_app.state::<AppState>();
            context.progress(0.0, "sync");
            let request = SyncRequest {
                ffmpeg: &state.tools.ffmpeg,
                video: Path::new(&asset.original_path),
                video_stream: asset.voice_track,
                external: &external,
                external_stream: 0,
            };
            let found = ae_audio::find_offset(&request, context.cancel_token()).map_err(
                |error| match error {
                    SyncError::Cancelled => TaskError::Cancelled,
                    error => TaskError::Failed(error.to_string()),
                },
            )?;
            tracing::info!(asset = asset.id.0, external = %external.display(),
                offset_us = found.offset.0, peak = found.peak, ratio = found.ratio,
                "external sound lined up");
            let sound = ExternalSound::lined_up(external, 0, &found);
            let mut guard = state.project();
            if let Some(open) = guard.as_mut().filter(|open| open.path == project_path) {
                ae_audio::set_external(&mut open.store, &asset, &sound)
                    .map_err(|error| TaskError::Failed(error.to_string()))?;
                drop(guard);
                state.sink.send(AppEvent::Edited(id_of(asset.id.0)));
                Ok(())
            } else {
                // The offset was found, but the project it belongs to is no
                // longer open: say so instead of finishing as if it applied.
                Err(TaskError::Failed(format!(
                    "the project `{}` was closed before the sync finished; nothing was applied",
                    project_path.display()
                )))
            }
        });
        Ok(id_of(id.0))
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}
