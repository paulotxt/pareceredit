//! Commands for the sound effects of one media file: the library, the
//! imported sounds, the suggestions and each effect
//! (docs/adr/0017-decisoes-da-sprint-7.md).

use std::collections::HashMap;
use std::path::Path;

use ae_analysis::{load_scenes, load_voice_activity, VadParams};
use ae_core::analysis::AnalysisKind;
use ae_core::ops::{Anchor, OpId, OpState};
use ae_core::project::MediaAsset;
use ae_core::time::Micros;
use ae_effects::project::{self as effects, EffectsError, EmphasisLevel, Place, SfxParams};
use ae_effects::suggest::{suggest_effects as run_engine, BlockEntry, Context, Mode};
use ae_effects::{
    ensure_builtin, import_sound, imported, Catalog, CatalogError, Category, ImportError,
    Intensity, LibraryError, Sound,
};
use ae_store::ProjectStore;
use ae_subtitles::template::Effect;
use ae_tasks::CancelToken;
use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::captions::asset_of;
use crate::dto::{CommandError, ErrorCode};
use crate::paths::AppPaths;
use crate::settings;
use crate::state::AppState;
use crate::stream::{url_for, MediaRegistry};

impl From<EffectsError> for CommandError {
    fn from(error: EffectsError) -> Self {
        let detail = error.to_string();
        match error {
            EffectsError::Store(error) => error.into(),
            EffectsError::NotAnEffect | EffectsError::UnknownWord | EffectsError::OutsideMedia => {
                Self::new(ErrorCode::Conflict, detail)
            }
            EffectsError::Corrupt(_) => Self::new(ErrorCode::Corrupt, detail),
        }
    }
}

impl From<LibraryError> for CommandError {
    fn from(error: LibraryError) -> Self {
        let detail = error.to_string();
        match error {
            LibraryError::Io(_) => Self::new(ErrorCode::Io, detail),
            LibraryError::Unnormalisable(_) => Self::new(ErrorCode::Internal, detail),
        }
    }
}

impl From<ImportError> for CommandError {
    fn from(error: ImportError) -> Self {
        let detail = error.to_string();
        match error {
            ImportError::Io(_) => Self::new(ErrorCode::Io, detail),
            // The chosen file cannot be read as sound.
            ImportError::Media(_) => Self::new(ErrorCode::InvalidSound, detail),
            ImportError::Index(_) => Self::new(ErrorCode::Corrupt, detail),
            ImportError::NoLicense
            | ImportError::NoSound
            | ImportError::Silent
            | ImportError::TooLong
            | ImportError::Unnormalisable => Self::new(ErrorCode::InvalidSound, detail),
        }
    }
}

impl From<CatalogError> for CommandError {
    fn from(error: CatalogError) -> Self {
        match error {
            CatalogError::Library(error) => error.into(),
            CatalogError::Import(error) => error.into(),
        }
    }
}

/// Every sound an effect may name: the built-in library (written on first
/// use, about a second and a half) and the imported sounds.
pub(crate) fn catalog(paths: &AppPaths) -> Result<Catalog, CommandError> {
    Ok(Catalog::load(
        &paths.effects_library(),
        &paths.imported_effects(),
    )?)
}

/// One sound of the library, built-in or imported.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SoundView {
    /// `whoosh-2`, or `user-<hash>` for an imported one.
    pub id: String,
    /// The user's name for an imported sound; empty for a built-in one (the
    /// interface names it from its category and variant).
    pub name: String,
    /// `whoosh`, `impact`, `pop`, `click`, `glitch`, `riser`, `bass_hit`,
    /// `transition`, `cinematic` or `ambient`.
    pub category: String,
    pub duration_ms: u32,
    /// Where the player reads it.
    pub url: String,
    pub imported: bool,
    /// What the user declared on import.
    pub license: Option<String>,
}

