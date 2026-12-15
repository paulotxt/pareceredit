//! Export settings, recipes and the unattended batch
//! (docs/adr/0015-decisoes-da-sprint-5.md).

use std::path::{Path, PathBuf};

use ae_batch::{
    describe, run_batch as run_recipe, Environment, Failure, FileStatus, Recipe, RecipeError,
    RecipeStore, Steps,
};
use ae_core::time::Rational;
use ae_cuts::Intensity;
use ae_export::{ExportPreset, ExportSettings, Quality};
use ae_subtitles::Template;
use ae_tasks::{Priority, ResourceClass, TaskError, TaskSpec};
use ae_transcribe::ModelStore;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::audio::AudioChainView;
use crate::dto::{AppEvent, CommandError, ErrorCode, TaskKind};
use crate::paths::AppPaths;
use crate::state::AppState;

impl From<RecipeError> for CommandError {
    fn from(error: RecipeError) -> Self {
        let detail = error.to_string();
        match error {
            RecipeError::InvalidName | RecipeError::Empty => {
                Self::new(ErrorCode::InvalidRecipe, detail)
            }
            RecipeError::NotFound(_) => Self::new(ErrorCode::UnknownRecipe, detail),
            RecipeError::Exists(_) => Self::new(ErrorCode::AlreadyExists, detail),
            RecipeError::Invalid { .. } => Self::new(ErrorCode::Corrupt, detail),
            RecipeError::TooNew { .. } => Self::new(ErrorCode::NewerVersion, detail),
            RecipeError::Io(_) => Self::new(ErrorCode::Io, detail),
        }
    }
}

/// How to export, as the interface sends it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ExportOptionsView {
    /// `original`, `1080p`, `4k`, `vertical` or `quick_test`.
    pub preset: String,
    /// Frames per second as numerator and denominator; absent keeps the
    /// rate of the source.
    pub frame_rate: Option<(u32, u32)>,
    /// Constant quality, 0 (best) to 51; absent uses the preset's.
    pub quality: Option<u8>,
    /// Average bitrate in kbit/s, instead of a constant quality.
    pub bitrate_kbps: Option<u32>,
}

impl Default for ExportOptionsView {
    fn default() -> Self {
        settings_view(&ExportSettings::default())
    }
}

pub(crate) fn settings_from(view: &ExportOptionsView) -> Result<ExportSettings, CommandError> {
    let invalid = |detail: String| CommandError::new(ErrorCode::InvalidExportSettings, detail);
    let preset = ExportPreset::parse(&view.preset).ok_or_else(|| invalid(view.preset.clone()))?;
    let frame_rate = view
        .frame_rate
        .map(|(num, den)| {
            Rational::new(i64::from(num), i64::from(den))
                .map_err(|error| invalid(error.to_string()))
        })
        .transpose()?;
    let quality = match (view.quality, view.bitrate_kbps) {
        (Some(_), Some(_)) => {
            return Err(invalid(
                "choose a constant quality or a bitrate, not both".into(),
            ))
        }
        (Some(quality), None) => Some(Quality::Constant(quality)),
        (None, Some(kbps)) => Some(Quality::Bitrate(kbps)),
        (None, None) => None,
    };
    Ok(ExportSettings {
        preset,
        frame_rate,
        quality,
    })
}

fn settings_view(settings: &ExportSettings) -> ExportOptionsView {
    let (quality, bitrate_kbps) = match settings.quality {
        Some(Quality::Constant(quality)) => (Some(quality), None),
        Some(Quality::Bitrate(kbps)) => (None, Some(kbps)),
        None => (None, None),
    };
    ExportOptionsView {
        preset: settings.preset.as_str().to_owned(),
        frame_rate: settings.frame_rate.map(|rate| {
            (
                u32::try_from(rate.num()).unwrap_or(0),
                u32::try_from(rate.den()).unwrap_or(1),
            )
        }),
        quality,
        bitrate_kbps,
    }
}

/// A recipe as the interface shows and sends it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RecipeView {
    pub name: String,
    /// `soft`, `balanced` or `dynamic`; absent leaves the cuts out.
    pub cuts: Option<String>,
    pub transcribe: bool,
    /// The subtitle template, as JSON; absent leaves the subtitles out.
    pub captions: Option<String>,
    pub audio: Option<AudioChainView>,
    pub export: ExportOptionsView,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RecipesView {
    pub recipes: Vec<RecipeView>,
    /// Recipe files that cannot be read, with the reason.
    pub broken: Vec<String>,
}

fn intensity(text: &str) -> Option<Intensity> {
    serde_json::from_value(serde_json::Value::String(text.to_owned())).ok()
}

