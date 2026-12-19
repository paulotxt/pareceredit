//! Commands for the voice chain of one media file and for the treated voice
//! the preview plays beside the picture (docs/adr/0015-decisoes-da-sprint-5.md).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};

use ae_audio::chain::{AudioPreset, VoiceChain};
use ae_audio::preview::CURVE_STEP_MS;
use ae_audio::{
    cached_preview, prepare_voice, render_preview, ChainError, PrepareError, PrepareRequest,
    PreviewRequest, VoicePreview,
};
use ae_core::project::MediaAsset;
use ae_media::MediaError;
use ae_store::ProjectStore;
use ae_tasks::{Priority, ResourceClass, TaskError, TaskId, TaskSpec};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::captions::asset_of;
use crate::dto::{AppEvent, CommandError, ErrorCode, TaskKind};
use crate::paths::AppPaths;
use crate::state::AppState;
use crate::stream::{url_for, MediaRegistry};

impl From<ChainError> for CommandError {
    fn from(error: ChainError) -> Self {
        let detail = error.to_string();
        match error {
            ChainError::Store(error) => error.into(),
            ChainError::Params(_) => Self::new(ErrorCode::Corrupt, detail),
            ChainError::Denoise(_) | ChainError::Target(_) => {
                Self::new(ErrorCode::InvalidAudio, detail)
            }
        }
    }
}

impl From<ae_audio::ExternalError> for CommandError {
    fn from(error: ae_audio::ExternalError) -> Self {
        let detail = error.to_string();
        match error {
            ae_audio::ExternalError::Store(error) => error.into(),
            ae_audio::ExternalError::Params(_) => Self::new(ErrorCode::Corrupt, detail),
        }
    }
}

/// The voice chain as the interface shows and sends it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AudioChainView {
    /// `natural_voice`, `podcast`, `interview`, `corporate` or `cinematic`.
    pub preset: String,
    /// DeepFilterNet attenuation limit, in dB; zero turns it off.
    pub denoise_db: u8,
    /// Loudness target chosen by the user; absent for the preset's own.
    pub target_lufs: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct VoicePreviewView {
    /// The treated voice, on the source timeline.
    pub url: String,
    pub gain_db: f64,
    pub before_lufs: Option<f64>,
    pub after_lufs: Option<f64>,
    /// Momentary loudness every `step_ms` from the start of the source.
    pub before: Vec<f32>,
    pub after: Vec<f32>,
    pub step_ms: u32,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AudioView {
    pub asset_id: u32,
    /// False when the media has no sound to treat.
    pub has_audio: bool,
    pub chain: Option<AudioChainView>,
    /// The loudness target in effect, in LUFS, when the chain is on.
    pub target_lufs: Option<f64>,
    /// The treated voice of the chain in effect, once it has been rendered.
    pub preview: Option<VoicePreviewView>,
    /// The sound recorded apart that replaces the camera's, if any.
    pub external: Option<ExternalAudioView>,
}

/// A sound recorded apart, lined up with the video.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ExternalAudioView {
    pub path: String,
    /// Its time minus the video's for the same sound, in milliseconds.
    pub offset_ms: f64,
    /// How sure the line-up was: the correlation at the peak, 0 to 1.
    pub peak: f32,
    /// False when the file is no longer where it was lined up.
    pub present: bool,
}

pub(crate) fn chain_from(view: &AudioChainView) -> Result<VoiceChain, CommandError> {
    let preset = AudioPreset::parse(&view.preset)
        .ok_or_else(|| CommandError::new(ErrorCode::InvalidAudio, view.preset.clone()))?;
    Ok(VoiceChain {
        preset,
        denoise_db: view.denoise_db,
        target_lufs: view.target_lufs,
    })
}

pub(crate) fn chain_view(chain: &VoiceChain) -> AudioChainView {
    AudioChainView {
        preset: chain.preset.as_str().to_owned(),
        denoise_db: chain.denoise_db,
        target_lufs: chain.target_lufs,
    }
}

/// The sound the chain starts from: the camera's or, when the video has
/// one, the sound recorded apart, moved onto the video as the export does
/// (docs/adr/0022-decisoes-da-sprint-10.md, item 13).
struct VoiceInput {
    path: PathBuf,
    stream: u32,
    hash: String,
    offset: ae_core::time::Micros,
}