/// One effect of the edit, where it plays in the output.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EffectView {
    /// The operation.
    pub id: u32,
    /// `accepted` or `suggested`.
    pub state: String,
    /// Placed by the user (or changed by the user: no longer replaced).
    pub manual: bool,
    pub sound: String,
    /// Output time where it starts.
    pub start_ms: u32,
    /// The same moment in the source: where the timeline and the player
    /// show it.
    pub source_ms: u32,
    pub length_ms: u32,
    /// Part of the sound skipped at its start.
    pub trim_start_ms: u32,
    /// How far it was moved from its anchor, in output time: the timeline
    /// moves an effect by changing it.
    pub offset_ms: i32,
    pub volume_db: f32,
    pub enabled: bool,
    /// The sound is not in the library.
    pub missing: bool,
    /// What suggested it: `scene`, `block` or `word`; absent for an effect
    /// placed by hand.
    pub cause: Option<String>,
    /// The word it is anchored on, if any.
    pub word_id: Option<u32>,
    /// Where the player reads its sound; absent when it is missing.
    pub url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MarkView {
    pub word_id: u32,
    /// `highlight` or `impact`.
    pub level: String,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EffectsView {
    pub asset_id: u32,
    pub revision: u32,
    pub effects: Vec<EffectView>,
    pub marks: Vec<MarkView>,
    /// The last mode and intensity used: `automatic`, `suggestions` or
    /// `manual`; `low`, `medium` or `high`.
    pub mode: String,
    pub intensity: String,
}

fn ms(us: i64) -> u32 {
    u32::try_from(us.max(0) / 1000).unwrap_or(u32::MAX)
}

fn small(id: i64) -> u32 {
    u32::try_from(id).unwrap_or(u32::MAX)
}

pub(crate) fn sound_url(app: &AppHandle, id: &str, path: &Path) -> String {
    let key = format!("sfx-{id}");
    app.state::<MediaRegistry>()
        .register(&key, path.to_path_buf());
    url_for(&key)
}

fn invalid(what: &str) -> CommandError {
    CommandError::new(ErrorCode::InvalidSound, what.to_owned())
}

fn parse_mode(text: &str) -> Result<Mode, CommandError> {
    serde_json::from_value(serde_json::Value::String(text.to_owned()))
        .map_err(|_| CommandError::new(ErrorCode::InvalidSettings, format!("mode {text}")))
}

fn parse_intensity(text: &str) -> Result<Intensity, CommandError> {
    serde_json::from_value(serde_json::Value::String(text.to_owned()))
        .map_err(|_| CommandError::new(ErrorCode::InvalidSettings, format!("intensity {text}")))
}

fn name_of<T: Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(text)) => text,
        _ => String::new(),
    }
}

fn settings_file(paths: &AppPaths) -> std::path::PathBuf {
    paths.config.join("settings.json")
}

/// The mode and intensity the user last ran the engine with. A value that
/// cannot be read falls back to the default, and the log says so: it is a
/// preference shown in the panel, which the next run writes again.
fn chosen(paths: &AppPaths) -> (Mode, Intensity) {
    let current = settings::load(&settings_file(paths));
    chosen_from(
        current.effects_mode.as_deref(),
        current.effects_intensity.as_deref(),
    )
}

fn chosen_from(mode: Option<&str>, intensity: Option<&str>) -> (Mode, Intensity) {
    let mode = match mode.map(parse_mode) {
        None => Mode::default(),
        Some(Ok(mode)) => mode,
        Some(Err(_)) => {
            tracing::warn!(
                value = mode,
                "unknown effects mode in the settings; the default is used"
            );
            Mode::default()
        }
    };
    let intensity = match intensity.map(parse_intensity) {
        None => Intensity::Medium,
        Some(Ok(intensity)) => intensity,
        Some(Err(_)) => {
            tracing::warn!(
                value = intensity,
                "unknown effects intensity in the settings; the default is used"
            );
            Intensity::Medium
        }
    };
    (mode, intensity)
}

/// What caused an effect (`scene`, `block`, `word`), from the trigger the
/// engine stored, `None` for one placed by hand; and its offset from its
/// anchor in milliseconds. Parameters that cannot be read are an error,
/// never a missing cause.
fn cause_of(
    operation: Option<&ae_core::ops::Operation>,
) -> Result<(Option<String>, i32), CommandError> {
    let Some(operation) = operation else {
        return Ok((None, 0));
    };
    let params =
        serde_json::from_value::<SfxParams>(operation.params.clone()).map_err(|error| {
            CommandError::new(
                ErrorCode::Corrupt,
                format!("effect {}: {error}", operation.id.0),
            )
        })?;
    let offset = i32::try_from(params.offset_us / 1000).unwrap_or(0);
    Ok((
        params
            .trigger
            .as_deref()
            .and_then(|key| key.split(':').next())
            .map(str::to_owned),
        offset,
    ))
}

