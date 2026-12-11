//! The settings screen: folders, cache, FFmpeg and encoder
//! (docs/SPRINTS.md, Sprint 6, item 5). The transcription models have their
//! own commands in `transcription.rs`.

use std::path::{Path, PathBuf};

use ae_media::{check_tool_folder, tool_version, ToolOrigin};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::dto::{CommandError, ErrorCode};
use crate::settings::{self, Settings};
use crate::state::AppState;

/// Largest cache limit accepted, in GB.
const MAX_CACHE_GB: u32 = 2000;

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FoldersView {
    pub config: String,
    pub cache: String,
    pub models: String,
    pub logs: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum FolderKind {
    Config,
    Cache,
    Models,
    Logs,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CacheView {
    /// Size of the cache in MB, rounded up.
    pub used_mb: u32,
    pub files: u32,
    pub limit_gb: u32,
}

#[derive(Debug, Clone, Copy, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ToolOriginView {
    User,
    Bundled,
    SystemPath,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FfmpegView {
    /// Where the FFmpeg in use came from.
    pub origin: ToolOriginView,
    pub path: String,
    /// First line of `ffmpeg -version`; `None` when it does not run.
    pub version: Option<String>,
    /// The folder chosen in the settings, if any.
    pub folder: Option<String>,
    /// Why the chosen folder was not used at startup.
    pub skipped: Option<String>,
    /// The settings changed since the start: the next start uses them.
    pub restart_needed: bool,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EncoderView {
    /// FFmpeg name, for example `h264_nvenc`.
    pub name: String,
    pub hardware: bool,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PreferencesView {
    pub folders: FoldersView,
    pub cache: CacheView,
    pub ffmpeg: FfmpegView,
    /// Encoders that work here, in the order the app tries them.
    pub encoders: Vec<EncoderView>,
    pub preferred_encoder: Option<String>,
    /// Copies of configuration files that were damaged and replaced by the
    /// defaults.
    pub damaged_copies: Vec<String>,
}

fn settings_file(state: &AppState) -> PathBuf {
    state.paths.config.join("settings.json")
}

fn models_dir(state: &AppState) -> PathBuf {
    state.paths.local.join("models")
}

fn folder(state: &AppState, kind: FolderKind) -> PathBuf {
    match kind {
        FolderKind::Config => state.paths.config.clone(),
        FolderKind::Cache => state.paths.cache.clone(),
        FolderKind::Models => models_dir(state),
        FolderKind::Logs => state.paths.logs.clone(),
    }
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn limit_gb(preferences: &Settings) -> u32 {
    preferences
        .cache_limit_gb
        .unwrap_or((ae_store::DEFAULT_CACHE_LIMIT >> 30) as u32)
}

fn view(state: &AppState) -> Result<PreferencesView, CommandError> {
    let preferences = settings::load(&settings_file(state));
    let usage = ae_store::cache_usage(&state.paths.cache)?;
    let in_use = match state.tools.origin {
        ToolOrigin::User => state.tools.ffmpeg.parent().map(text),
        _ => None,
    };
    let encoders = state.encoders();
    Ok(PreferencesView {
        folders: FoldersView {
            config: text(&state.paths.config),
            cache: text(&state.paths.cache),
            models: text(&models_dir(state)),
            logs: text(&state.paths.logs),
        },
        cache: CacheView {
            used_mb: u32::try_from(usage.bytes.div_ceil(1 << 20)).unwrap_or(u32::MAX),
            files: u32::try_from(usage.files).unwrap_or(u32::MAX),
            limit_gb: limit_gb(&preferences),
        },
        ffmpeg: FfmpegView {
            origin: match state.tools.origin {
                ToolOrigin::User => ToolOriginView::User,
                ToolOrigin::Bundled => ToolOriginView::Bundled,
                ToolOrigin::SystemPath => ToolOriginView::SystemPath,
            },
            path: text(&state.tools.ffmpeg),
            version: tool_version(&state.tools.ffmpeg, &["-version"]),
            restart_needed: preferences.ffmpeg_folder != in_use,
            folder: preferences.ffmpeg_folder,
            skipped: state.tools.skipped.clone(),
        },
        preferred_encoder: preferences
            .encoder
            .filter(|name| encoders.iter().any(|encoder| encoder.ffmpeg_name() == name)),
        encoders: encoders
            .iter()
            .map(|encoder| EncoderView {
                name: encoder.ffmpeg_name().to_owned(),
                hardware: encoder.is_hardware(),
            })
            .collect(),
        damaged_copies: settings::damaged_copies(&state.paths.config),
    })
}

fn change(
    state: &AppState,
    update: impl FnOnce(&mut Settings),
) -> Result<PreferencesView, CommandError> {
    let file = settings_file(state);
    let mut preferences = settings::load(&file);
    update(&mut preferences);
    settings::save(&file, &preferences)?;
    view(state)
}

async fn blocking<T: Send + 'static>(
    app: AppHandle,
    work: impl FnOnce(&AppState) -> Result<T, CommandError> + Send + 'static,
) -> Result<T, CommandError> {
    tauri::async_runtime::spawn_blocking(move || work(&app.state::<AppState>()))
        .await
        .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

/// Everything the settings screen shows. Finding the encoders the first
/// time takes a few seconds.
#[tauri::command]
pub async fn preferences_view(app: AppHandle) -> Result<PreferencesView, CommandError> {
    blocking(app, view).await
}

/// The size limit of the cache. The least recently used files above it go
/// at the next start, when no task is using the cache.
#[tauri::command]
pub async fn set_cache_limit(app: AppHandle, gb: u32) -> Result<PreferencesView, CommandError> {
    blocking(app, move |state| {
        if gb == 0 || gb > MAX_CACHE_GB {
            return Err(CommandError::new(
                ErrorCode::InvalidSettings,
                format!("cache limit of {gb} GB"),
            ));
        }
        change(state, |preferences| preferences.cache_limit_gb = Some(gb))
    })
    .await
}

/// Empties the cache. Refused while a project is open or a task runs: the
/// player and the tasks read the files there.
#[tauri::command]
pub async fn clear_cache(app: AppHandle) -> Result<PreferencesView, CommandError> {
    blocking(app, |state| {
        if state.project().is_some() || !state.tasks.snapshot().is_empty() {
            return Err(CommandError::new(
                ErrorCode::CacheInUse,
                "a project is open or a task is running",
            ));
        }
        let removed = ae_store::clear_cache(&state.paths.cache)?;
        tracing::info!(
            files = removed.files,
            bytes = removed.bytes,
            "cache cleared"
        );
        view(state)
    })
    .await
}

/// The folder with the user's own FFmpeg, or `None` for the one that ships
/// with the program. Checked now; used from the next start.
#[tauri::command]
pub async fn set_ffmpeg_folder(
    app: AppHandle,
    folder: Option<String>,
) -> Result<PreferencesView, CommandError> {
    blocking(app, move |state| {
        if let Some(folder) = &folder {
            check_tool_folder(Path::new(folder))
                .map_err(|error| CommandError::new(ErrorCode::InvalidFfmpeg, error.to_string()))?;
        }
        change(state, |preferences| preferences.ffmpeg_folder = folder)
    })
    .await
}

/// The encoder to try first, by its FFmpeg name, or `None` to let the app
/// choose. Used from the next export.
#[tauri::command]
pub async fn set_preferred_encoder(
    app: AppHandle,
    name: Option<String>,
) -> Result<PreferencesView, CommandError> {
    blocking(app, move |state| {
        if let Some(name) = &name {
            if !state
                .detected_encoders()
                .iter()
                .any(|encoder| encoder.ffmpeg_name() == name)
            {
                return Err(CommandError::new(
                    ErrorCode::InvalidSettings,
                    format!("the encoder {name} does not work here"),
                ));
            }
        }
        state.set_preferred_encoder(name.clone());
        change(state, |preferences| preferences.encoder = name)
    })
    .await
}

/// Opens one of the folders of the app in the Explorer.
#[tauri::command]
pub async fn open_app_folder(app: AppHandle, kind: FolderKind) -> Result<(), CommandError> {
    blocking(app, move |state| {
        let path = folder(state, kind);
        std::fs::create_dir_all(&path)?;
        std::process::Command::new("explorer")
            .arg(&path)
            .spawn()
            .map(drop)
            .map_err(CommandError::from)
    })
    .await
}
