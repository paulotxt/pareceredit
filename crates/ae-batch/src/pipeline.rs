//! The edit of one file of a project without interaction: voice track,
//! analyses, transcription, cuts, subtitles, voice chain and export.

use std::path::{Path, PathBuf};

use ae_analysis::{jobs, AnalysisError, Job, Sources, VadParams, Versions};
use ae_audio::{prepare_voice, ChainError, PrepareError, PrepareRequest, VoiceChain};
use ae_captions::CaptionsError;
use ae_core::analysis::AnalysisStatus;
use ae_core::ops::SourceRange;
use ae_core::project::{MediaAsset, VoiceChoice};
use ae_core::time::Micros;
use ae_core::timemap::TimeMap;
use ae_cuts::{
    accept_all, adopt_transcript, detected, edits, subject, suggest_cuts, words_from, CutParams,
    CutsError, Intensity,
};
use ae_effects::bus::{audible, encode_bus, Bank, BusError};
use ae_effects::project::{project, EffectsError, Projected};
use ae_effects::Catalog;
use ae_export::{
    export_edited, export_segment, write_subtitle_files, Bumper, Bumpers, Edits, ExportError,
    ExportReport, ExportRequest, ExportSettings, Framing, Overlay, Segment, Subtitles, Voice,
};
use ae_frame::{Centre, ColourParams, FollowMode, FrameError, Reframe, Zoom};
use ae_media::{H264Encoder, MediaError};
use ae_store::{ProjectStore, StoreError, TranscriptInfo};
use ae_subtitles::{Scene, Template};
use ae_tasks::CancelToken;
use ae_tracks::ducking::DuckRegion;
use ae_tracks::mix::MusicBed;
use ae_tracks::music::MusicClip;
use ae_tracks::overlay::OverlayClip;
use ae_tracks::TracksError;
use ae_transcribe::{
    detect_hardware, model, recommended, Audio, HeardWord, ModelError, ModelStore, TranscribeError,
    TranscribeOptions,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum BatchError {
    #[error("project: {0}")]
    Store(#[from] StoreError),
    #[error("{0}")]
    Media(#[from] MediaError),
    #[error("analysis: {0}")]
    Analysis(#[from] AnalysisError),
    #[error("transcription model: {0}")]
    Model(#[from] ModelError),
    #[error("the model {0} is not in the models folder: import it first")]
    MissingModel(String),
    #[error("transcription: {0}")]
    Transcribe(#[from] TranscribeError),
    #[error("cuts: {0}")]
    Cuts(#[from] CutsError),
    #[error("subtitles: {0}")]
    Captions(#[from] CaptionsError),
    #[error("voice chain: {0}")]
    Chain(#[from] ChainError),
    #[error("voice treatment: {0}")]
    Prepare(#[from] PrepareError),
    #[error("export: {0}")]
    Export(#[from] ExportError),
    #[error("sound effects: {0}")]
    Effects(#[from] EffectsError),
    #[error("sound effects: {0}")]
    Bus(#[from] BusError),
    #[error("music and overlays: {0}")]
    Tracks(#[from] TracksError),
    #[error("framing: {0}")]
    Frame(#[from] FrameError),
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error(
        "the file is cut short or damaged: only {readable_s:.1} s of its {stated_s:.1} s can be read"
    )]
    Truncated { readable_s: f64, stated_s: f64 },
    #[error("the glossary of the project cannot be read: {0}")]
    Glossary(String),
    #[error("interchange file: {0}")]
    Interop(#[from] ae_interop::InteropError),
    #[error("brand kit: {0}")]
    Brand(#[from] ae_brand::BrandError),
    #[error("external sound: {0}")]
    External(#[from] ae_audio::ExternalError),
    #[error("the external sound `{0}` cannot be read: {1}")]
    ExternalMissing(String, std::io::Error),
    #[error("sequence: {0}")]
    SequenceRead(#[from] ae_sequence::SequenceError),
    #[error("sequence: {0}")]
    Sequence(String),
    #[error(
        "the voice activity of {0} is not analysed yet: the music of the sequence cannot go \
         down under its speech"
    )]
    SequenceNotAnalysed(String),
    #[error("cancelled")]
    Cancelled,
}

/// What kind of failure stopped a file, so the interface can explain it in
/// the user's language; the text of the error stays as the detail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Failure {
    /// The file is cut short or damaged.
    Truncated,
    /// The media could not be read.
    Unreadable,
    /// The transcription model is missing or cannot be used.
    Model,
    /// The glossary of the batch project cannot be read.
    Glossary,
    /// The export failed.
    Export,
    /// Reading or writing a file failed (disk full, no permission).
    Disk,
    /// A folder given to the batch could not be read.
    Folder,
    /// Anything else.
    Other,
}

impl BatchError {
    pub fn failure(&self) -> Failure {
        match self {
            Self::Truncated { .. } => Failure::Truncated,
            Self::Media(_) => Failure::Unreadable,
            Self::MissingModel(_) | Self::Model(_) => Failure::Model,
            Self::Glossary(_) => Failure::Glossary,
            Self::Export(_)
            | Self::Bus(_)
            | Self::Tracks(_)
            | Self::Frame(_)
            | Self::External(_)
            | Self::Brand(_)
            | Self::Interop(_)
            | Self::ExternalMissing(..)
            | Self::Sequence(_)
            | Self::SequenceNotAnalysed(_) => Failure::Export,
            Self::Io(_) => Failure::Disk,
            _ => Failure::Other,
        }
    }
}

/// What the edit runs with.
#[derive(Debug, Clone, Copy)]
pub struct Environment<'a> {
    pub ffmpeg: &'a Path,
    pub ffprobe: &'a Path,
    /// The analysis cache, in the local app data.
    pub cache: &'a Path,
    pub models: &'a ModelStore,
    /// The fonts the subtitles may use.
    pub fonts: &'a [Vec<u8>],
    /// Encoders that work on this machine, best first.
    pub encoders: &'a [H264Encoder],
    /// Transcribe on the GPU (the app's build) or on the CPU (the CLI's).
    pub use_gpu: bool,
    /// The sounds the effects may name.
    pub sounds: &'a Catalog,
    /// The `.cube` files the user imported (ADR 0020, item 18).
    pub luts: &'a Path,
}

/// What the edit does to each file; the steps of a recipe.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Steps {
    /// Cut the silences (and, with the transcription, the fillers and the
    /// repeated takes) at this intensity, accepting every suggestion.
    #[serde(default)]
    pub cuts: Option<Intensity>,
    #[serde(default)]
    pub transcribe: bool,
    /// Transcription model; `None` takes the one that suits the machine.
    #[serde(default)]
    pub model: Option<String>,
    /// Turn the subtitles on with this template.
    #[serde(default)]
    pub captions: Option<Template>,
    /// Turn the voice chain on with these settings.
    #[serde(default)]
    pub audio: Option<VoiceChain>,
}

impl Steps {
    /// Whether the steps change anything.
    pub fn is_empty(&self) -> bool {
        self.cuts.is_none() && !self.transcribe && self.captions.is_none() && self.audio.is_none()
    }
}

/// A file once edited.
#[derive(Debug, Clone)]
pub struct Processed {
    /// The asset, with its voice track settled.
    pub asset: MediaAsset,
    /// The analyses that had to run (the others were in the cache).
    pub computed: Vec<&'static str>,
    /// The words heard, when the file was transcribed.
    pub words: Option<Vec<HeardWord>>,
    pub exported: Option<Exported>,
}

/// A validated export.
#[derive(Debug, Clone)]
pub struct Exported {
    pub output: PathBuf,
    pub report: ExportReport,
    /// SRT, VTT and ASS files written next to it, when there are subtitles.
    pub subtitle_files: Vec<PathBuf>,
}

fn check(cancel: &CancelToken) -> Result<(), BatchError> {
    if cancel.is_cancelled() {
        return Err(BatchError::Cancelled);
    }
    Ok(())
}

/// With several audio tracks and no choice made yet, takes as the voice the
/// track with the most speech and records it in the project.
pub fn find_voice(
    store: &ProjectStore,
    asset: MediaAsset,
    env: &Environment<'_>,
    cancel: &CancelToken,
) -> Result<MediaAsset, BatchError> {
    let tracks = u32::try_from(asset.probe.audio.len()).unwrap_or(u32::MAX);
    if asset.voice_choice != VoiceChoice::Pending || tracks < 2 {
        return Ok(asset);
    }
    let original = Path::new(&asset.original_path);
    let sources = Sources {
        ffmpeg: env.ffmpeg,
        original,
        picture: original,
        duration: asset.probe.duration,
    };
    let totals = ae_analysis::speech_per_track(
        env.cache,
        &asset.fast_hash,
        tracks,
        &sources,
        cancel,
        |_| {},
    )?;
    let track = ae_analysis::most_speech(&totals).unwrap_or(0);
    store.set_voice_track(asset.id, track, VoiceChoice::Detected)?;
    Ok(MediaAsset {
        voice_track: track,
        voice_choice: VoiceChoice::Detected,
        ..asset
    })
}

/// Runs the analyses of `asset` that are not in the cache and records all of
/// them in the project. Returns the names of the ones that had to run.
pub fn analyse(
    store: &ProjectStore,
    asset: &MediaAsset,
    env: &Environment<'_>,
    cancel: &CancelToken,
) -> Result<Vec<&'static str>, BatchError> {
    let subject = subject(asset);
    let all = jobs(env.cache, &subject, &Versions::default());
    let pending: Vec<Job> = all.iter().filter(|job| !job.is_cached()).cloned().collect();
    if !pending.is_empty() {
        let original = Path::new(&asset.original_path);
        let sources = Sources {
            ffmpeg: env.ffmpeg,
            original,
            picture: original,
            duration: asset.probe.duration,
        };
        ae_analysis::run(&pending, &subject, &sources, cancel, |_, _| {})?;
    }
    for job in &all {
        store.set_analysis(&job.record(asset.id, AnalysisStatus::Done))?;
    }
    Ok(pending.iter().map(|job| job.kind.as_str()).collect())
}

/// Transcribes `asset` (or finds its transcript in the cache) and puts the
/// words in the project, with the fillers and takes as suggestions. Returns
/// the words.
pub fn transcribe_asset(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    env: &Environment<'_>,
    model_id: Option<&str>,
    cancel: &CancelToken,
) -> Result<Vec<HeardWord>, BatchError> {
    let spec = match model_id {
        Some(id) => model(id)?,
        None => recommended(&detect_hardware())?.model,
    };
    if !env.models.is_installed(spec) {
        return Err(BatchError::MissingModel(spec.id.clone()));
    }
    let (speech, _) = detected(asset, env.cache, &VadParams::default())?;
    // The project's terms, then those of the brand kit of the video.
    let brand = ae_brand::brand_of(&store.operations(Some(asset.id))?)?;
    let glossary = ae_brand::glossary_with(&glossary_of(store)?, brand.as_ref());
    let threads = std::thread::available_parallelism()
        .map_or(4, |count| count.get() / 2)
        .max(1);
    let options = TranscribeOptions {
        language: "pt".into(),
        glossary,
        threads: u16::try_from(threads).unwrap_or(4),
    };
    let job = ae_transcribe::Job {
        audio: Audio {
            ffmpeg: env.ffmpeg,
            media: Path::new(&asset.original_path),
            track: asset.voice_track,
            duration: asset.probe.duration,
        },
        fast_hash: &asset.fast_hash,
        cache_root: env.cache,
        model: spec,
        models: env.models,
        use_gpu: env.use_gpu,
        options: &options,
    };
    let done = job.run(&speech, cancel, |_, _| {})?;
    let words = done.transcript.words;
    let info = TranscriptInfo {
        model: spec.id.clone(),
        language: options.language.clone(),
        cache_key: done.cache_key,
    };
    let stored = words_from(
        asset,
        words
            .iter()
            .map(|word| (word.text.clone(), word.start, word.end, word.confidence)),
    );
    adopt_transcript(store, asset, info, stored, &speech)?;
    Ok(words)
}

/// Every accepted edit of an asset, read from the project at one moment.
#[derive(Debug, Clone)]
pub struct AssetEdits {
    pub cuts: TimeMap,
    pub gains: Vec<(SourceRange, i32)>,
    /// The subtitles, when they are on.
    pub scene: Option<Scene>,
    /// The voice chain, when it is on.
    pub chain: Option<VoiceChain>,
    /// The sound of an external recorder, in place of the camera's.
    pub external: Option<ae_audio::ExternalSound>,
    /// The brand kit applied to the video: its opener and closer.
    pub brand: Option<ae_brand::BrandParams>,
    /// The sound effects, in output time.
    pub effects: Vec<Projected>,
    /// The music on the timeline, in output time.
    pub music: Vec<MusicClip>,
    /// Where the music goes down under the speech, for these cuts.
    pub ducking: Vec<DuckRegion>,
    /// The video overlays on the timeline, from the lowest layer up.
    pub overlays: Vec<OverlayClip>,
    /// The format and the fixed framings, when the video is reframed.
    pub reframe: Option<Reframe>,
    /// The accepted emphasis zooms, in source time.
    pub zooms: Vec<Zoom>,
    /// The colour, when it changes anything.
    pub colour: Option<ColourParams>,
}

/// Reads the edits of `asset`: what an export started now will apply,
/// whatever is edited while it runs. `sounds` gives the length of the
/// sounds the effects name; the voice activity in `cache` places the
/// ducking of the music.
pub fn read_edits(
    store: &ProjectStore,
    asset: &MediaAsset,
    sounds: &Catalog,
    cache: &Path,
) -> Result<AssetEdits, BatchError> {
    read_edits_with(store, asset, sounds, cache, true)
}

/// [`read_edits`], with the ducking of the music of the video placed only
/// when `ducking` is set; without, the music never goes down. The preview
/// of a sequence reads a video whose speech is not analysed yet this way
/// (ADR 0029, item 18).
pub(crate) fn read_edits_with(
    store: &ProjectStore,
    asset: &MediaAsset,
    sounds: &Catalog,
    cache: &Path,
    ducking: bool,
) -> Result<AssetEdits, BatchError> {
    let (cuts, gains) = edits(store, asset)?;
    let scene = ae_captions::captions(store, asset)?.map(|captions| captions.scene());
    let chain = ae_audio::chain_of(store, asset)?;
    let external = ae_audio::external_of(store, asset)?;
    let brand = ae_brand::brand_of(&store.operations(Some(asset.id))?)?;
    let words = store.words(asset.id)?;
    let operations = store.operations(Some(asset.id))?;
    let effects = project(
        &words,
        &operations,
        asset.probe.duration,
        &sounds.durations(),
    )?;
    let music = ae_tracks::music::clips(&operations)?;
    let ducking = if ducking {
        ae_tracks::ducking::for_asset(&operations, asset, &cuts, cache)?
    } else {
        Vec::new()
    };
    let overlays = ae_tracks::overlay::overlays(&operations)?;
    let reframe = ae_frame::reframe::read(&operations)?;
    let zooms = ae_frame::zoom::zooms(&operations)?;
    let colour = ae_frame::colour::read_colour(&operations)?.filter(|colour| !colour.is_neutral());
    Ok(AssetEdits {
        cuts,
        gains,
        scene,
        chain,
        external,
        brand,
        effects,
        music,
        ducking,
        overlays,
        reframe,
        zooms,
        colour,
    })
}

/// Deletes a temporary file when dropped: on success, on error and on
/// cancel alike.
struct Leftover(PathBuf);

impl Drop for Leftover {
    fn drop(&mut self) {
        ae_media::remove_leftover(&self.0);
    }
}

/// The bus of `edits`, music and effects, encoded next to `output`, when
/// anything is heard on it (ADR 0019, item 6).
fn effects_bus(
    edits: &AssetEdits,
    output: &Path,
    env: &Environment<'_>,
    cancel: &CancelToken,
) -> Result<Option<Leftover>, BatchError> {
    let heard = audible(&edits.effects);
    if heard.is_empty() && edits.music.is_empty() {
        return Ok(None);
    }
    let mut music = MusicBed::new(env.ffmpeg, &edits.music, &edits.ducking)?;
    let bank = Bank::load(
        &env.sounds
            .files(heard.iter().map(|effect| effect.sound.as_str())),
    )?;
    let mut name = output.as_os_str().to_os_string();
    name.push(".sfx.flac");
    let bus = Leftover(PathBuf::from(name));
    encode_bus(
        env.ffmpeg,
        &edits.effects,
        &bank,
        edits.cuts.output_duration().0,
        &bus.0,
        cancel,
        |first, window| {
            music
                .add(first, window)
                .map_err(|error| BusError::Bed(error.to_string()))
        },
    )?;
    Ok(Some(bus))
}

/// Exports `asset` with every accepted edit of the project to `output`:
/// cuts, gains, subtitles, voice chain and sound effects. The subtitles also
/// go next to it as SRT, VTT and ASS files.
pub fn export_asset(
    store: &ProjectStore,
    asset: &MediaAsset,
    output: &Path,
    settings: ExportSettings,
    env: &Environment<'_>,
    cancel: &CancelToken,
    on_progress: impl FnMut(f32),
) -> Result<Exported, BatchError> {
    let edits = read_edits(store, asset, env.sounds, env.cache)?;
    export_edits(asset, &edits, output, settings, env, cancel, on_progress)
}

/// Exports `asset` with `edits` to `output`; see [`export_asset`].
/// `on_progress` gets the fraction done, from 0 to 1.
pub fn export_edits(
    asset: &MediaAsset,
    edits: &AssetEdits,
    output: &Path,
    settings: ExportSettings,
    env: &Environment<'_>,
    cancel: &CancelToken,
    on_progress: impl FnMut(f32),
) -> Result<Exported, BatchError> {
    let target = Target {
        output,
        settings,
        segment: None,
    };
    let report = export_to(asset, edits, &target, env, cancel, on_progress)?;
    let input = Path::new(&asset.original_path);
    let subtitle_files = match &edits.scene {
        Some(scene) => write_subtitle_files(input, output, scene, report.width, report.height)?,
        None => Vec::new(),
    };
    Ok(Exported {
        output: output.to_owned(),
        report,
        subtitle_files,
    })
}

/// Exports one clip of a sequence: `edits` already hold the cuts of the
/// clip and its captions and effects in its own time; see
/// [`ae_export::export_segment`].
pub(crate) fn export_segment_of(
    asset: &MediaAsset,
    edits: &AssetEdits,
    target: &Target<'_>,
    env: &Environment<'_>,
    cancel: &CancelToken,
    on_progress: impl FnMut(f32),
) -> Result<ExportReport, BatchError> {
    export_to(asset, edits, target, env, cancel, on_progress)
}

/// Where an export goes, and how.
pub(crate) struct Target<'a> {
    pub(crate) output: &'a Path,
    pub(crate) settings: ExportSettings,
    /// A segment of a sequence, instead of a whole video.
    pub(crate) segment: Option<Segment<'a>>,
}

fn export_to(
    asset: &MediaAsset,
    edits: &AssetEdits,
    target: &Target<'_>,
    env: &Environment<'_>,
    cancel: &CancelToken,
    mut on_progress: impl FnMut(f32),
) -> Result<ExportReport, BatchError> {
    let (output, settings) = (target.output, target.settings);
    let input = Path::new(&asset.original_path);
    // A kit that was deleted, or an opener that is gone, stops here with
    // its name (ADR 0022, item 19).
    if let Some(brand) = &edits.brand {
        ae_brand::check_brand(brand)?;
    }
    // Never over a source: the video, and every music or overlay it plays.
    // The check resolves the folder of the output, so it must exist first.
    if let Some(folder) = output.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let sources = edits
        .music
        .iter()
        .map(|clip| &clip.params.file.path)
        .chain(edits.overlays.iter().map(|clip| &clip.params.file.path))
        .chain(
            edits
                .brand
                .iter()
                .flat_map(|brand| brand.intro.iter().chain(brand.outro.iter()))
                .map(|file| &file.path),
        );
    for source in sources {
        if ae_export::is_same_file(Path::new(source), output)? {
            return Err(ExportError::WouldOverwriteSource.into());
        }
    }
    // The voice chain starts from the voice after the high-pass filter and
    // DeepFilterNet, kept in the cache: a fifth of the work at most. An
    // external recorder goes through the same step, moved onto the source
    // timeline (ADR 0022, item 13), with or without the chain.
    let external = edits.external.as_ref();
    let prepare_share = if edits.chain.is_some() || external.is_some() {
        0.2
    } else {
        0.0
    };
    let prepared = match (&edits.chain, external) {
        (chain, Some(sound)) => {
            if ae_export::is_same_file(&sound.path, output)? {
                return Err(ExportError::WouldOverwriteSource.into());
            }
            let missing =
                |error| BatchError::ExternalMissing(sound.path.display().to_string(), error);
            let hash = ae_store::fast_hash(&sound.path).map_err(missing)?;
            let request = PrepareRequest {
                ffmpeg: env.ffmpeg,
                input: &sound.path,
                audio_stream: sound.stream,
                fast_hash: &hash,
                cache_root: env.cache,
                denoise_db: chain.as_ref().map_or(0, |chain| chain.denoise_db),
                duration: asset.probe.duration,
                offset: sound.offset(),
            };
            Some(prepare_voice(&request, cancel, |done| {
                on_progress(done * prepare_share);
            })?)
        }
        (Some(chain), None) if !asset.probe.audio.is_empty() => {
            let request = PrepareRequest {
                ffmpeg: env.ffmpeg,
                input,
                audio_stream: asset.voice_track,
                fast_hash: &asset.fast_hash,
                cache_root: env.cache,
                denoise_db: chain.denoise_db,
                duration: asset.probe.duration,
                offset: ae_core::time::Micros::ZERO,
            };
            Some(prepare_voice(&request, cancel, |done| {
                on_progress(done * prepare_share);
            })?)
        }
        _ => None,
    };
    check(cancel)?;
    let bus = effects_bus(edits, output, env, cancel)?;
    check(cancel)?;
    let request = ExportRequest {
        ffmpeg: env.ffmpeg,
        ffprobe: env.ffprobe,
        input,
        output,
        info: &asset.probe,
        flags: &asset.flags,
        voice_track: asset.voice_track,
        encoders: env.encoders,
        settings,
    };
    // A missing or changed picture stops the export with its name.
    for clip in &edits.overlays {
        ae_tracks::check(&clip.params.file)?;
    }
    fn bumper(file: &ae_tracks::FileRef) -> Bumper<'_> {
        Bumper {
            path: Path::new(&file.path),
            duration: Micros(file.duration_us),
            has_audio: file.has_audio,
        }
    }
    // A video is read by its own description, as the preview plays it
    // (ADR 0032, item 4); a still picture is RGB already.
    let overlays: Vec<Overlay<'_>> = edits
        .overlays
        .iter()
        .map(|clip| -> Result<Overlay<'_>, BatchError> {
            let path = Path::new(&clip.params.file.path);
            let colour = if clip.params.file.image {
                None
            } else {
                ae_media::probe(env.ffprobe, path)?
                    .video
                    .as_ref()
                    .map(ae_media::file_colour)
            };
            Ok(Overlay {
                path,
                image: clip.params.file.image,
                trim_us: clip.params.trim_us,
                start_us: clip.start_us,
                end_us: clip.end_us,
                x: clip.params.x,
                y: clip.params.y,
                width: clip.params.width,
                opacity: clip.params.opacity,
                colour,
            })
        })
        .collect::<Result<_, _>>()?;
    // Outside the holds the window stays in the middle; following the face
    // needs the model (B8), which no build has yet.
    let middle = |_: Micros| {
        let (width, height) = asset
            .probe
            .video
            .as_ref()
            .map_or((0, 0), |video| video.display_size());
        Centre {
            x: f64::from(width) / 2.0,
            y: f64::from(height) / 2.0,
        }
    };
    if let Some(reframe) = &edits.reframe {
        if reframe.mode == FollowMode::Face {
            return Err(FrameError::FacesUnavailable.into());
        }
    }
    // The colour as one table in the cache, read from the LUT folder.
    let grid = match &edits.colour {
        Some(colour) => {
            let lut = match &colour.lut {
                Some(lut) => Some(ae_frame::colour::load_lut(env.luts, lut)?),
                None => None,
            };
            Some(ae_frame::colour::grid_file(
                &env.cache.join("colour"),
                colour,
                lut.as_ref(),
            )?)
        }
        None => None,
    };
    let export = Edits {
        cuts: &edits.cuts,
        gains: &edits.gains,
        subtitles: edits.scene.as_ref().map(|scene| Subtitles {
            scene,
            fonts: env.fonts,
        }),
        // Without the chain, the external sound plays as it is.
        sound: prepared
            .as_deref()
            .filter(|_| external.is_some() && edits.chain.is_none()),
        voice: edits
            .chain
            .as_ref()
            .zip(prepared.as_deref())
            .map(|(chain, prepared)| Voice { chain, prepared }),
        effects: bus.as_ref().map(|bus| bus.0.as_path()),
        overlays: &overlays,
        bumpers: Bumpers {
            intro: edits
                .brand
                .as_ref()
                .and_then(|brand| brand.intro.as_ref())
                .map(bumper),
            outro: edits
                .brand
                .as_ref()
                .and_then(|brand| brand.outro.as_ref())
                .map(bumper),
        },
        framing: (edits.reframe.is_some() || !edits.zooms.is_empty() || grid.is_some()).then(
            || Framing {
                reframe: edits.reframe.as_ref(),
                zooms: &edits.zooms,
                follow: &middle,
                colour: grid.as_deref(),
            },
        ),
    };
    let progress = |done: f32| on_progress(prepare_share + done * (1.0 - prepare_share));
    let report = match &target.segment {
        Some(segment) => export_segment(&request, &export, segment, cancel, progress)?,
        None => export_edited(&request, &export, cancel, progress)?,
    };
    Ok(report)
}

/// Writes the subtitles of `asset` alone as ProRes 4444 with alpha
/// (ADR 0022, items 7 to 9), at the size, rate and frame count of its
/// export with `settings`, framing included.
pub fn export_caption_video_of(
    asset: &MediaAsset,
    edits: &AssetEdits,
    output: &Path,
    settings: ExportSettings,
    env: &Environment<'_>,
    cancel: &CancelToken,
    on_progress: impl FnMut(f32),
) -> Result<ae_export::CaptionVideoReport, BatchError> {
    let scene = edits.scene.as_ref().ok_or(ExportError::NoCaptions)?;
    let input = Path::new(&asset.original_path);
    let request = ExportRequest {
        ffmpeg: env.ffmpeg,
        ffprobe: env.ffprobe,
        input,
        output,
        info: &asset.probe,
        flags: &asset.flags,
        voice_track: asset.voice_track,
        encoders: env.encoders,
        settings,
    };
    let middle = |_: Micros| Centre { x: 0.0, y: 0.0 };
    let export = Edits {
        cuts: &edits.cuts,
        gains: &[],
        subtitles: Some(Subtitles {
            scene,
            fonts: env.fonts,
        }),
        sound: None,
        voice: None,
        effects: None,
        overlays: &[],
        bumpers: Bumpers::default(),
        // Only the size and the rate of the framed export matter here.
        framing: (edits.reframe.is_some() || !edits.zooms.is_empty()).then(|| Framing {
            reframe: edits.reframe.as_ref(),
            zooms: &edits.zooms,
            follow: &middle,
            colour: None,
        }),
    };
    Ok(ae_export::export_caption_video(
        &request,
        &export,
        cancel,
        on_progress,
    )?)
}

/// Runs `steps` on `asset`, then exports it to `export` when given (the
/// output file and its settings).
pub fn process_asset(
    store: &mut ProjectStore,
    asset: MediaAsset,
    steps: &Steps,
    export: Option<(&Path, ExportSettings)>,
    env: &Environment<'_>,
    cancel: &CancelToken,
) -> Result<Processed, BatchError> {
    let asset = find_voice(store, asset, env, cancel)?;
    check(cancel)?;
    let computed = analyse(store, &asset, env, cancel)?;
    check(cancel)?;
    let words = if steps.transcribe {
        Some(transcribe_asset(
            store,
            &asset,
            env,
            steps.model.as_deref(),
            cancel,
        )?)
    } else {
        None
    };
    check(cancel)?;
    if let Some(intensity) = steps.cuts {
        suggest_cuts(store, &asset, env.cache, &CutParams::preset(intensity))?;
        // Without interaction there is nobody to review, so every
        // suggestion is accepted, those of the fillers and the takes too.
        accept_all(store, &asset)?;
    }
    if let Some(template) = &steps.captions {
        ae_captions::set_template(store, &asset, template.clone())?;
    }
    if let Some(chain) = &steps.audio {
        ae_audio::set_chain(store, &asset, chain)?;
    }
    let exported = match export {
        Some((output, settings)) => Some(export_asset(
            store,
            &asset,
            output,
            settings,
            env,
            cancel,
            |_| {},
        )?),
        None => None,
    };
    Ok(Processed {
        asset,
        computed,
        words,
        exported,
    })
}

/// The glossary of the project. One that cannot be read stops the file: a
/// transcription without it would quietly miss the user's terms.
fn glossary_of(store: &ProjectStore) -> Result<Vec<String>, BatchError> {
    match store.setting("glossary")? {
        None => Ok(Vec::new()),
        Some(value) => {
            serde_json::from_value(value).map_err(|error| BatchError::Glossary(error.to_string()))
        }
    }
}

#[cfg(test)]
mod glossary_tests {
    use super::*;

    #[test]
    fn a_glossary_that_cannot_be_read_stops_the_file() {
        let dir = std::env::temp_dir().join(format!("ae-batch-glossário-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = ProjectStore::create(&dir.join("lote.autoedit"), "lote", "test").unwrap();
        assert!(glossary_of(&store).unwrap().is_empty());
        store
            .set_setting("glossary", &serde_json::json!(["Ceuma", "ParecerEdit"]))
            .unwrap();
        assert_eq!(glossary_of(&store).unwrap(), ["Ceuma", "ParecerEdit"]);
        store
            .set_setting("glossary", &serde_json::json!({"not": "a list"}))
            .unwrap();
        let error = glossary_of(&store).unwrap_err();
        assert!(matches!(error, BatchError::Glossary(_)));
        assert_eq!(error.failure(), Failure::Glossary);
        drop(store);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
