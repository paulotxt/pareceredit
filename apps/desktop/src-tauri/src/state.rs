//! State shared by the commands: the open project, the task queue and the
//! channel to the webview.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use ae_analysis::{
    jobs, most_speech, speech_per_track, Job, Picture, Sources, Subject, Versions, Waveform,
};
use ae_core::analysis::{AnalysisKind, AnalysisRecord, AnalysisStatus};
use ae_core::project::{MediaAsset, ProxyRef, VoiceChoice};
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
    /// Where they were found, and why a folder chosen in the settings was
    /// skipped (shown on the settings screen).
    pub origin: ae_media::ToolOrigin,
    pub skipped: Option<String>,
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

/// The files that queued and running tasks are going to produce, by cache
/// key, so the same proxy or analysis is never made by two tasks at once.
#[derive(Clone, Default)]
struct Claims(Arc<Mutex<ClaimsInner>>);

#[derive(Default)]
struct ClaimsInner {
    /// Which claim holds each cache key.
    holders: HashMap<String, u64>,
    last_claim: u64,
}

/// Cache keys reserved for one task. Dropping it frees them, whether the
/// task ran, failed, or was cancelled while still in the queue.
struct Claim {
    id: u64,
    keys: Vec<String>,
    claims: Claims,
}

impl Claims {
    fn lock(&self) -> MutexGuard<'_, ClaimsInner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reserves the `keys` nobody holds. Returns which of them were free, in
    /// the order given, and the claim that now holds those.
    fn take(&self, keys: &[String]) -> (Vec<bool>, Claim) {
        let mut inner = self.lock();
        inner.last_claim += 1;
        let id = inner.last_claim;
        let free: Vec<bool> = keys
            .iter()
            .map(|key| {
                let taken = inner.holders.contains_key(key);
                if !taken {
                    inner.holders.insert(key.clone(), id);
                }
                !taken
            })
            .collect();
        let held = keys
            .iter()
            .zip(&free)
            .filter(|(_, &free)| free)
            .map(|(key, _)| key.clone())
            .collect();
        let claim = Claim {
            id,
            keys: held,
            claims: self.clone(),
        };
        (free, claim)
    }

    /// Frees everything: for when every task was told to stop. Work that is
    /// being abandoned must not keep the next project waiting for it.
    fn forget(&self) {
        self.lock().holders.clear();
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        let mut inner = self.claims.lock();
        for key in &self.keys {
            // After `forget`, the key may be another claim's by now.
            if inner.holders.get(key) == Some(&self.id) {
                inner.holders.remove(key);
            }
        }
    }
}

pub struct AppState {
    pub paths: AppPaths,
    pub tools: Tools,
    pub tasks: TaskManager,
    pub sink: Arc<EventSink>,
    project: Mutex<Option<OpenProject>>,
    encoders: OnceLock<Vec<H264Encoder>>,
    /// The encoder chosen in the settings (its FFmpeg name), tried first.
    preferred_encoder: Mutex<Option<String>>,
    /// The waveform read last, by cache key: the timeline asks for stretches
    /// of the same one many times a second while it scrolls.
    waveform: Mutex<Option<(String, Arc<Waveform>)>>,
    in_flight: Claims,
}

