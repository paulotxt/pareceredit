//! State shared by the commands: the open project, the task queue and the
//! channel to the webview.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use ae_analysis::{jobs, Job, Sources, Versions, Waveform};
use ae_core::analysis::AnalysisStatus;
use ae_core::project::{MediaAsset, ProxyRef};
use ae_media::{
    available_h264_encoders, generate_proxy, generate_sprite, plan_sprite, plan_transcode,
    H264Encoder, MediaError, ProxyRequest, SpriteLayout, TranscodePlan, PROXY_VERSION,
    THUMBNAILS_VERSION,
};
use ae_store::{cache_key, cache_path, ProjectStore};
use ae_tasks::{Limits, Priority, ResourceClass, TaskError, TaskManager, TaskSpec, TaskState};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager};

use crate::dto::{
    rate_pair, AppEvent, AssetView, CommandError, Derived, ErrorCode, SpriteView, TaskKind,
    TaskView,
};
use crate::paths::AppPaths;
use crate::stream::{self, MediaRegistry};

/// Height of the editing proxy.
const PROXY_HEIGHT: u32 = 720;

/// External programs. They come from PATH until the installer bundles them.
pub struct Tools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

/// The channel the webview opened with `subscribe`. Events sent before that
/// are dropped: the webview asks for the current state when it starts.
#[derive(Default)]
pub struct EventSink(Mutex<Option<Channel<AppEvent>>>);

impl EventSink {
    pub fn set(&self, channel: Channel<AppEvent>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(channel);
    }

    pub fn send(&self, event: AppEvent) {
        if let Some(channel) = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
        {
            // Fails only while the webview is closing.
            let _ = channel.send(event);
        }
    }
}

pub struct OpenProject {
    pub path: PathBuf,
    pub store: ProjectStore,
}

pub struct AppState {
    pub paths: AppPaths,
    pub tools: Tools,
    pub tasks: TaskManager,
    pub sink: Arc<EventSink>,
    project: Mutex<Option<OpenProject>>,
    encoders: OnceLock<Vec<H264Encoder>>,
    /// The waveform read last, by cache key: the timeline asks for stretches
    /// of the same one many times a second while it scrolls.
    waveform: Mutex<Option<(String, Arc<Waveform>)>>,
}

impl AppState {
    pub fn new(paths: AppPaths) -> Self {
        let sink = Arc::new(EventSink::default());
        let task_sink = Arc::clone(&sink);
        let tasks = TaskManager::new(Limits::default(), move |event| {
            match &event.state {
                TaskState::Failed(message) => {
                    tracing::error!(task = %event.label, %message, "task failed");
                }
                state if state.is_final() => {
                    tracing::info!(task = %event.label, ?state, elapsed_ms = event.elapsed_ms, "task finished");
                }
                _ => {}
            }
            if let Some(view) = TaskView::new(&event) {
                task_sink.send(AppEvent::Task(view));
            }
        });
        Self {
            paths,
            tools: Tools {
                ffmpeg: PathBuf::from("ffmpeg"),
                ffprobe: PathBuf::from("ffprobe"),
            },
            tasks,
            sink,
            project: Mutex::default(),
            encoders: OnceLock::new(),
            waveform: Mutex::default(),
        }
    }

    /// Encoders that work on this machine. The first call tests them, which
    /// takes a few seconds: never call it from the interface thread.
    pub fn encoders(&self) -> &[H264Encoder] {
        self.encoders.get_or_init(|| {
            let encoders = available_h264_encoders(&self.tools.ffmpeg);
            tracing::info!(?encoders, "H.264 encoders detected");
            encoders
        })
    }

    /// The waveform stored in the cache under `job`, read from disk only when
    /// it is not the one read last.
    pub fn waveform(&self, job: &Job) -> Result<Arc<Waveform>, ae_analysis::AnalysisError> {
        let mut last = self.waveform.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((key, waveform)) = last.as_ref() {
            if *key == job.cache_key {
                return Ok(Arc::clone(waveform));
            }
        }
        let waveform = Arc::new(ae_analysis::load_waveform(&job.path)?);
        *last = Some((job.cache_key.clone(), Arc::clone(&waveform)));
        Ok(waveform)
    }

