//! Commands the webview can call. Anything that touches the disk or starts
//! a process runs on the blocking pool, never on the interface thread.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use ae_batch::{describe, export_edits, read_edits, BatchError, Environment};
use ae_core::project::{MediaAsset, VoiceChoice};
use ae_export::{check_fonts, is_same_file, Subtitles};
use ae_media::{classify, expand_media_paths, is_cloud_only, probe, tool_version};
use ae_store::{fast_hash, find_moved, NewAsset, ProjectStore, Relinked};
use ae_tasks::{Priority, ResourceClass, TaskError, TaskId, TaskSpec};
use ae_transcribe::ModelStore;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};

use crate::batch::{settings_from, ExportOptionsView};
use crate::diagnostics::{build_report, ReportHeader};
use crate::dto::{
    AppEvent, AssetView, CommandError, ErrorCode, ImportIssue, ImportIssueKind, ImportOutcome,
    ProjectSettingsView, ProjectView, RecentProject, RelinkOutcome, TaskKind, TaskView,
};
use crate::recent;
use crate::state::{asset_view, prepare, AppState, OpenProject};

const PROJECT_EXTENSION: &str = "autoedit";

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

/// Runs `work` on the blocking pool.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, CommandError> + Send + 'static,
) -> Result<T, CommandError> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

fn recent_file(state: &AppState) -> PathBuf {
    state.paths.config.join("recent.json")
}

/// Makes `store` the open project and returns it with its assets.
fn activate(
    app: &AppHandle,
    path: PathBuf,
    store: ProjectStore,
) -> Result<ProjectView, CommandError> {
    let state = app.state::<AppState>();
    // Work for the previous project must not land in this one.
    state.cancel_all_tasks();
    let project = store.project()?;
    let assets = store.assets()?;
    *state.project() = Some(OpenProject {
        path: path.clone(),
        store,
    });

    let path_text = path.to_string_lossy().into_owned();
    let entry = RecentProject {
        path: path_text.clone(),
        name: project.name.clone(),
        opened_at: u32::try_from(now_ms() / 1000).unwrap_or(0),
    };
    if let Err(error) = recent::remember(&recent_file(&state), entry) {
        tracing::warn!(%error, "could not update the recent projects list");
    }
    tracing::info!(project = %path_text, assets = assets.len(), "project opened");

    let views = assets.iter().map(|asset| asset_view(app, asset)).collect();
    for asset in &assets {
        prepare(app, &path, asset);
    }
    Ok(ProjectView::new(project, path_text, views))
}

/// Opens the channel through which task and asset changes are pushed.
#[tauri::command]
pub fn subscribe(state: State<'_, AppState>, channel: Channel<AppEvent>) {
    state.sink.set(channel);
}

#[tauri::command]
pub async fn recent_projects(app: AppHandle) -> Result<Vec<RecentProject>, CommandError> {
    blocking(move || Ok(recent::load(&recent_file(&app.state::<AppState>())))).await
}

/// Folder suggested for new projects: `Documents\ParecerEdit`.
#[tauri::command]
pub fn default_project_dir(app: AppHandle) -> Option<String> {
    let documents = app.path().document_dir().ok()?;
    Some(documents.join("ParecerEdit").to_string_lossy().into_owned())
}

