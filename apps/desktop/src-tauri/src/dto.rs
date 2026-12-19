//! Types that cross to the webview. JSON numbers cannot carry 64-bit
//! integers, so times are in milliseconds and sizes in KiB, as `u32`.

use ae_core::media::Hdr;
use ae_core::project::{MediaAsset, Project, VoiceChoice};
use ae_tasks::{TaskEvent, TaskState};
use serde::Serialize;
use specta::Type;

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProjectView {
    pub id: String,
    pub name: String,
    pub path: String,
    pub assets: Vec<AssetView>,
}

impl ProjectView {
    pub fn new(project: Project, path: String, assets: Vec<AssetView>) -> Self {
        Self {
            id: project.id,
            name: project.name,
            path,
            assets,
        }
    }
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AudioTrackView {
    pub codec: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub language: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum HdrView {
    Hlg,
    Pq,
    DolbyVision,
}

/// How the voice track was decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum VoiceChoiceView {
    /// The app is still looking for the track with the most speech.
    Pending,
    Detected,
    User,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SpriteView {
    pub url: String,
    pub columns: u32,
    pub rows: u32,
    pub tile_width: u32,
    pub tile_height: u32,
    pub interval_ms: u32,
    pub count: u32,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AssetView {
    pub id: u32,
    pub file_name: String,
    pub original_path: String,
    /// The original file is not where it was imported from.
    pub missing: bool,
    pub size_kib: u32,
    pub duration_ms: u32,
    pub container: String,
    pub video_codec: Option<String>,
    /// Size as displayed, with the rotation applied.
    pub width: u32,
    pub height: u32,
    /// Frames per second as `[numerator, denominator]`.
    pub frame_rate: Option<(u32, u32)>,
    pub audio: Vec<AudioTrackView>,
    pub voice_track: u32,
    pub voice_choice: VoiceChoiceView,
    pub vfr: bool,
    pub hdr: Option<HdrView>,
    pub rotation: u16,
    pub mixed_sample_rates: bool,
    pub in_onedrive: bool,
    /// `stream://` address of the proxy, once it exists.
    pub proxy_url: Option<String>,
    pub proxy_frame_rate: Option<(u32, u32)>,
    pub sprite: Option<SpriteView>,
    /// Every analysis of the asset is in the cache: cuts can be suggested
    /// and the waveform drawn.
    pub analysed: bool,
}

/// Parts of an [`AssetView`] that come from the cache and not from the project.
#[derive(Debug, Clone, Default)]
pub struct Derived {
    pub proxy_url: Option<String>,
    pub proxy_frame_rate: Option<(u32, u32)>,
    pub sprite: Option<SpriteView>,
    pub analysed: bool,
}

fn pair(rate: ae_core::time::Rational) -> Option<(u32, u32)> {
    Some((
        u32::try_from(rate.num()).ok()?,
        u32::try_from(rate.den()).ok()?,
    ))
}

pub fn rate_pair(rate: Option<ae_core::time::Rational>) -> Option<(u32, u32)> {
    rate.and_then(pair)
}

impl AssetView {
    pub fn new(asset: &MediaAsset, derived: Derived) -> Self {
        let path = std::path::Path::new(&asset.original_path);
        let video = asset.probe.video.as_ref();
        let (width, height) = video.map_or((0, 0), |video| video.display_size());
        Self {
            id: u32::try_from(asset.id.0).unwrap_or(u32::MAX),
            file_name: path.file_name().map_or_else(
                || asset.original_path.clone(),
                |name| name.to_string_lossy().into_owned(),
            ),
            original_path: asset.original_path.clone(),
            missing: !path.is_file(),
            size_kib: u32::try_from(asset.probe.size_bytes / 1024).unwrap_or(u32::MAX),
            duration_ms: u32::try_from(asset.probe.duration.0 / 1000).unwrap_or(0),
            container: asset.probe.container.clone(),
            video_codec: video.map(|video| video.codec.clone()),
            width,
            height,
            frame_rate: video.and_then(|video| rate_pair(video.frame_rate)),
            audio: asset
                .probe
                .audio
                .iter()
                .map(|audio| AudioTrackView {
                    codec: audio.codec.clone(),
                    sample_rate: audio.sample_rate,
                    channels: audio.channels,
                    language: audio.language.clone(),
                })
                .collect(),
            voice_track: asset.voice_track,
            voice_choice: match asset.voice_choice {
                VoiceChoice::Pending => VoiceChoiceView::Pending,
                VoiceChoice::Detected => VoiceChoiceView::Detected,
                VoiceChoice::User => VoiceChoiceView::User,
            },
            vfr: asset.flags.vfr,
            hdr: asset.flags.hdr.map(|hdr| match hdr {
                Hdr::Hlg => HdrView::Hlg,
                Hdr::Pq => HdrView::Pq,
                Hdr::DolbyVision => HdrView::DolbyVision,
            }),
            rotation: asset.flags.rotation,
            mixed_sample_rates: asset.flags.mixed_sample_rates,
            in_onedrive: asset.flags.in_onedrive,
            proxy_url: derived.proxy_url,
            proxy_frame_rate: derived.proxy_frame_rate,
            sprite: derived.sprite,
            analysed: derived.analysed,
        }
    }
}

/// What a background task is doing; the webview turns it into a sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum TaskKind {
    Proxy,
    Analysis,
    Export,
    /// A transcription model downloaded or imported; the subject is its id.
    Model,
    Transcription,
    /// The treated voice of the preview.
    VoicePreview,
    /// A recipe applied to many files; the subject is the recipe's name.
    Batch,
    /// A new version of the app; the subject is its number.
    Update,
    /// The subtitles alone, with alpha; the subject is the output file.
    CaptionVideo,
    /// A sound recorded apart lined up with the video; the subject is its
    /// file.
    Sync,
}

impl TaskKind {
    const fn tag(self) -> &'static str {
        match self {
            Self::Proxy => "proxy",
            Self::Analysis => "analysis",
            Self::Export => "export",
            Self::Model => "model",
            Self::Transcription => "transcription",
            Self::VoicePreview => "voice",
            Self::Batch => "batch",
            Self::Update => "update",
            Self::CaptionVideo => "captionVideo",
            Self::Sync => "sync",
        }
    }

    /// Label stored in the task manager: the kind and the file it is about.
    pub fn label(self, subject: &str) -> String {
        format!("{}:{subject}", self.tag())
    }

    fn parse(label: &str) -> Option<(Self, &str)> {
        let (tag, subject) = label.split_once(':')?;
        [
            Self::Proxy,
            Self::Analysis,
            Self::Export,
            Self::Model,
            Self::Transcription,
            Self::VoicePreview,
            Self::Batch,
            Self::Update,
            Self::CaptionVideo,
            Self::Sync,
        ]
        .into_iter()
        .find(|kind| kind.tag() == tag)
        .map(|kind| (kind, subject))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum TaskStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TaskView {
    pub id: u32,
    pub kind: TaskKind,
    /// File the task is about.
    pub subject: String,
    pub status: TaskStatus,
    /// Technical detail of a failure, for the log and for support.
    pub error: Option<String>,
    pub progress: Option<f32>,
    /// Key of the current stage, for example `encoding`.
    pub stage: String,
    pub elapsed_ms: u32,
    pub eta_ms: Option<u32>,
}

impl TaskView {
    /// `None` for a task whose label this app did not create.
    pub fn new(event: &TaskEvent) -> Option<Self> {
        let (kind, subject) = TaskKind::parse(&event.label)?;
        let (status, error) = match &event.state {
            TaskState::Queued => (TaskStatus::Queued, None),
            TaskState::Running => (TaskStatus::Running, None),
            TaskState::Succeeded => (TaskStatus::Succeeded, None),
            TaskState::Failed(message) => (TaskStatus::Failed, Some(message.clone())),
            TaskState::Cancelled => (TaskStatus::Cancelled, None),
        };
        Some(Self {
            id: u32::try_from(event.id.0).unwrap_or(u32::MAX),
            kind,
            subject: subject.to_owned(),
            status,
            error,
            progress: event.progress,
            stage: event.stage.clone(),
            elapsed_ms: u32::try_from(event.elapsed_ms).unwrap_or(u32::MAX),
            eta_ms: event
                .eta_ms
                .map(|eta| u32::try_from(eta).unwrap_or(u32::MAX)),
        })
    }
}

/// Everything the Rust side pushes to the webview, through one channel.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(tag = "type", content = "payload", rename_all = "camelCase")]
pub enum AppEvent {
    Task(TaskView),
    /// An asset was added to the open project or changed.
    Asset(AssetView),
    /// The edits of an asset changed outside a command of the interface:
    /// a transcription that finished. Carries the asset id.
    Edited(u32),
    /// The treated voice of an asset is ready to play. Carries the asset id.
    AudioPreview(u32),
    /// One file of a batch ended.
    BatchFile(crate::batch::BatchFileView),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ImportIssueKind {
    AlreadyImported,
    /// The content is only in the cloud: reading it would download it.
    CloudOnly,
    NoVideo,
    Unreadable,
    /// A folder whose files could not be listed.
    UnreadableFolder,
    /// Imported, but not added at the end of the sequence.
    NotInSequence,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportIssue {
    pub path: String,
    pub kind: ImportIssueKind,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportOutcome {
    /// Media files found among what was given.
    pub found: u32,
    pub imported: u32,
    pub issues: Vec<ImportIssue>,
}

/// The open project, as its settings show it.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSettingsView {
    pub name: String,
    pub path: String,
    /// Seconds since the Unix epoch.
    pub created_at: u32,
    /// Version of the app that created the project.
    pub app_version: String,
    pub schema_version: u32,
}

/// What the search for missing media in a folder did.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RelinkOutcome {
    /// Assets found and pointed at their file.
    pub relinked: u32,
    /// Assets still missing after the search.
    pub still_missing: u32,
    /// Folders and files that could not be read, with the reason.
    pub unreadable: Vec<String>,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize, Type, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RecentProject {
    pub path: String,
    pub name: String,
    /// Seconds since the Unix epoch.
    pub opened_at: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ErrorCode {
    NoProject,
    AlreadyExists,
    NotAProject,
    NewerVersion,
    Corrupt,
    UnknownAsset,
    /// The file chosen for a missing asset has other content.
    DifferentFile,
    /// A project name that is empty or too long.
    InvalidName,
    WouldOverwriteSource,
    /// The project changed while the edit was being prepared.
    Conflict,
    /// The analyses of the media have not finished yet.
    NotAnalysed,
    /// A video of the sequence has no voice activity yet, and the music of
    /// the sequence goes down under its speech; the detail names it.
    SequenceNotAnalysed,
    /// The media has no audio track to work on.
    NoAudio,
    /// The transcription model chosen is not on this machine.
    ModelMissing,
    /// A file is not one of the transcription models.
    WrongModelFile,
    /// A download failed.
    Network,
    /// The text given is not a single word.
    InvalidText,
    /// A subtitle template or style that cannot be used.
    InvalidTemplate,
    /// A file that is not a TTF or OTF font.
    InvalidFont,
    /// The subtitles use a font that is not available.
    MissingFont,
    /// Voice chain settings out of range.
    InvalidAudio,
    /// A sound that cannot be imported as an effect (silent, too long, no
    /// sound, no license).
    InvalidSound,
    /// An effect names a sound that is not in the library.
    MissingSound,
    /// A music or overlay file is not where it was added, or changed.
    MissingFile,
    /// A file that is only in the cloud (OneDrive) and not on this machine.
    CloudOnly,
    /// A file without the sound or the picture it is added for.
    InvalidMedia,
    /// Two pieces of music at the same time on the one music track.
    Overlap,
    /// Two fixed framings of the picture over the same stretch.
    HoldOverlap,
    /// A fixed framing that is not one of this video's (any more).
    UnknownHold,
    /// The LUT of the colour is no longer in the LUT folder.
    MissingLut,
    /// A position, length or level out of its range.
    InvalidValue,
    /// A recipe that cannot be saved or run as it is.
    InvalidRecipe,
    UnknownRecipe,
    /// Export settings that cannot be used.
    InvalidExportSettings,
    /// A preference out of range, or an encoder that does not work here.
    InvalidSettings,
    /// The cache cannot be emptied while a project is open or a task runs.
    CacheInUse,
    /// A folder without a working FFmpeg and FFprobe.
    InvalidFfmpeg,
    /// The update server could not be asked, or has no newer version.
    UpdateCheck,
    /// Refused while tasks run.
    TasksRunning,
    /// The video has no subtitles to write alone.
    NoCaptions,
    /// "Montar sequência" in a project without videos.
    NoVideos,
    /// A clip of the sequence shorter than 40 ms, or a split too near its
    /// edges.
    ShortClip,
    /// A transition into the first clip, or longer than 3 s.
    InvalidTransition,
    Io,
    Internal,
}

/// Failure of a command. `code` selects the message shown to the user;
/// `detail` is technical and goes to the log.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CommandError {
    pub code: ErrorCode,
    pub detail: String,
}

impl CommandError {
    /// Every failure of a command is created here, and so reaches the log
    /// as well as the user.
    pub fn new(code: ErrorCode, detail: impl Into<String>) -> Self {
        let detail = detail.into();
        tracing::warn!(?code, %detail, "command failed");
        Self { code, detail }
    }
}

impl From<ae_store::StoreError> for CommandError {
    fn from(error: ae_store::StoreError) -> Self {
        use ae_store::StoreError as E;
        let code = match &error {
            E::AlreadyExists(_) => ErrorCode::AlreadyExists,
            E::NotAProject => ErrorCode::NotAProject,
            E::NewerSchema { .. } => ErrorCode::NewerVersion,
            E::Corrupt(_) => ErrorCode::Corrupt,
            E::Io(_) => ErrorCode::Io,
            E::Conflict(_) => ErrorCode::Conflict,
            E::Sqlite(_) | E::Json(_) => ErrorCode::Internal,
        };
        Self::new(code, error.to_string())
    }
}

impl From<std::io::Error> for CommandError {
    fn from(error: std::io::Error) -> Self {
        Self::new(ErrorCode::Io, error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use ae_tasks::TaskId;

    use super::*;

    fn event(label: &str, state: TaskState) -> TaskEvent {
        TaskEvent {
            id: TaskId(7),
            label: label.to_owned(),
            state,
            progress: Some(0.25),
            stage: "encoding".into(),
            elapsed_ms: 1500,
            eta_ms: Some(4500),
        }
    }

    #[test]
    fn task_labels_round_trip_even_with_colons_in_the_name() {
        let label = TaskKind::Export.label("aula 1: introdução.mp4");
        let view = TaskView::new(&event(&label, TaskState::Running)).unwrap();
        assert_eq!(
            (view.kind, view.subject.as_str()),
            (TaskKind::Export, "aula 1: introdução.mp4")
        );
        assert_eq!(
            (view.id, view.status, view.eta_ms),
            (7, TaskStatus::Running, Some(4500))
        );
        assert!(TaskView::new(&event("unknown:x", TaskState::Running)).is_none());
        assert!(TaskView::new(&event("no separator", TaskState::Running)).is_none());
    }

    #[test]
    fn a_failure_carries_its_detail() {
        let label = TaskKind::Proxy.label("a.mp4");
        let view = TaskView::new(&event(&label, TaskState::Failed("disk full".into()))).unwrap();
        assert_eq!(
            (view.status, view.error.as_deref()),
            (TaskStatus::Failed, Some("disk full"))
        );
    }
}
