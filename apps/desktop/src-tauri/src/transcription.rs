//! Commands of the transcription: the models, transcribing a media file,
//! and editing it by its words (docs/ESPECIFICACAO.md sections 9.2 and 9.3).

use std::path::{Path, PathBuf};

use ae_analysis::{jobs, load_voice_activity, VadParams, Versions};
use ae_core::analysis::AnalysisKind;
use ae_core::ops::{OpKind, OpState, SourceRange};
use ae_core::project::{AssetId, MediaAsset};
use ae_core::words::WordId;
use ae_store::TranscriptInfo;
use ae_tasks::{Priority, ResourceClass, TaskError, TaskSpec};
use ae_transcribe::{
    detect_hardware, identify, manifest, model, recommended, Audio, Job, ModelError, ModelSpec,
    ModelStore, TranscribeError, TranscribeOptions,
};
use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::dto::{AppEvent, CommandError, ErrorCode, TaskKind};
use crate::edits::{edit, EditView};
use crate::paths::AppPaths;
use crate::settings;
use crate::state::AppState;

/// Language of the transcription; the product is in Portuguese.
const LANGUAGE: &str = "pt";
/// Key of the glossary among the settings of a project.
const GLOSSARY: &str = "glossary";

fn models_dir(paths: &AppPaths) -> PathBuf {
    paths.local.join("models")
}

fn settings_file(paths: &AppPaths) -> PathBuf {
    paths.config.join("settings.json")
}

impl From<ModelError> for CommandError {
    fn from(error: ModelError) -> Self {
        let code = match &error {
            ModelError::WrongFile { .. } => ErrorCode::WrongModelFile,
            ModelError::Io(_) => ErrorCode::Io,
            ModelError::Network(_) | ModelError::InsecureUrl(_) => ErrorCode::Network,
            ModelError::UnknownModel(_) | ModelError::Manifest(_) | ModelError::Cancelled => {
                ErrorCode::Internal
            }
        };
        Self::new(code, error.to_string())
    }
}

/// The model to transcribe with: the one chosen in the settings, or the one
/// the hardware profile recommends.
fn chosen(paths: &AppPaths) -> Result<&'static ModelSpec, CommandError> {
    let picked = settings::load(&settings_file(paths)).transcription_model;
    if let Some(id) = picked {
        match model(&id) {
            Ok(spec) => return Ok(spec),
            // A model of an older version that this one no longer knows:
            // the recommended one is used, and the settings screen shows it.
            Err(error) => {
                tracing::warn!(%id, %error, "the chosen model is unknown; using the recommended one")
            }
        }
    }
    Ok(recommended(&detect_hardware())?.model)
}

/// The models folder, the model to transcribe with and whether it runs on
/// the GPU: what a batch needs to transcribe like the editor does.
pub(crate) fn model_choice(paths: &AppPaths) -> Result<(PathBuf, String, bool), CommandError> {
    let spec = chosen(paths)?;
    Ok((models_dir(paths), spec.id.clone(), on_gpu(spec)))
}