    pub fn project(&self) -> MutexGuard<'_, Option<OpenProject>> {
        self.project.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `action` with the open project, or fails with `NoProject`.
    pub fn with_project<T>(
        &self,
        action: impl FnOnce(&OpenProject) -> Result<T, CommandError>,
    ) -> Result<T, CommandError> {
        match self.project().as_ref() {
            Some(open) => action(open),
            None => Err(CommandError::new(
                ErrorCode::NoProject,
                "no project is open",
            )),
        }
    }
}

/// Where the files derived from one asset live in the cache.
struct DerivedFiles {
    proxy: PathBuf,
    proxy_key: String,
    sprite: PathBuf,
    sprite_key: String,
    plan: Option<TranscodePlan>,
    layout: Option<SpriteLayout>,
}

fn derived_files(paths: &AppPaths, asset: &MediaAsset) -> DerivedFiles {
    let params = format!("h={PROXY_HEIGHT};track={}", asset.voice_track);
    let proxy_key = cache_key(&asset.fast_hash, "proxy", PROXY_VERSION, &params);
    // The sprite is cut from the proxy, so it changes whenever the proxy does.
    let sprite_key = cache_key(&proxy_key, "thumbs", THUMBNAILS_VERSION, "");
    let plan = plan_transcode(&asset.probe, &asset.flags, PROXY_HEIGHT);
    let layout = plan
        .as_ref()
        .and_then(|plan| plan_sprite(asset.probe.duration, plan.width, plan.height));
    DerivedFiles {
        proxy: cache_path(&paths.cache, "proxy", &proxy_key, "mp4"),
        sprite: cache_path(&paths.cache, "thumbs", &sprite_key, "jpg"),
        proxy_key,
        sprite_key,
        plan,
        layout,
    }
}

/// Makes the derived files that already exist reachable by the webview.
fn publish(registry: &MediaRegistry, files: &DerivedFiles) -> Derived {
    let mut derived = Derived::default();
    if let (true, Some(plan)) = (files.proxy.is_file(), &files.plan) {
        let id = format!("proxy-{}", files.proxy_key);
        registry.register(&id, files.proxy.clone());
        derived.proxy_url = Some(stream::url_for(&id));
        derived.proxy_frame_rate = rate_pair(Some(plan.frame_rate));
    }
    if let (true, Some(layout)) = (files.sprite.is_file(), &files.layout) {
        let id = format!("thumbs-{}", files.sprite_key);
        registry.register(&id, files.sprite.clone());
        derived.sprite = Some(SpriteView {
            url: stream::url_for(&id),
            columns: layout.columns,
            rows: layout.rows,
            tile_width: layout.tile_width,
            tile_height: layout.tile_height,
            interval_ms: u32::try_from(layout.interval.0 / 1000).unwrap_or(u32::MAX),
            count: layout.count,
        });
    }
    derived
}

/// The analyses that apply to `asset`, with their place in the cache.
fn analysis_jobs(paths: &AppPaths, asset: &MediaAsset) -> Vec<Job> {
    jobs(&paths.cache, &ae_cuts::subject(asset), &Versions::default())
}

pub fn asset_view(app: &AppHandle, asset: &MediaAsset) -> AssetView {
    let state = app.state::<AppState>();
    let files = derived_files(&state.paths, asset);
    let mut derived = publish(&app.state::<MediaRegistry>(), &files);
    let analyses = analysis_jobs(&state.paths, asset);
    derived.analysed = !analyses.is_empty() && analyses.iter().all(Job::is_cached);
    AssetView::new(asset, derived)
}