impl AppState {
    pub fn new(
        paths: AppPaths,
        tools: ae_media::ToolPaths,
        preferred_encoder: Option<String>,
    ) -> Self {
        let sink = Arc::new(EventSink::default());
        let task_sink = Arc::clone(&sink);
        let monitor = crate::monitor::TaskMonitor::start();
        let tasks = TaskManager::new(Limits::default(), move |event| {
            let id = event.id.0;
            match &event.state {
                TaskState::Running => monitor.started(id),
                state if state.is_final() => {
                    let peak_mib = monitor.ended(id).map(|bytes| bytes >> 20);
                    if let TaskState::Failed(message) = state {
                        tracing::error!(id, task = %event.label, %message, elapsed_ms = event.elapsed_ms, ?peak_mib, "task failed");
                    } else {
                        tracing::info!(id, task = %event.label, ?state, elapsed_ms = event.elapsed_ms, ?peak_mib, "task finished");
                    }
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
                ffmpeg: tools.ffmpeg,
                ffprobe: tools.ffprobe,
                origin: tools.origin,
                skipped: tools.skipped.map(|error| error.to_string()),
            },
            tasks,
            sink,
            project: Mutex::default(),
            encoders: OnceLock::new(),
            preferred_encoder: Mutex::new(preferred_encoder),
            waveform: Mutex::default(),
            in_flight: Claims::default(),
        }
    }

    /// Stops every task: the project they worked for is going away.
    pub fn cancel_all_tasks(&self) {
        self.tasks.cancel_all();
        self.in_flight.forget();
    }

    /// Encoders that work on this machine. The first call tests them, which
    /// takes a few seconds: never call it from the interface thread.
    /// The one chosen in the settings comes first, when it works here.
    pub fn encoders(&self) -> Vec<H264Encoder> {
        let mut encoders = self.detected_encoders().to_vec();
        let preferred = self
            .preferred_encoder
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(name) = preferred {
            if let Some(index) = encoders
                .iter()
                .position(|encoder| encoder.ffmpeg_name() == name)
            {
                let chosen = encoders.remove(index);
                encoders.insert(0, chosen);
            }
        }
        encoders
    }

    /// Encoders that work on this machine, in the order of preference of
    /// `ae-media`. The first call tests them, which takes a few seconds.
    pub fn detected_encoders(&self) -> &[H264Encoder] {
        self.encoders.get_or_init(|| {
            let encoders = available_h264_encoders(&self.tools.ffmpeg);
            tracing::info!(?encoders, "H.264 encoders detected");
            encoders
        })
    }

    pub fn set_preferred_encoder(&self, name: Option<String>) {
        *self
            .preferred_encoder
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = name;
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

/// Marks a cached file as used now, so the cleanup of the cache keeps it
/// (least recently used first). Not being able to is only logged: the file
/// itself is still there and readable.
fn mark_used(path: &Path) {
    if let Err(error) = ae_store::touch_cached(path) {
        tracing::warn!(%error, file = %path.display(), "could not mark a cached file as used");
    }
}

/// Makes the derived files that already exist reachable by the webview.
fn publish(registry: &MediaRegistry, files: &DerivedFiles) -> Derived {
    let mut derived = Derived::default();
    for file in [&files.proxy, &files.sprite] {
        if file.is_file() {
            mark_used(file);
        }
    }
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

/// The analyses that apply to `asset`, with their place in the cache. The
/// app looks for the scenes in the proxy.
pub(crate) fn analysis_jobs(paths: &AppPaths, asset: &MediaAsset) -> Vec<Job> {
    let subject = Subject {
        picture: Picture::Proxy {
            height: PROXY_HEIGHT,
        },
        ..ae_cuts::subject(asset)
    };
    jobs(&paths.cache, &subject, &Versions::default())
}

/// Whether `job` works on the sound alone. Those need nothing but the
/// original file; the scenes are looked for in the proxy and wait for it.
fn listens(job: &Job) -> bool {
    job.kind != AnalysisKind::Scenes
}

pub fn asset_view(app: &AppHandle, asset: &MediaAsset) -> AssetView {
    let state = app.state::<AppState>();
    let files = derived_files(&state.paths, asset);
    let mut derived = publish(&app.state::<MediaRegistry>(), &files);
    // The cuts and the waveform need what listens to the sound, not the scenes.
    let heard: Vec<Job> = analysis_jobs(&state.paths, asset)
        .into_iter()
        .filter(listens)
        .collect();
    derived.analysed = !heard.is_empty() && heard.iter().all(Job::is_cached);
    AssetView::new(asset, derived)
}

/// Of the records of the analyses that are `finished`, the ones the project
/// does not hold as they are.
fn records_to_write(
    recorded: &[AnalysisRecord],
    finished: Vec<AnalysisRecord>,
) -> Vec<AnalysisRecord> {
    finished
        .into_iter()
        .filter(|record| !recorded.contains(record))
        .collect()
}

/// Writes in the project which analyses of `asset` are in the cache, if
/// `project_path` is still the open project. A result may have been made
/// for another project, or by the CLI: this project has to point at it all
/// the same. Returns how many records were written.
fn record_analyses(
    state: &AppState,
    project_path: &Path,
    asset: &MediaAsset,
    jobs: &[Job],
) -> Result<usize, ae_store::StoreError> {
    let guard = state.project();
    let Some(open) = guard.as_ref().filter(|open| open.path == project_path) else {
        return Ok(0);
    };
    let finished = jobs
        .iter()
        .filter(|job| job.is_cached())
        .map(|job| job.record(asset.id, AnalysisStatus::Done))
        .collect();
    let missing = records_to_write(&open.store.analyses(asset.id)?, finished);
    for record in &missing {
        open.store.set_analysis(record)?;
    }
    Ok(missing.len())
}

/// Queues the analyses of `asset` that are not in the cache and can run now:
/// what listens to the sound (waveform, loudness, voice activity, breaths)
/// as soon as there is an original file, the scenes once there is a proxy
/// to look at. Safe to call again: finished results are reused, which is
/// also how an interrupted run is resumed when the project is opened again,
/// and what a task is already making is not queued twice.
pub fn ensure_analysed(app: &AppHandle, project_path: &Path, asset: &MediaAsset) {
    let state = app.state::<AppState>();
    let original = Path::new(&asset.original_path);
    let all = analysis_jobs(&state.paths, asset);
    for job in all.iter().filter(|job| job.is_cached()) {
        mark_used(&job.path);
    }
    let has_proxy = derived_files(&state.paths, asset).proxy.is_file();
    let wanted: Vec<Job> = all
        .iter()
        .filter(|job| original.is_file() && !job.is_cached() && (listens(job) || has_proxy))
        .cloned()
        .collect();
    let keys: Vec<String> = wanted.iter().map(|job| job.cache_key.clone()).collect();
    let (free, claim) = state.in_flight.take(&keys);
    let pending: Vec<Job> = wanted
        .into_iter()
        .zip(free)
        .filter(|(_, free)| *free)
        .map(|(job, _)| job)
        .collect();
    if pending.is_empty() {
        // Nothing to make, but what is in the cache still has to be recorded.
        if let Err(error) = record_analyses(&state, project_path, asset, &all) {
            tracing::warn!(%error, "could not record the cached analyses in the project");
        }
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
        // Held until the task ends, however it ends.
        let _claim = claim;
        let state = app.state::<AppState>();
        let original = PathBuf::from(&asset.original_path);
        // Scene changes are looked for in the proxy: the same picture, much
        // faster to decode.
        let picture = derived_files(&state.paths, &asset).proxy;
        // Another program may have made some of them in the meantime, and
        // the proxy may be gone from the cache.
        let pending: Vec<Job> = pending
            .into_iter()
            .filter(|job| !job.is_cached() && (listens(job) || picture.is_file()))
            .collect();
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
        record_analyses(&state, &project_path, &asset, &all)
            .map_err(|error| TaskError::Failed(error.to_string()))?;
        if state
            .project()
            .as_ref()
            .is_some_and(|open| open.path == project_path)
        {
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

/// Gets an asset ready to work on: first, when it has several audio tracks
/// and nobody chose yet, the track with the most speech is found and taken
/// as the voice; then its proxy, thumbnails and analyses, for that track.
pub fn prepare(app: &AppHandle, project_path: &Path, asset: &MediaAsset) {
    let state = app.state::<AppState>();
    let original = Path::new(&asset.original_path);
    let tracks = u32::try_from(asset.probe.audio.len()).unwrap_or(u32::MAX);
    if asset.voice_choice != VoiceChoice::Pending || tracks < 2 || !original.is_file() {
        ensure_derived(app, project_path, asset);
        return;
    }
    let (free, claim) = state
        .in_flight
        .take(std::slice::from_ref(&format!("voice:{}", asset.fast_hash)));
    if free != [true] {
        // A task is already listening to its tracks.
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
        let _claim = claim;
        let state = app.state::<AppState>();
        let original = PathBuf::from(&asset.original_path);
        let sources = Sources {
            ffmpeg: &state.tools.ffmpeg,
            original: &original,
            picture: &original,
            duration: asset.probe.duration,
        };
        let totals = speech_per_track(
            &state.paths.cache,
            &asset.fast_hash,
            tracks,
            &sources,
            context.cancel_token(),
            |fraction| context.progress(fraction, "voice"),
        )
        .map_err(|error| match error {
            ae_analysis::AnalysisError::Media(MediaError::Cancelled) => TaskError::Cancelled,
            other => TaskError::Failed(other.to_string()),
        })?;
        let track = most_speech(&totals).unwrap_or(0);
        tracing::info!(asset = asset.id.0, ?totals, track, "voice track found");
        let updated = {
            let guard = state.project();
            match guard.as_ref().filter(|open| open.path == project_path) {
                Some(open) => {
                    open.store
                        .set_voice_track(asset.id, track, VoiceChoice::Detected)
                        .map_err(|error| TaskError::Failed(error.to_string()))?;
                    Some(MediaAsset {
                        voice_track: track,
                        voice_choice: VoiceChoice::Detected,
                        ..asset.clone()
                    })
                }
                None => None,
            }
        };
        if let Some(asset) = updated {
            state.sink.send(AppEvent::Asset(asset_view(&app, &asset)));
            ensure_derived(&app, &project_path, &asset);
        }
        Ok(())
    });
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
/// are not in the cache, and its analyses. Safe to call again: finished work
/// is reused, and what a task is already making is not queued twice. Calling
/// it again is also how a failed or cancelled attempt is repeated.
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
    // What listens to the sound does not wait for the proxy, and does not
    // depend on it being made at all.
    ensure_analysed(app, project_path, asset);
    if step != DerivedStep::Generate {
        return;
    }
    let (free, claim) = state.in_flight.take(std::slice::from_ref(&files.proxy_key));
    if free != [true] {
        // A task is already making this proxy.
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
        // Held until the task ends, however it ends.
        let _claim = claim;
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
                encoders: &state.encoders(),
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
        // With the proxy in place, the scenes can be looked for in it.
        ensure_analysed(&app, &project_path, &asset);
        Ok(())
    });
}

#[cfg(test)]
mod tests {
    use ae_core::project::AssetId;

    use super::*;

    fn record(kind: AnalysisKind, cache_key: &str) -> AnalysisRecord {
        AnalysisRecord {
            asset_id: AssetId(1),
            kind,
            algo_version: 1,
            params_hash: "p".into(),
            cache_key: cache_key.into(),
            status: AnalysisStatus::Done,
        }
    }

    /// The defect the audit of Sprint 2 found: a project whose analyses
    /// were all in the cache already was left without their records.
    #[test]
    fn analyses_found_in_the_cache_are_recorded_once() {
        let finished = vec![
            record(AnalysisKind::Waveform, "w"),
            record(AnalysisKind::Vad, "v"),
        ];
        // Imported into a second project: the results exist, the project does not know.
        assert_eq!(records_to_write(&[], finished.clone()), finished);
        // Opened again later: nothing to write.
        assert_eq!(records_to_write(&finished, finished.clone()), []);
        // A new version of one algorithm made a new result: only that record changes.
        let newer = vec![
            record(AnalysisKind::Waveform, "w"),
            record(AnalysisKind::Vad, "v2"),
        ];
        assert_eq!(
            records_to_write(&finished, newer),
            [record(AnalysisKind::Vad, "v2")]
        );
    }

    #[test]
    fn an_analysis_is_claimed_by_one_task_at_a_time() {
        let claims = Claims::default();
        let keys =
            |names: &[&str]| -> Vec<String> { names.iter().map(|&n| n.to_owned()).collect() };

        let (free, first) = claims.take(&keys(&["vad", "waveform"]));
        assert_eq!(free, [true, true]);
        // A second request while the first task lives gets only what is new.
        let (free, second) = claims.take(&keys(&["vad", "scenes"]));
        assert_eq!(free, [false, true]);
        // When the first task ends, however it ends, its analyses are free again.
        drop(first);
        let (free, third) = claims.take(&keys(&["vad", "scenes"]));
        assert_eq!(free, [true, false]);
        drop(second);
        drop(third);
        assert!(claims.lock().holders.is_empty());
    }

    #[test]
    fn forgetting_the_claims_does_not_let_an_old_task_free_a_new_claim() {
        let claims = Claims::default();
        let key = vec!["vad".to_owned()];
        let (_, abandoned) = claims.take(&key);
        // Every task was told to stop; the next project asks for the same analysis.
        claims.forget();
        let (free, current) = claims.take(&key);
        assert_eq!(free, [true]);
        // The abandoned task ends later: the key still belongs to the new one.
        drop(abandoned);
        let (free, _) = claims.take(&key);
        assert_eq!(free, [false]);
        drop(current);
        let (free, _) = claims.take(&key);
        assert_eq!(free, [true]);
    }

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