/// Whether `spec` runs on the GPU here: only in a build that can, with a
/// dedicated card large enough (docs/adr/0006).
fn on_gpu(spec: &ModelSpec) -> bool {
    let hardware = detect_hardware();
    hardware.gpu_build
        && hardware.dedicated_vram_gb.unwrap_or(0.0) >= f64::from(spec.min_vram_gb.max(4))
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ModelView {
    pub id: String,
    pub size_mb: u32,
    pub installed: bool,
    /// Of an unfinished download, what is already on disk.
    pub downloaded_mb: u32,
    pub min_ram_gb: u32,
    pub recommended: bool,
    pub selected: bool,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ModelsView {
    pub models: Vec<ModelView>,
    /// Memory of the machine, in tenths of a GB.
    pub ram_tenths_gb: u32,
    /// Memory of the dedicated GPU, in tenths of a GB, if there is one.
    pub vram_tenths_gb: Option<u32>,
    /// Whether the selected model runs on the GPU.
    pub uses_gpu: bool,
}

fn mb(bytes: u64) -> u32 {
    u32::try_from(bytes / 1_000_000).unwrap_or(u32::MAX)
}

fn tenths(gb: f64) -> u32 {
    (gb * 10.0).round().clamp(0.0, f64::from(u32::MAX)) as u32
}

/// The models, which are on this machine and which one is used.
#[tauri::command]
pub async fn models_view(app: AppHandle) -> Result<ModelsView, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let store = ModelStore::new(models_dir(&state.paths));
        let hardware = detect_hardware();
        let best = recommended(&hardware)?.model;
        let selected = chosen(&state.paths)?;
        let models = manifest()?
            .iter()
            .map(|spec| ModelView {
                id: spec.id.clone(),
                size_mb: mb(spec.size_bytes),
                installed: store.is_installed(spec),
                downloaded_mb: mb(store.downloaded(spec)),
                min_ram_gb: spec.min_ram_gb,
                recommended: spec.id == best.id,
                selected: spec.id == selected.id,
            })
            .collect();
        Ok(ModelsView {
            models,
            ram_tenths_gb: tenths(hardware.ram_gb),
            vram_tenths_gb: hardware.dedicated_vram_gb.map(tenths),
            uses_gpu: on_gpu(selected),
        })
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

/// Chooses the model to transcribe with.
#[tauri::command]
pub async fn select_model(app: AppHandle, id: String) -> Result<(), CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        model(&id)?;
        let file = settings_file(&state.paths);
        let mut current = settings::load(&file);
        current.transcription_model = Some(id);
        settings::save(&file, &current)?;
        Ok(())
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

fn model_task_error(error: ModelError) -> TaskError {
    match error {
        ModelError::Cancelled => TaskError::Cancelled,
        other => TaskError::Failed(other.to_string()),
    }
}

/// Starts downloading a model, going on from an unfinished download.
/// Returns the task id.
#[tauri::command]
pub fn download_model(app: AppHandle, id: String) -> Result<u32, CommandError> {
    let spec = model(&id)?;
    let state = app.state::<AppState>();
    let store = ModelStore::new(models_dir(&state.paths));
    let spec_task = TaskSpec {
        label: TaskKind::Model.label(&spec.id),
        priority: Priority::Transcription,
        class: ResourceClass::Io,
        user_initiated: true,
    };
    let task = state.tasks.submit(spec_task, move |context| {
        store
            .download(spec, context.cancel_token(), |done, total| {
                context.progress(done as f32 / total.max(1) as f32, "downloading");
            })
            .map_err(model_task_error)
    });
    Ok(u32::try_from(task.0).unwrap_or(u32::MAX))
}

/// Starts copying a model file the user already has, after recognising it
/// by its size. Returns the task id.
#[tauri::command]
pub async fn import_model(app: AppHandle, path: String) -> Result<u32, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let source = PathBuf::from(path);
        let spec = identify(&source)?.ok_or_else(|| {
            CommandError::new(ErrorCode::WrongModelFile, source.display().to_string())
        })?;
        let state = app.state::<AppState>();
        let store = ModelStore::new(models_dir(&state.paths));
        let spec_task = TaskSpec {
            label: TaskKind::Model.label(&spec.id),
            priority: Priority::Transcription,
            class: ResourceClass::Io,
            user_initiated: true,
        };
        let task = state.tasks.submit(spec_task, move |context| {
            store
                .import(spec, &source, context.cancel_token(), |done, total| {
                    context.progress(done as f32 / total.max(1) as f32, "copying");
                })
                .map_err(model_task_error)
        });
        Ok(u32::try_from(task.0).unwrap_or(u32::MAX))
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

/// Removes a model, and any unfinished download of it, from this machine.
#[tauri::command]
pub async fn remove_model(app: AppHandle, id: String) -> Result<(), CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let spec = model(&id)?;
        ModelStore::new(models_dir(&state.paths)).remove(spec)?;
        tracing::info!(model = %spec.id, "model removed");
        Ok(())
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

/// Stretches of speech of an asset, from the voice detection in the cache.
fn speech_of(paths: &AppPaths, asset: &MediaAsset) -> Result<Vec<SourceRange>, CommandError> {
    let subject = ae_cuts::subject(asset);
    if subject.voice_track.is_none() {
        return Err(CommandError::new(
            ErrorCode::NoAudio,
            asset.original_path.clone(),
        ));
    }
    let job = jobs(&paths.cache, &subject, &Versions::default())
        .into_iter()
        .find(|job| job.kind == AnalysisKind::Vad && job.is_cached())
        .ok_or_else(|| CommandError::new(ErrorCode::NotAnalysed, "vad"))?;
    let activity = load_voice_activity(&job.path)
        .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?;
    Ok(activity.speech_ranges(&VadParams::default()))
}

/// The glossary of the project. One that cannot be read is an error, not an
/// empty list: an empty one would be saved over it.
fn glossary_of(store: &ae_store::ProjectStore) -> Result<Vec<String>, CommandError> {
    match store.setting(GLOSSARY)? {
        None => Ok(Vec::new()),
        Some(value) => serde_json::from_value(value).map_err(|error| {
            CommandError::new(
                ErrorCode::Corrupt,
                format!("the glossary of the project cannot be read: {error}"),
            )
        }),
    }
}

fn transcribe_error(error: TranscribeError) -> TaskError {
    match error {
        TranscribeError::Cancelled => TaskError::Cancelled,
        other => TaskError::Failed(other.to_string()),
    }
}

/// Starts transcribing an asset with the chosen model. The words enter the
/// project as one command, with the fillers and takes found in them as
/// suggestions. Returns the task id.
#[tauri::command]
pub async fn transcribe_asset(app: AppHandle, asset_id: u32) -> Result<u32, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let (project_path, asset, glossary) = state.with_project(|open| {
            let asset = asset_by_id(&open.store, asset_id)?;
            let glossary =
                crate::brand::with_kit_glossary(&open.store, &asset, &glossary_of(&open.store)?)?;
            Ok((open.path.clone(), asset, glossary))
        })?;
        let speech = speech_of(&state.paths, &asset)?;
        let spec = chosen(&state.paths)?;
        let models = ModelStore::new(models_dir(&state.paths));
        if !models.is_installed(spec) {
            return Err(CommandError::new(ErrorCode::ModelMissing, spec.id.clone()));
        }
        let threads = std::thread::available_parallelism()
            .map_or(4, |count| count.get() / 2)
            .max(1);
        let options = TranscribeOptions {
            language: LANGUAGE.to_owned(),
            glossary,
            threads: u16::try_from(threads).unwrap_or(4),
        };
        let subject = Path::new(&asset.original_path)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let use_gpu = on_gpu(spec);
        let task_spec = TaskSpec {
            label: TaskKind::Transcription.label(&subject),
            priority: Priority::Transcription,
            // One model in memory at a time, whether on the GPU or not.
            class: ResourceClass::GpuHeavy,
            user_initiated: true,
        };
        let task_app = app.clone();
        let task = state.tasks.submit(task_spec, move |context| {
            let state = task_app.state::<AppState>();
            let job = Job {
                audio: Audio {
                    ffmpeg: &state.tools.ffmpeg,
                    media: Path::new(&asset.original_path),
                    track: asset.voice_track,
                    duration: asset.probe.duration,
                },
                fast_hash: &asset.fast_hash,
                cache_root: &state.paths.cache,
                model: spec,
                models: &models,
                use_gpu,
                options: &options,
            };
            let done = job
                .run(&speech, context.cancel_token(), |fraction, stage| {
                    context.progress(fraction * 0.98, stage);
                })
                .map_err(transcribe_error)?;
            // Into the project, if it is still the one open.
            let mut guard = state.project();
            if let Some(open) = guard.as_mut().filter(|open| open.path == project_path) {
                let words = ae_cuts::words_from(
                    &asset,
                    done.transcript
                        .words
                        .into_iter()
                        .map(|word| (word.text, word.start, word.end, word.confidence)),
                );
                let info = TranscriptInfo {
                    model: spec.id.clone(),
                    language: LANGUAGE.to_owned(),
                    cache_key: done.cache_key,
                };
                ae_cuts::adopt_transcript(&mut open.store, &asset, info, words, &speech)
                    .map_err(|error| TaskError::Failed(error.to_string()))?;
                drop(guard);
                state.sink.send(AppEvent::Edited(
                    u32::try_from(asset.id.0).unwrap_or(u32::MAX),
                ));
            }
            Ok(())
        });
        Ok(u32::try_from(task.0).unwrap_or(u32::MAX))
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

fn asset_by_id(store: &ae_store::ProjectStore, asset_id: u32) -> Result<MediaAsset, CommandError> {
    store
        .assets()?
        .into_iter()
        .find(|asset| asset.id == AssetId(i64::from(asset_id)))
        .ok_or_else(|| CommandError::new(ErrorCode::UnknownAsset, asset_id.to_string()))
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WordView {
    pub id: u32,
    pub text: String,
    pub start_ms: u32,
    pub end_ms: u32,
    /// How sure the model was, in per cent; 100 once confirmed or corrected.
    pub confidence: u8,
    pub filler: bool,
    /// An accepted cut removes it from the result.
    pub removed: bool,
    /// A cut suggested over it (filler or take), not yet decided.
    pub suggestion: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptView {
    pub asset_id: u32,
    /// Model that made the transcript; `None` before there is one.
    pub model: Option<String>,
    pub words: Vec<WordView>,
}

fn millis(time: ae_core::time::Micros) -> u32 {
    u32::try_from(time.0.max(0) / 1000).unwrap_or(u32::MAX)
}

/// The transcript of an asset, with what the edits did to each word.
#[tauri::command]
pub async fn transcript_view(
    app: AppHandle,
    asset_id: u32,
) -> Result<TranscriptView, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<AppState>().with_project(|open| {
            let asset = asset_by_id(&open.store, asset_id)?;
            let info = open.store.transcript_info(asset.id)?;
            let words = open.store.words(asset.id)?;
            let operations = open.store.operations(Some(asset.id))?;
            let removed = ae_cuts::removed_words(&words, &operations);
            let pending: Vec<_> = operations
                .iter()
                .filter(|operation| {
                    operation.kind == OpKind::Cut && operation.state == OpState::Suggested
                })
                .collect();
            let views = words
                .iter()
                .zip(removed)
                .map(|(word, removed)| WordView {
                    id: u32::try_from(word.id.0).unwrap_or(u32::MAX),
                    text: word.text.clone(),
                    start_ms: millis(word.start),
                    end_ms: millis(word.end),
                    confidence: (word.confidence.clamp(0.0, 1.0) * 100.0).round() as u8,
                    filler: word.is_filler,
                    removed,
                    suggestion: pending
                        .iter()
                        .find(|operation| {
                            operation
                                .range
                                .intersection(word.range())
                                .is_some_and(|common| {
                                    common.duration().0 * 2 > word.range().duration().0
                                })
                        })
                        .and_then(|operation| u32::try_from(operation.id.0).ok()),
                })
                .collect();
            Ok(TranscriptView {
                asset_id,
                model: info.map(|info| info.model),
                words: views,
            })
        })
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

fn word_ids(ids: &[u32]) -> Vec<WordId> {
    ids.iter().map(|&id| WordId(i64::from(id))).collect()
}

/// Deletes words from the text: the video is cut where they are.
#[tauri::command]
pub async fn delete_words(
    app: AppHandle,
    asset_id: u32,
    word_ids: Vec<u32>,
) -> Result<EditView, CommandError> {
    edit(app, asset_id, move |_, store, asset| {
        ae_cuts::delete_words(store, asset, &self::word_ids(&word_ids))?;
        Ok(())
    })
    .await
}

/// Brings deleted words back.
#[tauri::command]
pub async fn restore_words(
    app: AppHandle,
    asset_id: u32,
    word_ids: Vec<u32>,
) -> Result<EditView, CommandError> {
    edit(app, asset_id, move |_, store, asset| {
        ae_cuts::restore_words(store, asset, &self::word_ids(&word_ids))?;
        Ok(())
    })
    .await
}

/// Corrects the text of one word, or confirms it when the text is the same.
#[tauri::command]
pub async fn correct_word(
    app: AppHandle,
    asset_id: u32,
    word_id: u32,
    text: String,
) -> Result<EditView, CommandError> {
    edit(app, asset_id, move |_, store, asset| {
        ae_cuts::correct_word(store, asset, WordId(i64::from(word_id)), &text)?;
        Ok(())
    })
    .await
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReplaceOutcome {
    pub edits: EditView,
    /// How many words changed.
    pub replaced: u32,
}

/// Replaces a word everywhere in the text, without touching any cut.
#[tauri::command]
pub async fn replace_text(
    app: AppHandle,
    asset_id: u32,
    find: String,
    replacement: String,
) -> Result<ReplaceOutcome, CommandError> {
    let count = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    let counted = std::sync::Arc::clone(&count);
    let edits = edit(app, asset_id, move |_, store, asset| {
        let (_, replaced) = ae_cuts::replace_text(store, asset, &find, &replacement)?;
        counted.store(
            u32::try_from(replaced).unwrap_or(u32::MAX),
            std::sync::atomic::Ordering::SeqCst,
        );
        Ok(())
    })
    .await?;
    Ok(ReplaceOutcome {
        edits,
        replaced: count.load(std::sync::atomic::Ordering::SeqCst),
    })
}

/// The terms of the project that the transcription writes the user's way.
#[tauri::command]
pub async fn project_glossary(app: AppHandle) -> Result<Vec<String>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<AppState>()
            .with_project(|open| glossary_of(&open.store))
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

#[tauri::command]
pub async fn set_project_glossary(app: AppHandle, terms: Vec<String>) -> Result<(), CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let terms: Vec<String> = terms
            .iter()
            .map(|term| term.trim().to_owned())
            .filter(|term| !term.is_empty())
            .collect();
        app.state::<AppState>().with_project(|open| {
            open.store
                .set_setting(GLOSSARY, &serde_json::json!(terms))?;
            Ok(())
        })
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_glossary_that_cannot_be_read_is_an_error_not_an_empty_list() {
        let dir =
            std::env::temp_dir().join(format!("pareceredit-glossário-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store =
            ae_store::ProjectStore::create(&dir.join("projeto.autoedit"), "projeto", "test")
                .unwrap();
        assert!(glossary_of(&store).unwrap().is_empty());
        store
            .set_setting(GLOSSARY, &serde_json::json!({"not": "a list"}))
            .unwrap();
        let error = glossary_of(&store).unwrap_err();
        assert_eq!(error.code, ErrorCode::Corrupt);
        assert!(error.detail.contains("glossary"));
        drop(store);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