fn view(
    app: &AppHandle,
    store: &ProjectStore,
    asset: &MediaAsset,
    sounds: &Catalog,
) -> Result<EffectsView, CommandError> {
    let state = app.state::<AppState>();
    let words = store.words(asset.id)?;
    let operations = store.operations(Some(asset.id))?;
    let map = ae_cuts::accepted_cuts(&operations, asset.probe.duration);
    let projected = effects::project(
        &words,
        &operations,
        asset.probe.duration,
        &sounds.durations(),
    )?;
    let by_id: HashMap<OpId, &ae_core::ops::Operation> = operations
        .iter()
        .map(|operation| (operation.id, operation))
        .collect();
    let list = projected
        .into_iter()
        .map(|effect| {
            let operation = by_id.get(&effect.op).copied();
            let (cause, offset_ms) = cause_of(operation)?;
            let word_id = operation.and_then(|operation| match operation.anchor {
                Anchor::Word { word_id, .. } => Some(small(word_id)),
                _ => None,
            });
            let url = sounds
                .get(&effect.sound)
                .map(|entry| sound_url(app, &effect.sound, &entry.path));
            Ok(EffectView {
                id: small(effect.op.0),
                state: name_of(&effect.state),
                manual: effect.manual || operation.is_some_and(|operation| operation.pinned),
                sound: effect.sound,
                start_ms: ms(effect.start_us),
                source_ms: ms(map
                    .to_source(Micros(effect.start_us))
                    .map_or(effect.start_us, |source| source.0)),
                length_ms: ms(effect.length_us),
                trim_start_ms: ms(effect.trim_start_us),
                offset_ms,
                volume_db: effect.volume_db,
                enabled: effect.enabled,
                missing: effect.missing,
                cause,
                word_id,
                url,
            })
        })
        .collect::<Result<Vec<_>, CommandError>>()?;
    let marks = effects::marks(&operations)?
        .into_iter()
        .map(|(word_id, level)| MarkView {
            word_id: small(word_id),
            level: name_of(&level),
        })
        .collect();
    let (mode, intensity) = chosen(&state.paths);
    Ok(EffectsView {
        asset_id: small(asset.id.0),
        revision: u32::try_from(store.revision()?).unwrap_or(u32::MAX),
        effects: list,
        marks,
        mode: name_of(&mode),
        intensity: name_of(&intensity),
    })
}

/// Runs `action` on the open project, on the blocking pool, and returns the
/// effects of `asset_id` as they are afterwards.
async fn effects_edit(
    app: AppHandle,
    asset_id: u32,
    action: impl FnOnce(&AppHandle, &mut ProjectStore, &MediaAsset, &Catalog) -> Result<(), CommandError>
        + Send
        + 'static,
) -> Result<EffectsView, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let sounds = catalog(&state.paths)?;
        let mut guard = state.project();
        let open = guard
            .as_mut()
            .ok_or_else(|| CommandError::new(ErrorCode::NoProject, "no project is open"))?;
        let asset = asset_of(&open.store, asset_id)?;
        action(&app, &mut open.store, &asset, &sounds)?;
        view(&app, &open.store, &asset, &sounds)
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

/// Every sound of the library: the built-in ones, written on first use,
/// then the imported ones.
#[tauri::command]
pub async fn effects_library(app: AppHandle) -> Result<Vec<SoundView>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let builtin = ensure_builtin(&state.paths.effects_library())?;
        let user = imported(&state.paths.imported_effects())?;
        let mut sounds: Vec<SoundView> = builtin
            .iter()
            .map(|sound| SoundView {
                url: sound_url(&app, &sound.id, &sound.path),
                id: sound.id.clone(),
                name: String::new(),
                category: sound.category.as_str().to_owned(),
                duration_ms: ms(sound.duration_us),
                imported: false,
                license: None,
            })
            .collect();
        sounds.extend(user.iter().map(|sound| SoundView {
            url: sound_url(&app, &sound.id, &sound.path),
            id: sound.id.clone(),
            name: sound.name.clone(),
            category: sound.category.as_str().to_owned(),
            duration_ms: ms(sound.duration_us),
            imported: true,
            license: Some(sound.license.clone()),
        }));
        Ok(sounds)
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