/// Queues the analyses of `asset` that are not in the cache (waveform,
/// loudness, voice activity, scenes, breaths). Safe to call again: finished
/// results are reused, which is also how an interrupted run is resumed when
/// the project is opened again.
pub fn ensure_analysed(app: &AppHandle, project_path: &Path, asset: &MediaAsset) {
    let state = app.state::<AppState>();
    let original = Path::new(&asset.original_path);
    let pending = analysis_jobs(&state.paths, asset)
        .into_iter()
        .any(|job| !job.is_cached());
    if !pending || !original.is_file() {
        return;
    }
    let subject = original
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let spec = TaskSpec {
        label: TaskKind::Analysis.label(&subject),
        priority: Priority::InitialAnalysis,
        class: ResourceClass::CpuHeavy,
        user_initiated: false,
    };
    let (app, asset, project_path) = (app.clone(), asset.clone(), project_path.to_path_buf());
    state.tasks.submit(spec, move |context| {
        let state = app.state::<AppState>();
        let all = analysis_jobs(&state.paths, &asset);
        let pending: Vec<Job> = all.iter().filter(|job| !job.is_cached()).cloned().collect();
        let original = PathBuf::from(&asset.original_path);
        // Scene changes are looked for in the proxy when there is one: the
        // same picture, much faster to decode.
        let files = derived_files(&state.paths, &asset);
        let picture = if files.proxy.is_file() {
            files.proxy
        } else {
            original.clone()
        };
        let sources = Sources {
            ffmpeg: &state.tools.ffmpeg,
            original: &original,
            picture: &picture,
            duration: asset.probe.duration,
        };
        let subject = ae_cuts::subject(&asset);
        let result = ae_analysis::run(
            &pending,
            &subject,
            &sources,
            context.cancel_token(),
            |fraction, stage| context.progress(fraction, stage),
        );
        match result {
            Ok(()) => {}
            Err(ae_analysis::AnalysisError::Media(MediaError::Cancelled)) => {
                return Err(TaskError::Cancelled)
            }
            Err(error) => return Err(TaskError::Failed(error.to_string())),
        }
        // Remember in the project what was run, if it is still the open one.
        if let Some(open) = state
            .project()
            .as_ref()
            .filter(|open| open.path == project_path)
        {
            for job in &all {
                open.store
                    .set_analysis(&job.record(asset.id, AnalysisStatus::Done))
                    .map_err(|error| TaskError::Failed(error.to_string()))?;
            }
            state.sink.send(AppEvent::Asset(asset_view(&app, &asset)));
        }
        Ok(())
    });
}

fn task_error(error: MediaError) -> TaskError {
    match error {
        MediaError::Cancelled => TaskError::Cancelled,
        other => TaskError::Failed(other.to_string()),
    }
}

/// Writes in the project which proxy `asset` uses, if `project_path` is
/// still the open project. Returns whether it was written.
fn record_proxy(
    state: &AppState,
    project_path: &Path,
    asset: &MediaAsset,
    proxy: &ProxyRef,
) -> Result<bool, ae_store::StoreError> {
    match state
        .project()
        .as_ref()
        .filter(|open| open.path == project_path)
    {
        Some(open) => open.store.set_proxy(asset.id, Some(proxy)),
        None => Ok(false),
    }
}

/// What `ensure_derived` has to do for one asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DerivedStep {
    /// Everything is in place, or nothing can be done (no video, no original).
    Nothing,
    /// The files are in the cache, made for another project: this project
    /// only has to point at them.
    Record,
    /// The files are missing: queue the task that makes them.
    Generate,
}

/// Decides the step from what is on disk (`ready`: proxy and thumbnails in
/// the cache), what the project has `recorded` and the proxy the asset should
/// have (`expected`; `None` when it has no video).
fn derived_step(
    ready: bool,
    original_exists: bool,
    recorded: Option<&ProxyRef>,
    expected: Option<&ProxyRef>,
) -> DerivedStep {
    match (expected, ready) {
        (None, _) => DerivedStep::Nothing,
        (Some(expected), true) if recorded != Some(expected) => DerivedStep::Record,
        (Some(_), true) => DerivedStep::Nothing,
        (Some(_), false) if original_exists => DerivedStep::Generate,
        (Some(_), false) => DerivedStep::Nothing,
    }
}