fn intensity_name(intensity: Intensity) -> String {
    serde_json::to_value(intensity)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

fn recipe_from(view: &RecipeView) -> Result<Recipe, CommandError> {
    let invalid = |detail: String| CommandError::new(ErrorCode::InvalidRecipe, detail);
    let cuts = view
        .cuts
        .as_deref()
        .map(|text| intensity(text).ok_or_else(|| invalid(text.to_owned())))
        .transpose()?;
    let captions = view
        .captions
        .as_deref()
        .map(|json| {
            Template::from_json(json)
                .map_err(|error| CommandError::new(ErrorCode::InvalidTemplate, error.to_string()))
        })
        .transpose()?;
    let audio = view
        .audio
        .as_ref()
        .map(crate::audio::chain_from)
        .transpose()?;
    let steps = Steps {
        cuts,
        // Subtitles need the words.
        transcribe: view.transcribe || captions.is_some(),
        model: None,
        captions,
        audio,
    };
    Ok(Recipe::new(
        &view.name,
        steps,
        settings_from(&view.export)?,
    )?)
}

fn recipe_view(recipe: &Recipe) -> RecipeView {
    RecipeView {
        name: recipe.name.clone(),
        cuts: recipe.steps.cuts.map(intensity_name),
        transcribe: recipe.steps.transcribe,
        captions: recipe.steps.captions.as_ref().map(Template::to_json),
        audio: recipe.steps.audio.as_ref().map(crate::audio::chain_view),
        export: settings_view(&recipe.export),
    }
}

/// Where the recipes are kept: beside the imported fonts, in the user's
/// settings, shared with `ae recipes`.
fn recipe_store(paths: &AppPaths) -> RecipeStore {
    RecipeStore::new(paths.config.join("recipes"))
}

fn listed(store: &RecipeStore) -> Result<RecipesView, CommandError> {
    let listed = store.list()?;
    Ok(RecipesView {
        recipes: listed.recipes.iter().map(recipe_view).collect(),
        broken: listed.broken.iter().map(ToString::to_string).collect(),
    })
}

async fn blocking<T: Send + 'static>(
    action: impl FnOnce() -> Result<T, CommandError> + Send + 'static,
) -> Result<T, CommandError> {
    tauri::async_runtime::spawn_blocking(action)
        .await
        .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

/// The saved recipes.
#[tauri::command]
pub async fn recipes(app: AppHandle) -> Result<RecipesView, CommandError> {
    blocking(move || listed(&recipe_store(&app.state::<AppState>().paths))).await
}

/// Saves `recipe`; `replace` allows writing over one with the same name.
#[tauri::command]
pub async fn save_recipe(
    app: AppHandle,
    recipe: RecipeView,
    replace: bool,
) -> Result<RecipesView, CommandError> {
    blocking(move || {
        let store = recipe_store(&app.state::<AppState>().paths);
        store.save(&recipe_from(&recipe)?, replace)?;
        listed(&store)
    })
    .await
}

#[tauri::command]
pub async fn delete_recipe(app: AppHandle, name: String) -> Result<RecipesView, CommandError> {
    blocking(move || {
        let store = recipe_store(&app.state::<AppState>().paths);
        store.delete(&name)?;
        listed(&store)
    })
    .await
}

/// How one file of a batch ended.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BatchFileView {
    /// The batch task.
    pub task: u32,
    /// Position of the file, from 1, and how many there are.
    pub index: u32,
    pub total: u32,
    pub input: String,
    /// `done`, `failed` or `cancelled`.
    pub status: String,
    pub output: Option<String>,
    /// The kind of failure (`truncated`, `unreadable`, `model`, `glossary`,
    /// `export`, `disk`, `folder` or `other`), for the user's message.
    pub failure: Option<String>,
    pub error: Option<String>,
}