/// Imports the sound at `path` as an effect of `category`, with the license
/// the user declared. The file is only read: a normalised copy is kept.
#[tauri::command]
pub async fn import_effect(
    app: AppHandle,
    path: String,
    name: String,
    category: String,
    license: String,
) -> Result<SoundView, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let category = Category::parse(&category).ok_or_else(|| invalid(&category))?;
        // At most 30 s of sound: decoding it takes about a second.
        let sound = import_sound(
            &state.tools.ffmpeg,
            Path::new(&path),
            &state.paths.imported_effects(),
            &name,
            category,
            &license,
            &CancelToken::new(),
        )?;
        Ok(SoundView {
            url: sound_url(&app, &sound.id, &sound.path),
            id: sound.id,
            name: sound.name,
            category: sound.category.as_str().to_owned(),
            duration_ms: ms(sound.duration_us),
            imported: true,
            license: Some(sound.license),
        })
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

/// The effects and marked words of one asset.
#[tauri::command]
pub async fn effects_view(app: AppHandle, asset_id: u32) -> Result<EffectsView, CommandError> {
    effects_edit(app, asset_id, |_, _, _, _| Ok(())).await
}

/// Whether the template of the subtitles animates the entry of a block.
fn animated(enter: Effect) -> bool {
    match enter {
        Effect::None | Effect::Fade | Effect::Slide => false,
        Effect::Pop | Effect::Typewriter | Effect::WordByWord | Effect::WordPop => true,
    }
}

/// Runs the engine over `asset` with what the analyses found.
fn run_suggestions(
    app: &AppHandle,
    store: &mut ProjectStore,
    asset: &MediaAsset,
    sounds: &Catalog,
    mode: Mode,
    intensity: Intensity,
) -> Result<(), CommandError> {
    let state = app.state::<AppState>();
    let jobs = crate::state::analysis_jobs(&state.paths, asset);
    let cached = |kind: AnalysisKind| -> Result<Option<std::path::PathBuf>, CommandError> {
        match jobs.iter().find(|job| job.kind == kind) {
            // The media has nothing of this kind (no picture, no sound).
            None => Ok(None),
            Some(job) if job.is_cached() => Ok(Some(job.path.clone())),
            Some(_) => Err(CommandError::new(ErrorCode::NotAnalysed, kind.as_str())),
        }
    };
    let analysis = |error: ae_analysis::AnalysisError| {
        CommandError::new(ErrorCode::Corrupt, error.to_string())
    };
    let scenes: Vec<Micros> = match cached(AnalysisKind::Scenes)? {
        Some(path) => load_scenes(&path).map_err(analysis)?,
        None => Vec::new(),
    };
    let speech = match cached(AnalysisKind::Vad)? {
        Some(path) => load_voice_activity(&path)
            .map_err(analysis)?
            .speech_ranges(&VadParams::default()),
        None => Vec::new(),
    };
    let captions = ae_captions::captions(store, asset)?;
    let blocks: Vec<BlockEntry> = captions
        .as_ref()
        .map(|captions| {
            captions
                .blocks
                .iter()
                .map(|block| BlockEntry {
                    first_word: block.key,
                    start_us: block.caption.start_us,
                })
                .collect()
        })
        .unwrap_or_default();
    let animated_entry = captions
        .as_ref()
        .is_some_and(|captions| animated(captions.template.animation.enter));
    let library: Vec<Sound> = ensure_builtin(&state.paths.effects_library())?
        .into_iter()
        .map(|sound| Sound {
            id: sound.id,
            category: sound.category,
            duration_us: sound.duration_us,
        })
        .collect();
    let context = Context {
        scenes: &scenes,
        speech: &speech,
        blocks: &blocks,
        animated_entry,
        library: &library,
        durations: &sounds.durations(),
        intensity,
        mode,
    };
    run_engine(store, asset, &context)?;
    Ok(())
}

/// Runs the engine with `mode` and `intensity` (kept as the user's choice)
/// over one asset: one undoable step.
#[tauri::command]
pub async fn suggest_effects(
    app: AppHandle,
    asset_id: u32,
    mode: String,
    intensity: String,
) -> Result<EffectsView, CommandError> {
    let mode_value = parse_mode(&mode)?;
    let intensity_value = parse_intensity(&intensity)?;
    effects_edit(app, asset_id, move |app, store, asset, sounds| {
        let state = app.state::<AppState>();
        let file = settings_file(&state.paths);
        let mut current = settings::load(&file);
        current.effects_mode = Some(mode);
        current.effects_intensity = Some(intensity);
        settings::save(&file, &current)?;
        run_suggestions(app, store, asset, sounds, mode_value, intensity_value)
    })
    .await
}