/// Queues the generation of the proxy and the thumbnails of `asset` if they
/// are not in the cache. Safe to call again: finished work is reused.
pub fn ensure_derived(app: &AppHandle, project_path: &Path, asset: &MediaAsset) {
    let state = app.state::<AppState>();
    let files = derived_files(&state.paths, asset);
    let original = Path::new(&asset.original_path);
    let ready = files.proxy.is_file() && (files.layout.is_none() || files.sprite.is_file());
    let cached = files.plan.as_ref().map(|plan| ProxyRef {
        cache_key: files.proxy_key.clone(),
        width: plan.width,
        height: plan.height,
    });
    let step = derived_step(
        ready,
        original.is_file(),
        asset.proxy.as_ref(),
        cached.as_ref(),
    );
    if let (DerivedStep::Record, Some(proxy)) = (step, &cached) {
        if let Err(error) = record_proxy(&state, project_path, asset, proxy) {
            tracing::warn!(%error, "could not record the cached proxy in the project");
        }
    }
    if step != DerivedStep::Generate {
        // Nothing to wait for: the analyses can start right away.
        ensure_analysed(app, project_path, asset);
        return;
    }
    let subject = original
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let spec = TaskSpec {
        label: TaskKind::Proxy.label(&subject),
        priority: Priority::InitialAnalysis,
        class: ResourceClass::Encode,
        user_initiated: false,
    };
    let (app, asset, project_path) = (app.clone(), asset.clone(), project_path.to_path_buf());
    state.tasks.submit(spec, move |context| {
        let state = app.state::<AppState>();
        let files = derived_files(&state.paths, &asset);
        let Some(plan) = files.plan.clone() else {
            return Err(TaskError::Failed("the media has no video stream".into()));
        };
        if !files.proxy.is_file() {
            context.progress(0.0, "encoding");
            let request = ProxyRequest {
                ffmpeg: &state.tools.ffmpeg,
                input: Path::new(&asset.original_path),
                output: &files.proxy,
                info: &asset.probe,
                flags: &asset.flags,
                voice_track: asset.voice_track,
                encoders: state.encoders(),
                max_height: PROXY_HEIGHT,
            };
            generate_proxy(&request, context.cancel_token(), |fraction| {
                context.progress(fraction * 0.95, "encoding");
            })
            .map_err(task_error)?;
        }
        if let Some(layout) = files.layout.as_ref().filter(|_| !files.sprite.is_file()) {
            context.progress(0.96, "thumbnails");
            generate_sprite(
                &state.tools.ffmpeg,
                &files.proxy,
                &files.sprite,
                layout,
                context.cancel_token(),
            )
            .map_err(task_error)?;
        }

        // Record the proxy only if the same project is still open.
        let proxy = ProxyRef {
            cache_key: files.proxy_key.clone(),
            width: plan.width,
            height: plan.height,
        };
        let recorded = record_proxy(&state, &project_path, &asset, &proxy)
            .map_err(|error| TaskError::Failed(error.to_string()))?;
        if recorded {
            let asset = MediaAsset {
                proxy: Some(proxy),
                ..asset.clone()
            };
            state.sink.send(AppEvent::Asset(asset_view(&app, &asset)));
        }
        // With the proxy in place, the analyses that look at the picture
        // can use it.
        ensure_analysed(&app, &project_path, &asset);
        Ok(())
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proxy(key: &str) -> ProxyRef {
        ProxyRef {
            cache_key: key.into(),
            width: 1280,
            height: 720,
        }
    }

    #[test]
    fn a_proxy_found_in_the_cache_is_recorded_once() {
        let expected = proxy("a");
        // Imported into a second project: the files exist, the project does not know.
        assert_eq!(
            derived_step(true, true, None, Some(&expected)),
            DerivedStep::Record
        );
        // The recipe changed since the project recorded its proxy.
        assert_eq!(
            derived_step(true, true, Some(&proxy("old")), Some(&expected)),
            DerivedStep::Record
        );
        // Reopened later: nothing to write.
        assert_eq!(
            derived_step(true, true, Some(&expected), Some(&expected)),
            DerivedStep::Nothing
        );
        // The original may be gone; the cached proxy still serves.
        assert_eq!(
            derived_step(true, false, None, Some(&expected)),
            DerivedStep::Record
        );
    }

    #[test]
    fn missing_files_are_generated_only_when_possible() {
        let expected = proxy("a");
        assert_eq!(
            derived_step(false, true, None, Some(&expected)),
            DerivedStep::Generate
        );
        // A recorded proxy whose file was cleaned from the cache is made again.
        assert_eq!(
            derived_step(false, true, Some(&expected), Some(&expected)),
            DerivedStep::Generate
        );
        assert_eq!(
            derived_step(false, false, None, Some(&expected)),
            DerivedStep::Nothing
        );
        // No video stream: there is no proxy to make.
        assert_eq!(derived_step(false, true, None, None), DerivedStep::Nothing);
    }
}