/// Applies the recipe called `recipe` to `inputs` (files or folders) and
/// exports every file to `output_folder`. Returns the task id; each file
/// that ends is told by `AppEvent::BatchFile`.
#[tauri::command]
pub async fn start_batch(
    app: AppHandle,
    inputs: Vec<String>,
    recipe: String,
    output_folder: String,
) -> Result<u32, CommandError> {
    blocking(move || {
        let state = app.state::<AppState>();
        let mut recipe = recipe_store(&state.paths).load(&recipe)?;
        if inputs.is_empty() {
            return Err(CommandError::new(
                ErrorCode::InvalidRecipe,
                "no file to process",
            ));
        }
        let inputs: Vec<PathBuf> = inputs.into_iter().map(PathBuf::from).collect();
        let folder = PathBuf::from(output_folder);
        // A missing font is told now, not as a failed batch later.
        let sounds = crate::effects::catalog(&state.paths)?;
        let fonts = match &recipe.steps.captions {
            Some(_) => ae_captions::all_fonts(&state.paths.fonts())?,
            None => Vec::new(),
        };
        let (models_dir, model_id, use_gpu) = crate::transcription::model_choice(&state.paths)?;
        // The model chosen in the settings, as in the editor.
        if recipe.steps.model.is_none() {
            recipe.steps.model = Some(model_id);
        }
        let subject = recipe.name.clone();
        let spec = TaskSpec {
            label: TaskKind::Batch.label(&subject),
            priority: Priority::Render,
            class: ResourceClass::Encode,
            user_initiated: true,
        };
        let task_app = app.clone();
        let id = state.tasks.submit(spec, move |context| {
            let state = task_app.state::<AppState>();
            let task = u32::try_from(context.id().0).unwrap_or(u32::MAX);
            let models = ModelStore::new(models_dir);
            let luts = state.paths.luts();
            let env = Environment {
                ffmpeg: &state.tools.ffmpeg,
                ffprobe: &state.tools.ffprobe,
                cache: &state.paths.cache,
                models: &models,
                fonts: &fonts,
                encoders: &state.encoders(),
                use_gpu,
                sounds: &sounds,
                luts: &luts,
            };
            context.progress(0.0, "batch");
            let report = run_recipe(
                &inputs,
                &recipe,
                &folder,
                &env,
                context.cancel_token(),
                |index, total, file| {
                    context.progress(index as f32 / total.max(1) as f32, "batch");
                    state.sink.send(AppEvent::BatchFile(BatchFileView {
                        task,
                        index: u32::try_from(index).unwrap_or(u32::MAX),
                        total: u32::try_from(total).unwrap_or(u32::MAX),
                        input: file.input.display().to_string(),
                        status: match file.status {
                            FileStatus::Done => "done",
                            FileStatus::Failed => "failed",
                            FileStatus::Cancelled => "cancelled",
                        }
                        .to_owned(),
                        output: file.output.as_ref().map(|path| path.display().to_string()),
                        failure: file.failure.map(|failure| {
                            match failure {
                                Failure::Truncated => "truncated",
                                Failure::Unreadable => "unreadable",
                                Failure::Model => "model",
                                Failure::Glossary => "glossary",
                                Failure::Export => "export",
                                Failure::Disk => "disk",
                                Failure::Folder => "folder",
                                Failure::Other => "other",
                            }
                            .to_owned()
                        }),
                        error: file.error.clone(),
                    }));
                },
            )
            .map_err(|error| {
                if context.cancel_token().is_cancelled() {
                    TaskError::Cancelled
                } else {
                    TaskError::Failed(describe(&error))
                }
            })?;
            tracing::info!(report = %report.report.display(), done = report.done,
                failed = report.failed, "batch finished");
            if report.cancelled > 0 {
                return Err(TaskError::Cancelled);
            }
            if report.failed > 0 {
                return Err(TaskError::Failed(format!(
                    "{} of {} files failed; see {}",
                    report.failed,
                    report.files.len(),
                    report.report.display()
                )));
            }
            Ok(())
        });
        Ok(u32::try_from(id.0).unwrap_or(u32::MAX))
    })
    .await
}

/// The folder a batch writes to when the user picks none: `editados`
/// beside the first input.
#[tauri::command]
pub fn default_batch_folder(first_input: String) -> String {
    let input = Path::new(&first_input);
    let parent = if input.is_dir() {
        input
    } else {
        input.parent().unwrap_or(input)
    };
    parent.join("editados").display().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_options_go_both_ways() {
        let view = ExportOptionsView {
            preset: "vertical".into(),
            frame_rate: Some((30_000, 1_001)),
            quality: None,
            bitrate_kbps: Some(8_000),
        };
        assert_eq!(
            settings_view(&settings_from(&view).unwrap_or_default()),
            view
        );
        let both = ExportOptionsView {
            quality: Some(20),
            ..view
        };
        assert!(settings_from(&both).is_err());
    }

    #[test]
    fn a_recipe_goes_both_ways() {
        let view = RecipeView {
            name: "Reels".into(),
            cuts: Some("dynamic".into()),
            transcribe: true,
            captions: None,
            audio: Some(AudioChainView {
                preset: "podcast".into(),
                denoise_db: 20,
                target_lufs: Some(-14.0),
            }),
            export: ExportOptionsView::default(),
        };
        let recipe = recipe_from(&view).unwrap_or_else(|error| panic!("{error:?}"));
        assert_eq!(recipe_view(&recipe), view);
        let wrong = RecipeView {
            cuts: Some("wild".into()),
            ..view
        };
        assert!(recipe_from(&wrong).is_err());
    }
}
