//! Updates of the app (docs/adr/0016-decisoes-da-sprint-6.md, item 16).
//!
//! The Tauri updater checks only when the user asks, downloads as a task
//! that can be cancelled, verifies the signature with the public key of
//! `tauri.conf.json` and runs the new installer, which closes the app. With
//! no public key in the configuration the updater is not registered and the
//! settings screen does not offer it.

use std::sync::mpsc::{channel, RecvTimeoutError};
use std::time::Duration;

use ae_tasks::{Priority, ResourceClass, TaskError, TaskSpec};
use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::UpdaterExt;

use crate::dto::{CommandError, ErrorCode, TaskKind};
use crate::state::AppState;

/// Whether this build can update itself.
pub struct UpdaterReady(pub bool);

/// Whether the configuration carries the public key that signs updates.
pub fn configured(config: &tauri::Config) -> bool {
    config
        .plugins
        .0
        .get("updater")
        .and_then(|updater| updater.get("pubkey"))
        .and_then(|key| key.as_str())
        .is_some_and(|key| !key.trim().is_empty())
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpdaterView {
    pub available: bool,
    pub current_version: String,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpdateView {
    pub version: String,
    /// What changed, as published with the release.
    pub notes: Option<String>,
}

fn ready(app: &AppHandle) -> Result<(), CommandError> {
    if app.state::<UpdaterReady>().0 {
        Ok(())
    } else {
        Err(CommandError::new(
            ErrorCode::UpdateCheck,
            "this build has no update key",
        ))
    }
}

fn check_error(error: tauri_plugin_updater::Error) -> CommandError {
    CommandError::new(ErrorCode::UpdateCheck, error.to_string())
}

async fn find(app: &AppHandle) -> Result<Option<tauri_plugin_updater::Update>, CommandError> {
    ready(app)?;
    app.updater()
        .map_err(check_error)?
        .check()
        .await
        .map_err(check_error)
}

#[tauri::command]
pub fn updater_view(app: AppHandle) -> UpdaterView {
    UpdaterView {
        available: app.state::<UpdaterReady>().0,
        current_version: app.package_info().version.to_string(),
    }
}

/// Asks the update server for a newer version; `None` when this one is the
/// newest.
#[tauri::command]
pub async fn check_for_update(app: AppHandle) -> Result<Option<UpdateView>, CommandError> {
    Ok(find(&app).await?.map(|update| UpdateView {
        version: update.version,
        notes: update.body,
    }))
}

enum Download {
    Progress(f32),
    Done(Result<Vec<u8>, tauri_plugin_updater::Error>),
}

/// Downloads the newer version as a task and installs it, which closes the
/// app. Refused while other tasks run, so that none is cut short. Returns
/// the task id.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<u32, CommandError> {
    {
        let state = app.state::<AppState>();
        if !state.tasks.snapshot().is_empty() {
            return Err(CommandError::new(
                ErrorCode::TasksRunning,
                "tasks are running",
            ));
        }
    }
    let update = find(&app)
        .await?
        .ok_or_else(|| CommandError::new(ErrorCode::UpdateCheck, "there is no newer version"))?;
    let state = app.state::<AppState>();
    let spec = TaskSpec {
        label: TaskKind::Update.label(&update.version),
        priority: Priority::Transcription,
        class: ResourceClass::Io,
        user_initiated: true,
    };
    let task = state.tasks.submit(spec, move |context| {
        let (sender, receiver) = channel();
        let progress = sender.clone();
        let downloading = update.clone();
        let handle = tauri::async_runtime::spawn(async move {
            let mut received = 0u64;
            let result = downloading
                .download(
                    |chunk, total| {
                        received += chunk as u64;
                        if let Some(total) = total.filter(|total| *total > 0) {
                            // The receiver only goes away with the task.
                            let _ =
                                progress.send(Download::Progress(received as f32 / total as f32));
                        }
                    },
                    || {},
                )
                .await;
            let _ = sender.send(Download::Done(result));
        });
        let bytes = loop {
            match receiver.recv_timeout(Duration::from_millis(200)) {
                Ok(Download::Progress(fraction)) => context.progress(fraction, "downloading"),
                Ok(Download::Done(result)) => {
                    break result.map_err(|error| TaskError::Failed(error.to_string()))?
                }
                Err(RecvTimeoutError::Timeout) => {
                    if context.cancel_token().is_cancelled() {
                        handle.abort();
                        return Err(TaskError::Cancelled);
                    }
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(TaskError::Failed("the download stopped".into()))
                }
            }
        };
        context.progress(1.0, "installing");
        tracing::info!(version = %update.version, "installing the update; the app closes");
        update
            .install(bytes)
            .map_err(|error| TaskError::Failed(error.to_string()))
    });
    Ok(u32::try_from(task.0).unwrap_or(u32::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_updater_needs_a_public_key() {
        let mut config: tauri::Config =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        config.plugins.0.remove("updater");
        assert!(!configured(&config));
        config.plugins.0.insert(
            "updater".into(),
            serde_json::json!({ "pubkey": " ", "endpoints": [] }),
        );
        assert!(!configured(&config));
        config.plugins.0.insert(
            "updater".into(),
            serde_json::json!({ "pubkey": "dW50cnVzdGVkIGNvbW1lbnQ=", "endpoints": [] }),
        );
        assert!(configured(&config));
    }
}