/// Places `sound` by hand on a word, or at a moment of the source.
#[tauri::command]
pub async fn add_effect(
    app: AppHandle,
    asset_id: u32,
    word_id: Option<u32>,
    at_ms: Option<u32>,
    sound: String,
) -> Result<EffectsView, CommandError> {
    effects_edit(app, asset_id, move |_, store, asset, sounds| {
        if sounds.get(&sound).is_none() {
            return Err(CommandError::new(ErrorCode::MissingSound, sound));
        }
        let place = match (word_id, at_ms) {
            (Some(word), _) => Place::Word(i64::from(word)),
            (None, Some(at)) => Place::Source(Micros::from_millis(i64::from(at))),
            (None, None) => {
                return Err(CommandError::new(
                    ErrorCode::Conflict,
                    "no place for the effect",
                ))
            }
        };
        effects::add_effect(
            store,
            asset,
            place,
            &sound,
            ae_effects::place::DEFAULT_VOLUME_DB,
        )?;
        Ok(())
    })
    .await
}

/// Accepts a suggested effect, refuses it or puts it back to undecided:
/// `accepted`, `rejected` or `suggested`.
#[tauri::command]
pub async fn set_effect_state(
    app: AppHandle,
    asset_id: u32,
    effect_id: u32,
    state: String,
) -> Result<EffectsView, CommandError> {
    let state = match state.as_str() {
        "accepted" => OpState::Accepted,
        "rejected" => OpState::Rejected,
        "suggested" => OpState::Suggested,
        other => {
            return Err(CommandError::new(
                ErrorCode::Conflict,
                format!("state {other}"),
            ))
        }
    };
    effects_edit(app, asset_id, move |_, store, asset, _| {
        let id = OpId(i64::from(effect_id));
        if state == OpState::Rejected {
            effects::delete_effect(store, asset, id)?;
        } else {
            effects::set_state(store, asset, id, state)?;
        }
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn set_effect_enabled(
    app: AppHandle,
    asset_id: u32,
    effect_id: u32,
    enabled: bool,
) -> Result<EffectsView, CommandError> {
    effects_edit(app, asset_id, move |_, store, asset, _| {
        effects::set_enabled(store, asset, OpId(i64::from(effect_id)), enabled)?;
        Ok(())
    })
    .await
}

/// Plays another sound of the library in the same place.
#[tauri::command]
pub async fn replace_effect_sound(
    app: AppHandle,
    asset_id: u32,
    effect_id: u32,
    sound: String,
) -> Result<EffectsView, CommandError> {
    effects_edit(app, asset_id, move |_, store, asset, sounds| {
        if sounds.get(&sound).is_none() {
            return Err(CommandError::new(ErrorCode::MissingSound, sound));
        }
        effects::replace_sound(store, asset, OpId(i64::from(effect_id)), &sound)?;
        Ok(())
    })
    .await
}

/// Volume in dB relative to the library, from −40 to +6.
#[tauri::command]
pub async fn set_effect_volume(
    app: AppHandle,
    asset_id: u32,
    effect_id: u32,
    volume_db: f32,
) -> Result<EffectsView, CommandError> {
    effects_edit(app, asset_id, move |_, store, asset, _| {
        effects::set_volume(store, asset, OpId(i64::from(effect_id)), volume_db)?;
        Ok(())
    })
    .await
}

/// Moves an effect by `offset_ms` from its anchor and trims the sound it
/// plays: from `trim_start_ms`, for `length_ms` (the rest when absent).
#[tauri::command]
pub async fn set_effect_timing(
    app: AppHandle,
    asset_id: u32,
    effect_id: u32,
    offset_ms: i32,
    trim_start_ms: u32,
    length_ms: Option<u32>,
) -> Result<EffectsView, CommandError> {
    effects_edit(app, asset_id, move |_, store, asset, _| {
        effects::set_timing(
            store,
            asset,
            OpId(i64::from(effect_id)),
            i64::from(offset_ms) * 1000,
            i64::from(trim_start_ms) * 1000,
            length_ms.map(|length| i64::from(length) * 1000),
        )?;
        Ok(())
    })
    .await
}

/// Deletes an effect placed by hand; a suggestion is refused instead, so
/// the engine does not suggest it again.
#[tauri::command]
pub async fn delete_effect(
    app: AppHandle,
    asset_id: u32,
    effect_id: u32,
) -> Result<EffectsView, CommandError> {
    effects_edit(app, asset_id, move |_, store, asset, _| {
        effects::delete_effect(store, asset, OpId(i64::from(effect_id)))?;
        Ok(())
    })
    .await
}

/// Marks a word as a highlight (`highlight`) or an impact (`impact`), or
/// clears its mark (absent).
#[tauri::command]
pub async fn mark_word(
    app: AppHandle,
    asset_id: u32,
    word_id: u32,
    level: Option<String>,
) -> Result<EffectsView, CommandError> {
    let level = match level.as_deref() {
        None => None,
        Some("highlight") => Some(EmphasisLevel::Highlight),
        Some("impact") => Some(EmphasisLevel::Impact),
        Some(other) => {
            return Err(CommandError::new(
                ErrorCode::Conflict,
                format!("mark {other}"),
            ))
        }
    };
    effects_edit(app, asset_id, move |_, store, asset, _| {
        effects::mark_word(store, asset, i64::from(word_id), level)?;
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn effect_with(params: serde_json::Value) -> ae_core::ops::Operation {
        ae_core::ops::Operation {
            id: OpId(9),
            kind: ae_core::ops::OpKind::Sfx,
            anchor: Anchor::Source {
                asset_id: ae_core::project::AssetId(1),
                at: Micros(1_000_000),
            },
            range: ae_core::ops::SourceRange::new(Micros(1_000_000), Micros(1_000_001)),
            params,
            origin: ae_core::ops::Origin::Auto {
                run_id: 1,
                module: "effects".to_owned(),
            },
            state: OpState::Suggested,
            pinned: false,
            confidence: None,
            revision: 0,
        }
    }

    #[test]
    fn the_cause_comes_from_the_trigger_and_unreadable_parameters_are_an_error() {
        let scene = effect_with(serde_json::json!({
            "sound": "transition-1", "volume_db": 0.0, "offset_us": -250000,
            "trim_start_us": 0, "length_us": null, "enabled": true,
            "trigger": "scene:1000000"
        }));
        let (cause, offset) = cause_of(Some(&scene)).unwrap();
        assert_eq!((cause.as_deref(), offset), (Some("scene"), -250));
        assert_eq!(cause_of(None).unwrap(), (None, 0));
        let broken = effect_with(serde_json::json!({ "sound": 7 }));
        let error = cause_of(Some(&broken)).unwrap_err();
        assert!(matches!(error.code, ErrorCode::Corrupt));
        assert!(error.detail.contains("effect 9"), "{}", error.detail);
    }

    #[test]
    fn unreadable_preferences_fall_back_to_the_defaults() {
        assert!(matches!(
            chosen_from(None, None),
            (Mode::Suggestions, Intensity::Medium)
        ));
        assert!(matches!(
            chosen_from(Some("automatic"), Some("high")),
            (Mode::Automatic, Intensity::High)
        ));
        assert!(matches!(
            chosen_from(Some("loud"), Some("max")),
            (Mode::Suggestions, Intensity::Medium)
        ));
    }

    #[test]
    fn a_whoosh_goes_with_a_plain_entry_and_a_click_with_an_animation() {
        assert!(!animated(Effect::None));
        assert!(!animated(Effect::Fade));
        assert!(!animated(Effect::Slide));
        assert!(animated(Effect::Pop));
        assert!(animated(Effect::Typewriter));
        assert!(animated(Effect::WordByWord));
    }

    #[test]
    fn modes_and_intensities_read_as_the_interface_writes_them() {
        assert_eq!(parse_mode("automatic").unwrap(), Mode::Automatic);
        assert_eq!(parse_mode("suggestions").unwrap(), Mode::Suggestions);
        assert_eq!(parse_mode("manual").unwrap(), Mode::Manual);
        assert!(parse_mode("Automatic").is_err());
        assert_eq!(parse_intensity("high").unwrap(), Intensity::High);
        assert!(parse_intensity("max").is_err());
        assert_eq!(name_of(&Mode::Suggestions), "suggestions");
        assert_eq!(name_of(&EmphasisLevel::Impact), "impact");
        assert_eq!(name_of(&OpState::Accepted), "accepted");
    }
}