fn voice_input(store: &ProjectStore, asset: &MediaAsset) -> Result<VoiceInput, CommandError> {
    match ae_audio::external_of(store, asset)? {
        Some(sound) => {
            let hash = ae_store::fast_hash(&sound.path).map_err(|error| {
                CommandError::new(
                    ErrorCode::MissingFile,
                    format!("{}: {error}", sound.path.display()),
                )
            })?;
            Ok(VoiceInput {
                offset: sound.offset(),
                stream: sound.stream,
                path: sound.path,
                hash,
            })
        }
        None => Ok(VoiceInput {
            path: PathBuf::from(&asset.original_path),
            stream: asset.voice_track,
            hash: asset.fast_hash.clone(),
            offset: ae_core::time::Micros::ZERO,
        }),
    }
}

fn prepare_request<'a>(
    state: &'a AppState,
    asset: &MediaAsset,
    input: &'a VoiceInput,
    chain: &VoiceChain,
) -> PrepareRequest<'a> {
    PrepareRequest {
        ffmpeg: &state.tools.ffmpeg,
        input: &input.path,
        audio_stream: input.stream,
        fast_hash: &input.hash,
        cache_root: &state.paths.cache,
        denoise_db: chain.denoise_db,
        duration: asset.probe.duration,
        offset: input.offset,
    }
}

fn preview_view(app: &AppHandle, asset: &MediaAsset, preview: VoicePreview) -> VoicePreviewView {
    let id = format!("voice-{}-{}", asset.id.0, preview_id(&preview));
    app.state::<MediaRegistry>()
        .register(&id, preview.audio.clone());
    VoicePreviewView {
        url: url_for(&id),
        gain_db: preview.gain_db,
        before_lufs: preview.before_lufs,
        after_lufs: preview.after_lufs,
        before: preview.before,
        after: preview.after,
        step_ms: CURVE_STEP_MS,
    }
}

/// The cache file name: a new chain gives a new URL, so the player never
/// keeps the sound of the old one.
fn preview_id(preview: &VoicePreview) -> String {
    preview
        .audio
        .file_stem()
        .map(|stem| stem.to_string_lossy().chars().take(16).collect())
        .unwrap_or_default()
}

pub(crate) fn view(
    app: &AppHandle,
    paths: &AppPaths,
    store: &ProjectStore,
    asset: &MediaAsset,
) -> Result<AudioView, CommandError> {
    let chain = ae_audio::chain_of(store, asset)?;
    let state = app.state::<AppState>();
    // Without the file of the external sound there is no preview; the view
    // says the file is missing.
    let input = voice_input(store, asset).ok();
    let preview = chain
        .as_ref()
        .zip(input.as_ref())
        .and_then(|(chain, input)| {
            let prepared = prepare_request(&state, asset, input, chain).path();
            cached_preview(&paths.cache, &prepared, chain)
                .map(|preview| preview_view(app, asset, preview))
        });
    let external = ae_audio::external_of(store, asset)?.map(|sound| ExternalAudioView {
        present: sound.path.is_file(),
        path: sound.path.to_string_lossy().into_owned(),
        offset_ms: sound.offset_us as f64 / 1000.0,
        peak: sound.peak,
    });
    Ok(AudioView {
        asset_id: u32::try_from(asset.id.0).unwrap_or(u32::MAX),
        external,
        has_audio: !asset.probe.audio.is_empty(),
        target_lufs: chain.as_ref().map(VoiceChain::target_lufs),
        chain: chain.as_ref().map(chain_view),
        preview,
    })
}

async fn audio_edit(
    app: AppHandle,
    asset_id: u32,
    action: impl FnOnce(&mut ProjectStore, &MediaAsset) -> Result<(), CommandError> + Send + 'static,
) -> Result<AudioView, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let mut guard = state.project();
        let open = guard
            .as_mut()
            .ok_or_else(|| CommandError::new(ErrorCode::NoProject, "no project is open"))?;
        let asset = asset_of(&open.store, asset_id)?;
        action(&mut open.store, &asset)?;
        view(&app, &state.paths, &open.store, &asset)
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

/// The voice chain of one asset and its preview.
#[tauri::command]
pub async fn audio_view(app: AppHandle, asset_id: u32) -> Result<AudioView, CommandError> {
    audio_edit(app, asset_id, |_, _| Ok(())).await
}

/// Turns the voice chain on with `chain`, or changes it. One undoable step.
#[tauri::command]
pub async fn set_audio_chain(
    app: AppHandle,
    asset_id: u32,
    chain: AudioChainView,
) -> Result<AudioView, CommandError> {
    audio_edit(app, asset_id, move |store, asset| {
        if asset.probe.audio.is_empty() {
            return Err(CommandError::new(ErrorCode::NoAudio, asset_id.to_string()));
        }
        ae_audio::set_chain(store, asset, &chain_from(&chain)?)?;
        Ok(())
    })
    .await
}