#[tauri::command]
pub async fn create_project(
    app: AppHandle,
    path: String,
    name: String,
) -> Result<ProjectView, CommandError> {
    blocking(move || {
        let mut path = PathBuf::from(path);
        if path
            .extension()
            .is_none_or(|extension| extension != PROJECT_EXTENSION)
        {
            path.as_mut_os_string()
                .push(format!(".{PROJECT_EXTENSION}"));
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let name = if name.trim().is_empty() {
            path.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        } else {
            name.trim().to_owned()
        };
        let store = ProjectStore::create(&path, &name, env!("CARGO_PKG_VERSION"))?;
        activate(&app, path, store)
    })
    .await
}

#[tauri::command]
pub async fn open_project(app: AppHandle, path: String) -> Result<ProjectView, CommandError> {
    blocking(move || {
        let path = PathBuf::from(path);
        let store = ProjectStore::open(&path)?;
        activate(&app, path, store)
    })
    .await
}

/// The open project, if any: what the webview shows after a reload.
#[tauri::command]
pub async fn current_project(app: AppHandle) -> Result<Option<ProjectView>, CommandError> {
    blocking(move || {
        let state = app.state::<AppState>();
        let guard = state.project();
        let Some(open) = guard.as_ref() else {
            return Ok(None);
        };
        let views = open
            .store
            .assets()?
            .iter()
            .map(|asset| asset_view(&app, asset))
            .collect();
        let path = open.path.to_string_lossy().into_owned();
        Ok(Some(ProjectView::new(open.store.project()?, path, views)))
    })
    .await
}

/// The longest name a project may have, in characters.
const MAX_PROJECT_NAME: usize = 120;

fn project_settings_view(open: &OpenProject) -> Result<ProjectSettingsView, CommandError> {
    let project = open.store.project()?;
    Ok(ProjectSettingsView {
        name: project.name,
        path: open.path.to_string_lossy().into_owned(),
        created_at: u32::try_from(project.created_at_ms / 1000).unwrap_or(0),
        app_version: project.app_version,
        schema_version: project.schema_version,
    })
}

/// What the project settings show about the open project.
#[tauri::command]
pub async fn project_settings(app: AppHandle) -> Result<ProjectSettingsView, CommandError> {
    blocking(move || app.state::<AppState>().with_project(project_settings_view)).await
}

/// Gives the open project another name; its file keeps its own. The recent
/// projects list follows.
#[tauri::command]
pub async fn rename_project(
    app: AppHandle,
    name: String,
) -> Result<ProjectSettingsView, CommandError> {
    blocking(move || {
        let name = name.trim().to_owned();
        if name.is_empty() || name.chars().count() > MAX_PROJECT_NAME {
            return Err(CommandError::new(
                ErrorCode::InvalidName,
                format!("a project name has 1 to {MAX_PROJECT_NAME} characters"),
            ));
        }
        let state = app.state::<AppState>();
        let view = state.with_project(|open| {
            open.store.rename(&name)?;
            project_settings_view(open)
        })?;
        let entry = RecentProject {
            path: view.path.clone(),
            name: view.name.clone(),
            opened_at: u32::try_from(now_ms() / 1000).unwrap_or(0),
        };
        if let Err(error) = recent::remember(&recent_file(&state), entry) {
            tracing::warn!(%error, "could not update the recent projects list");
        }
        tracing::info!(project = %view.path, "project renamed");
        Ok(view)
    })
    .await
}

#[tauri::command]
pub fn close_project(state: State<'_, AppState>) {
    state.cancel_all_tasks();
    *state.project() = None;
}

fn issue(path: &Path, kind: ImportIssueKind, detail: impl Into<String>) -> ImportIssue {
    let detail = detail.into();
    tracing::warn!(path = %path.display(), ?kind, %detail, "file not imported");
    ImportIssue {
        path: path.to_string_lossy().into_owned(),
        kind,
        detail,
    }
}

/// Imports one file into the open project, or says why not.
fn import_file(
    app: &AppHandle,
    project_path: &Path,
    file: &Path,
    known: &mut HashSet<String>,
) -> Result<(), ImportIssue> {
    let state = app.state::<AppState>();
    let Some(text) = file.to_str() else {
        return Err(issue(
            file,
            ImportIssueKind::Unreadable,
            "the path is not valid Unicode",
        ));
    };
    // Windows paths ignore case.
    if !known.insert(text.to_lowercase()) {
        return Err(issue(file, ImportIssueKind::AlreadyImported, ""));
    }
    // Checked first: probing a cloud-only file would download all of it.
    if is_cloud_only(file) {
        return Err(issue(file, ImportIssueKind::CloudOnly, ""));
    }
    let info = probe(&state.tools.ffprobe, file)
        .map_err(|error| issue(file, ImportIssueKind::Unreadable, error.to_string()))?;
    if info.video.is_none() {
        return Err(issue(file, ImportIssueKind::NoVideo, ""));
    }
    let flags = classify(&info, file);
    let hash = fast_hash(file)
        .map_err(|error| issue(file, ImportIssueKind::Unreadable, error.to_string()))?;

    let new = NewAsset {
        original_path: text,
        fast_hash: &hash,
        probe: &info,
        flags,
    };
    let mut guard = state.project();
    let added = match guard.as_mut().filter(|open| open.path == project_path) {
        Some(open) => open.store.add_asset(new).map(|asset| {
            // With a sequence, a video imported goes to its end (ADR 0025,
            // item 8). The video stays imported if that fails.
            let appended = ae_sequence::append_if_assembled(&mut open.store, &asset);
            (asset, appended)
        }),
        // The project was closed or replaced while importing.
        None => {
            return Err(issue(
                file,
                ImportIssueKind::Unreadable,
                "the project is no longer open",
            ))
        }
    };
    drop(guard);
    let (asset, appended) =
        added.map_err(|error| issue(file, ImportIssueKind::Unreadable, error.to_string()))?;
    tracing::info!(path = %text, id = asset.id.0, ?flags, "media imported");
    // The work is queued before the asset is announced, so the interface
    // never sees an asset that nothing is preparing.
    prepare(app, project_path, &asset);
    state.sink.send(AppEvent::Asset(asset_view(app, &asset)));
    match appended {
        Ok(Some(_)) => {
            tracing::info!(id = asset.id.0, "media added at the end of the sequence");
            Ok(())
        }
        Ok(None) => Ok(()),
        Err(error) => {
            tracing::error!(id = asset.id.0, %error, "media not added to the sequence");
            Err(issue(
                file,
                ImportIssueKind::NotInSequence,
                error.to_string(),
            ))
        }
    }
}

/// Imports files and folders (searched recursively) into the open project.
/// Each imported asset is announced through the event channel as it is added.
#[tauri::command]
pub async fn import_paths(
    app: AppHandle,
    paths: Vec<String>,
) -> Result<ImportOutcome, CommandError> {
    blocking(move || {
        let state = app.state::<AppState>();
        let (project_path, mut known) = state.with_project(|open| {
            let known = open
                .store
                .assets()?
                .into_iter()
                .map(|asset| asset.original_path.to_lowercase())
                .collect::<HashSet<String>>();
            Ok((open.path.clone(), known))
        })?;
        let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
        let expanded = expand_media_paths(&paths);
        let files = expanded.files;
        let mut outcome = ImportOutcome {
            found: files.len() as u32,
            imported: 0,
            issues: expanded
                .unread
                .into_iter()
                .map(|folder| {
                    tracing::warn!(folder = %folder.path.display(), reason = %folder.reason, "folder left out of the import");
                    ImportIssue {
                        path: folder.path.display().to_string(),
                        kind: ImportIssueKind::UnreadableFolder,
                        detail: folder.reason,
                    }
                })
                .collect(),
        };
        for file in &files {
            match import_file(&app, &project_path, file, &mut known) {
                Ok(()) => outcome.imported += 1,
                Err(issue) => outcome.issues.push(issue),
            }
        }
        Ok(outcome)
    })
    .await
}

/// Queues again what an asset still lacks: its proxy, its thumbnails and its
/// analyses. For when an attempt failed or was cancelled; what is ready or
/// already being made is left alone.
#[tauri::command]
pub async fn prepare_asset(app: AppHandle, asset_id: u32) -> Result<(), CommandError> {
    blocking(move || {
        let state = app.state::<AppState>();
        let (path, asset) = state.with_project(|open| {
            let asset = open
                .store
                .assets()?
                .into_iter()
                .find(|asset| asset.id.0 == i64::from(asset_id))
                .ok_or_else(|| CommandError::new(ErrorCode::UnknownAsset, asset_id.to_string()))?;
            Ok((open.path.clone(), asset))
        })?;
        prepare(&app, &path, &asset);
        Ok(())
    })
    .await
}

/// Chooses which audio track carries the voice. What depends on it (the
/// proxy and the analyses) is made for that track, or found in the cache.
/// Tells the interface about an asset that now points at another file, and
/// queues what it still lacks there.
fn relinked(app: &AppHandle, project: &Path, asset: &MediaAsset) -> AssetView {
    tracing::info!(asset = asset.id.0, file = %asset.original_path, "missing media found again");
    prepare(app, project, asset);
    let view = asset_view(app, asset);
    app.state::<AppState>()
        .sink
        .send(AppEvent::Asset(view.clone()));
    view
}

/// Points a missing asset at `path`, chosen by the user. Refused when the file
/// does not have the content the asset was imported with.
#[tauri::command]
pub async fn relink_asset(
    app: AppHandle,
    asset_id: u32,
    path: String,
) -> Result<AssetView, CommandError> {
    blocking(move || {
        let state = app.state::<AppState>();
        let (project, asset) = state.with_project(|open| {
            let id = ae_core::project::AssetId(i64::from(asset_id));
            match open.store.relink(id, Path::new(&path))? {
                Relinked::Done => {}
                Relinked::DifferentContent => {
                    return Err(CommandError::new(ErrorCode::DifferentFile, path.clone()))
                }
                Relinked::UnknownAsset => {
                    return Err(CommandError::new(
                        ErrorCode::UnknownAsset,
                        asset_id.to_string(),
                    ))
                }
            }
            let asset = open
                .store
                .assets()?
                .into_iter()
                .find(|asset| asset.id == id)
                .ok_or_else(|| CommandError::new(ErrorCode::UnknownAsset, asset_id.to_string()))?;
            Ok((open.path.clone(), asset))
        })?;
        Ok(relinked(&app, &project, &asset))
    })
    .await
}

/// Looks in `folder` (and its subfolders) for every missing asset of the
/// project, by name and content, then by size and content, and points each
/// one found at its file.
#[tauri::command]
pub async fn relink_from_folder(
    app: AppHandle,
    folder: String,
) -> Result<RelinkOutcome, CommandError> {
    blocking(move || {
        let state = app.state::<AppState>();
        let missing: Vec<MediaAsset> = state.with_project(|open| {
            Ok(open
                .store
                .assets()?
                .into_iter()
                .filter(|asset| !Path::new(&asset.original_path).is_file())
                .collect())
        })?;
        let expanded = expand_media_paths(&[PathBuf::from(&folder)]);
        let search = find_moved(&missing, &expanded.files);
        let mut unreadable: Vec<String> = expanded
            .unread
            .into_iter()
            .map(|folder| format!("{}: {}", folder.path.display(), folder.reason))
            .collect();
        unreadable.extend(
            search
                .unreadable
                .iter()
                .map(|(path, reason)| format!("{}: {reason}", path.display())),
        );
        for line in &unreadable {
            tracing::warn!(entry = %line, "left out of the search for missing media");
        }
        let mut relinked_count = 0;
        for (id, path) in &search.found {
            let found = state.with_project(|open| {
                if open.store.relink(*id, path)? != Relinked::Done {
                    return Ok(None);
                }
                let asset = open
                    .store
                    .assets()?
                    .into_iter()
                    .find(|asset| asset.id == *id);
                Ok(asset.map(|asset| (open.path.clone(), asset)))
            })?;
            if let Some((project, asset)) = found {
                relinked(&app, &project, &asset);
                relinked_count += 1;
            }
        }
        Ok(RelinkOutcome {
            relinked: relinked_count,
            still_missing: u32::try_from(missing.len()).unwrap_or(u32::MAX) - relinked_count,
            unreadable,
        })
    })
    .await
}

#[tauri::command]
pub async fn set_voice_track(
    app: AppHandle,
    asset_id: u32,
    track: u32,
) -> Result<AssetView, CommandError> {
    blocking(move || {
        let state = app.state::<AppState>();
        let (path, asset) = state.with_project(|open| {
            let asset = open
                .store
                .assets()?
                .into_iter()
                .find(|asset| asset.id.0 == i64::from(asset_id))
                .ok_or_else(|| CommandError::new(ErrorCode::UnknownAsset, asset_id.to_string()))?;
            if track as usize >= asset.probe.audio.len() {
                return Err(CommandError::new(
                    ErrorCode::Conflict,
                    format!("the media has no audio track {track}"),
                ));
            }
            open.store
                .set_voice_track(asset.id, track, VoiceChoice::User)?;
            Ok((
                open.path.clone(),
                MediaAsset {
                    voice_track: track,
                    voice_choice: VoiceChoice::User,
                    ..asset
                },
            ))
        })?;
        tracing::info!(asset = asset.id.0, track, "voice track chosen");
        prepare(&app, &path, &asset);
        let view = asset_view(&app, &asset);
        state.sink.send(AppEvent::Asset(view.clone()));
        Ok(view)
    })
    .await
}

#[tauri::command]
pub fn tasks_snapshot(state: State<'_, AppState>) -> Vec<TaskView> {
    state
        .tasks
        .snapshot()
        .iter()
        .filter_map(TaskView::new)
        .collect()
}

#[tauri::command]
pub fn cancel_task(state: State<'_, AppState>, id: u32) -> bool {
    state.tasks.cancel(TaskId(u64::from(id)))
}

/// Starts the export of one asset to `output_path` with `options` and
/// returns the task id: cuts, gains, subtitles and voice chain.
#[tauri::command]
pub async fn export_asset(
    app: AppHandle,
    asset_id: u32,
    output_path: String,
    options: ExportOptionsView,
) -> Result<u32, CommandError> {
    blocking(move || {
        let state = app.state::<AppState>();
        let settings = settings_from(&options)?;
        // The edits are read now: what is exported is the project as it was
        // when the user asked, whatever is edited while the task runs.
        let sounds = crate::effects::catalog(&state.paths)?;
        let (asset, edits) = state.with_project(|open| {
            let asset = open
                .store
                .assets()?
                .into_iter()
                .find(|asset| asset.id.0 == i64::from(asset_id))
                .ok_or_else(|| CommandError::new(ErrorCode::UnknownAsset, asset_id.to_string()))?;
            let edits = read_edits(&open.store, &asset, &sounds, &state.paths.cache)
                .map_err(batch_command_error)?;
            Ok((asset, edits))
        })?;
        // Said now, before a task starts: an effect that should be heard
        // names a sound the library does not have.
        if let Some(effect) = ae_effects::bus::audible(&edits.effects)
            .into_iter()
            .find(|effect| effect.missing)
        {
            return Err(CommandError::new(
                ErrorCode::MissingSound,
                effect.sound.clone(),
            ));
        }
        // A deleted kit or a missing opener is told now, with its name.
        if let Some(brand) = &edits.brand {
            ae_brand::check_brand(brand)?;
        }
        if settings.plan(&asset.probe, &asset.flags).is_none() && asset.probe.video.is_some() {
            return Err(CommandError::new(
                ErrorCode::InvalidExportSettings,
                format!("{options:?}"),
            ));
        }
        let fonts = match &edits.scene {
            Some(_) => ae_captions::all_fonts(&state.paths.fonts())?,
            None => Vec::new(),
        };
        // A missing font is told now, not as a failed task later.
        if let Some(scene) = &edits.scene {
            check_fonts(&Subtitles {
                scene,
                fonts: &fonts,
            })
            .map_err(|error| CommandError::new(ErrorCode::MissingFont, error.to_string()))?;
        }
        let mut output = PathBuf::from(output_path);
        if output
            .extension()
            .is_none_or(|extension| !extension.eq_ignore_ascii_case("mp4"))
        {
            output.as_mut_os_string().push(".mp4");
        }
        let input = PathBuf::from(&asset.original_path);
        if is_same_file(&input, &output)? {
            return Err(CommandError::new(
                ErrorCode::WouldOverwriteSource,
                asset.original_path,
            ));
        }

        let subject = output
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let spec = TaskSpec {
            label: TaskKind::Export.label(&subject),
            priority: Priority::Render,
            class: ResourceClass::Encode,
            user_initiated: true,
        };
        let task_app = app.clone();
        let id = state.tasks.submit(spec, move |context| {
            let state = task_app.state::<AppState>();
            context.progress(0.0, "encoding");
            // Only what the export needs: no model is loaded.
            let models = ModelStore::new(state.paths.local.join("models"));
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
            let exported = export_edits(
                &asset,
                &edits,
                &output,
                settings,
                &env,
                context.cancel_token(),
                |fraction| {
                    // The last part of the bar is the validation of the file.
                    context.progress(fraction * 0.95, "encoding");
                },
            );
            match exported {
                Ok(exported) => {
                    tracing::info!(output = %output.display(), report = ?exported.report,
                        files = ?exported.subtitle_files, "export finished");
                    Ok(())
                }
                // Whatever the step, an error after a cancellation is the
                // cancellation.
                Err(_) if context.cancel_token().is_cancelled() => Err(TaskError::Cancelled),
                Err(error) => Err(TaskError::Failed(describe(&error))),
            }
        });
        Ok(u32::try_from(id.0).unwrap_or(u32::MAX))
    })
    .await
}

pub(crate) fn batch_command_error(error: BatchError) -> CommandError {
    match error {
        BatchError::Store(error) => error.into(),
        // A missing music file or an unanalysed video has its own message.
        BatchError::Tracks(error) => error.into(),
        // In a sequence, the message names the video that is not analysed.
        BatchError::SequenceNotAnalysed(name) => {
            CommandError::new(ErrorCode::SequenceNotAnalysed, name)
        }
        error => CommandError::new(ErrorCode::Internal, describe(&error)),
    }
}

/// `Windows 10.0.19045.3803` from the line `ver` prints, whatever its language.
fn windows_build(ver_line: &str) -> Option<String> {
    let number = ver_line
        .split(|character: char| !(character.is_ascii_digit() || character == '.'))
        .find(|part| part.matches('.').count() >= 2)?;
    Some(format!("Windows {number}"))
}

fn os_description() -> String {
    let fallback = || std::env::consts::OS.to_owned();
    if !cfg!(windows) {
        return fallback();
    }
    // `ver` prints the localized product name, in the OEM code page, and the
    // build number. Only the number is kept: it reads the same everywhere.
    tool_version(Path::new("cmd"), &["/C", "ver"])
        .and_then(|line| windows_build(&line))
        .unwrap_or_else(fallback)
}

/// Writes an error of the interface to the log: the webview has no log of
/// its own, and a failure that starts there must be found in the report.
#[tauri::command]
pub fn log_webview_error(message: String) {
    tracing::error!(target: "webview", "{message}");
}

/// Writes the diagnostics report to `output_path`.
#[tauri::command]
pub async fn export_diagnostics(app: AppHandle, output_path: String) -> Result<(), CommandError> {
    blocking(move || {
        let state = app.state::<AppState>();
        let ffmpeg = tool_version(&state.tools.ffmpeg, &["-version"]);
        let encoders: Vec<&str> = state
            .encoders()
            .iter()
            .map(|encoder| encoder.ffmpeg_name())
            .collect();
        let header = ReportHeader {
            app_version: env!("CARGO_PKG_VERSION"),
            os: &os_description(),
            cores: std::thread::available_parallelism().map_or(1, usize::from),
            ffmpeg: ffmpeg.as_deref(),
            encoders: &encoders,
            now_ms: now_ms(),
        };
        let home = std::env::var("USERPROFILE").ok();
        let report = build_report(&header, &state.paths.logs, home.as_deref());
        std::fs::write(&output_path, report)?;
        tracing::info!(output = %output_path, "diagnostics exported");
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::windows_build;

    #[test]
    fn the_windows_build_is_read_in_any_language() {
        assert_eq!(
            windows_build("Microsoft Windows [vers\u{fffd}o 10.0.19045.3803]").as_deref(),
            Some("Windows 10.0.19045.3803")
        );
        assert_eq!(
            windows_build("Microsoft Windows [Version 10.0.26100.1]").as_deref(),
            Some("Windows 10.0.26100.1")
        );
        assert_eq!(windows_build("no numbers here"), None);
    }
}