/// Turns the voice chain off: the sound is exported as recorded.
#[tauri::command]
pub async fn disable_audio_chain(app: AppHandle, asset_id: u32) -> Result<AudioView, CommandError> {
    audio_edit(app, asset_id, |store, asset| {
        ae_audio::disable(store, asset)?;
        Ok(())
    })
    .await
}

/// Gives the camera's sound back: the sound recorded apart is no longer
/// used. One undoable step.
#[tauri::command]
pub async fn remove_external_audio(
    app: AppHandle,
    asset_id: u32,
) -> Result<AudioView, CommandError> {
    audio_edit(app, asset_id, |store, asset| {
        ae_audio::remove_external(store, asset)?;
        Ok(())
    })
    .await
}

/// The preview task running for each asset: a new chain cancels the render
/// of the old one, whose sound nobody will hear.
static PREVIEW_TASKS: LazyLock<Mutex<HashMap<u32, TaskId>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn task_error(error: PrepareError) -> TaskError {
    match error {
        PrepareError::Media(MediaError::Cancelled) => TaskError::Cancelled,
        error => TaskError::Failed(error.to_string()),
    }
}

/// Renders the treated voice of the chain in effect, unless it is in the
/// cache. Returns the task id, or nothing when there was nothing to do.
/// `AppEvent::AudioPreview` tells when it is ready.
#[tauri::command]
pub async fn render_voice_preview(
    app: AppHandle,
    asset_id: u32,
) -> Result<Option<u32>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let (asset, chain, input) = state.with_project(|open| {
            let asset = asset_of(&open.store, asset_id)?;
            let chain = ae_audio::chain_of(&open.store, &asset)?;
            let input = voice_input(&open.store, &asset)?;
            Ok((asset, chain, input))
        })?;
        let Some(chain) = chain else {
            return Ok(None);
        };
        if asset.probe.audio.is_empty() {
            return Err(CommandError::new(ErrorCode::NoAudio, asset_id.to_string()));
        }
        let prepared = prepare_request(&state, &asset, &input, &chain).path();
        if cached_preview(&state.paths.cache, &prepared, &chain).is_some() {
            return Ok(None);
        }
        let subject = Path::new(&asset.original_path)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let spec = TaskSpec {
            label: TaskKind::VoicePreview.label(&subject),
            priority: Priority::Preview,
            class: ResourceClass::CpuHeavy,
            user_initiated: true,
        };
        let task_app = app.clone();
        let mut tasks = PREVIEW_TASKS.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(previous) = tasks.remove(&asset_id) {
            state.tasks.cancel(previous);
        }
        let id = state.tasks.submit(spec, move |context| {
            let state = task_app.state::<AppState>();
            let cancel = context.cancel_token();
            // DeepFilterNet is most of the work, and its result is kept for
            // the export and for every other chain with the same reduction.
            context.progress(0.0, "denoise");
            let request = prepare_request(&state, &asset, &input, &chain);
            let prepared = prepare_voice(&request, cancel, |fraction| {
                context.progress(fraction * 0.7, "denoise");
            })
            .map_err(task_error)?;
            context.progress(0.7, "render");
            let preview = PreviewRequest {
                ffmpeg: &state.tools.ffmpeg,
                original: Path::new(&asset.original_path),
                audio_stream: asset.voice_track,
                prepared: &prepared,
                chain: &chain,
                cache_root: &state.paths.cache,
            };
            render_preview(&preview, cancel).map_err(task_error)?;
            state.sink.send(AppEvent::AudioPreview(asset_id));
            Ok(())
        });
        tasks.insert(asset_id, id);
        Ok(Some(u32::try_from(id.0).unwrap_or(u32::MAX)))
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chain_goes_both_ways() {
        let chain = VoiceChain {
            preset: AudioPreset::Interview,
            denoise_db: 12,
            target_lufs: Some(-14.0),
        };
        assert_eq!(chain_from(&chain_view(&chain)).ok(), Some(chain));
        let unknown = AudioChainView {
            preset: "loud".into(),
            denoise_db: 0,
            target_lufs: None,
        };
        assert!(matches!(
            chain_from(&unknown),
            Err(CommandError {
                code: ErrorCode::InvalidAudio,
                ..
            })
        ));
    }
}
