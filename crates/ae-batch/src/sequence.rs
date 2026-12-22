//! Export of the sequence of several videos (ADR 0025, items 11, 14 to 17):
//! one segment per clip, each through the pipeline of its own video at the
//! format of the sequence, joined by copy without a second encode of the
//! picture; the sound of the segments joined, finished once over the whole
//! sequence, and the opener and the closer of the first clip's video once.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use ae_audio::chain::{finishing_filters_stereo, MAX_TRUE_PEAK_DBTP};
use ae_audio::loudness::{integrated_lufs, measure_graph, MEASURE_FILTERS};
use ae_core::media::{MediaFlags, MediaInfo, VideoStream};
use ae_core::ops::SourceRange;
use ae_core::project::MediaAsset;
use ae_core::sequence::MAX_TRANSITION;
use ae_core::time::{FrameRate, Micros, Rational};
use ae_export::{
    normalised_gain, sequence_slice_graph, slice_alpha, validate_export, ExpectedLoudness,
    ExpectedOutput, ExportError, ExportPreset, ExportReport, ExportSettings, Segment, SegmentTap,
    SequenceSlice, UpscaleReport,
};
use ae_media::{
    encode_h264_mp4, fit_filter, plan_frame, run_ffprobe, segment_marks, write_atomically,
    EncodeSpec, Frame, GraphArgs, H264Encoder, PictureInput, RunningFfmpeg, TranscodePlan,
};
use ae_store::ProjectStore;
use ae_subtitles::Scene;
use ae_tasks::CancelToken;
use serde::{Deserialize, Serialize};

use ae_effects::bus::{encode_bus, Bank, BusError};
use ae_effects::suggest::speech_in_output;
use ae_tracks::ducking::DuckingParams;
use ae_tracks::mix::MusicBed;
use ae_tracks::music::MusicClip;
use ae_tracks::sequence_overlay::SequenceOverlay;

use crate::pipeline::{
    export_segment_of, read_edits, read_edits_with, AssetEdits, BatchError, Environment, Target,
};

/// Key of the format of the sequence in the `setting` table (ADR 0025,
/// item 11).
pub const FORMAT_KEY: &str = "sequence.format";

/// Loudness of the sequence when the video of its first clip has no voice
/// chain (ADR 0025, clarification of item 14).
pub const DEFAULT_TARGET_LUFS: f64 = -16.0;

const SAMPLE_RATE: i128 = 48_000;

/// Width, height and frame rate of the sequence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SequenceFormat {
    pub width: u32,
    pub height: u32,
    /// Frames per second, as numerator and denominator.
    pub frame_rate: (i64, i64),
}

impl SequenceFormat {
    /// The rate of the sequence, `None` for a rate that is not one.
    pub fn rate(self) -> Option<Rational> {
        Rational::new(self.frame_rate.0, self.frame_rate.1).ok()
    }

    /// The format of a video: its picture as shown (the rotation applied),
    /// at its rate made constant.
    pub fn of(asset: &MediaAsset) -> Option<Self> {
        let plan = plan_frame(&asset.probe, &asset.flags, Frame::MaxHeight(u32::MAX), None)?;
        Some(Self {
            width: plan.width,
            height: plan.height,
            frame_rate: (plan.frame_rate.num(), plan.frame_rate.den()),
        })
    }

    /// Even sides, as 4:2:0 picture and H.264 need them.
    fn is_valid(self) -> bool {
        self.width % 2 == 0
            && self.height % 2 == 0
            && self.width >= 2
            && self.height >= 2
            && self.width <= 8192
            && self.height <= 8192
            && self
                .rate()
                .is_some_and(|rate| rate.num() > 0 && rate.num() <= 240 * rate.den())
    }
}

/// The format of the sequence: the one chosen in the project settings, or
/// that of the video of the first clip. `None` without clips.
pub fn sequence_format(
    store: &ProjectStore,
    first: Option<&MediaAsset>,
) -> Result<Option<SequenceFormat>, BatchError> {
    // `null` is the format forgotten: it follows the first clip again.
    if let Some(value) = store.setting(FORMAT_KEY)?.filter(|value| !value.is_null()) {
        let format: SequenceFormat = serde_json::from_value(value)
            .map_err(|error| BatchError::Sequence(format!("the stored format: {error}")))?;
        if format.is_valid() {
            return Ok(Some(format));
        }
    }
    Ok(first.and_then(SequenceFormat::of))
}

/// Stores the format of the sequence, or forgets it (`None`) so it follows
/// the first clip again. Not undone by the undo, like the other settings.
pub fn set_sequence_format(
    store: &ProjectStore,
    format: Option<SequenceFormat>,
) -> Result<(), BatchError> {
    match format {
        Some(format) if !format.is_valid() => Err(BatchError::Sequence(format!(
            "{}x{} at {}/{} fps is not a format a sequence can have",
            format.width, format.height, format.frame_rate.0, format.frame_rate.1
        ))),
        Some(format) => Ok(store.set_setting(
            FORMAT_KEY,
            &serde_json::to_value(format)
                .map_err(|error| BatchError::Sequence(error.to_string()))?,
        )?),
        None => Ok(store.set_setting(FORMAT_KEY, &serde_json::Value::Null)?),
    }
}

/// The size of the export: what `settings` would make of a picture of the
/// format (the height limit of the preset, or the size of the Vertical one).
fn output_size(
    format: SequenceFormat,
    settings: &ExportSettings,
    rate: Rational,
) -> Option<(u32, u32)> {
    let info = MediaInfo {
        container: "sequence".into(),
        duration: Micros::from_secs(1),
        start_time: Micros::ZERO,
        size_bytes: 0,
        video: Some(VideoStream {
            index: 0,
            codec: "h264".into(),
            width: format.width,
            height: format.height,
            pix_fmt: None,
            frame_rate: Some(rate),
            avg_frame_rate: Some(rate),
            color_transfer: None,
            color_primaries: None,
            color_space: None,
            color_range: None,
            rotation: 0,
            dolby_vision: false,
            duration: None,
        }),
        audio: Vec::new(),
    };
    plan_frame(
        &info,
        &MediaFlags::default(),
        settings.preset.frame(),
        Some(rate),
    )
    .map(|plan| (plan.width, plan.height))
}

/// The edits of one clip: the cuts of its video plus what lies outside
/// `[entry, exit)`, and what the video keeps in output time (captions,
/// effects, music with where it goes down, overlays) moved to the time of
/// the clip and kept to it (ADR 0029, item 8). The brand of the video
/// stays out: the sequence takes the opener and the closer of its first
/// clip only (ADR 0025, item 13).
pub fn clip_edits(mut edits: AssetEdits, clip: SourceRange) -> AssetEdits {
    // The output time of the video where the clip starts: removing [0,
    // entry) removes exactly this much before every instant of the clip.
    let offset = edits.cuts.to_output_clamped(clip.start).0;
    let map = edits.cuts.within(clip);
    let length = map.output_duration().0;
    edits.scene = edits
        .scene
        .map(|scene| shifted_scene(scene, offset, length));
    edits.effects = edits
        .effects
        .into_iter()
        .filter_map(|mut effect| {
            effect.start_us -= offset;
            if effect.start_us < 0 {
                effect.trim_start_us -= effect.start_us;
                effect.length_us += effect.start_us;
                effect.start_us = 0;
            }
            effect.length_us = effect.length_us.min(length - effect.start_us);
            (effect.length_us > 0 && effect.start_us < length).then_some(effect)
        })
        .collect();
    edits.cuts = map;
    edits.music = edits
        .music
        .into_iter()
        .filter_map(|mut piece| {
            let (start, end, trim) = kept_to_clip(piece.start_us, piece.end_us, offset, length)?;
            piece.start_us = start;
            piece.end_us = end;
            piece.params.trim_us += trim;
            Some(piece)
        })
        .collect();
    edits.overlays = edits
        .overlays
        .into_iter()
        .filter_map(|mut overlay| {
            let (start, end, trim) =
                kept_to_clip(overlay.start_us, overlay.end_us, offset, length)?;
            overlay.start_us = start;
            overlay.end_us = end;
            // A still picture has no time of its own to skip.
            if !overlay.params.file.image {
                overlay.params.trim_us += trim;
            }
            Some(overlay)
        })
        .collect();
    edits.ducking = edits
        .ducking
        .into_iter()
        .filter(|region| region.release_end > offset && region.attack_start < offset + length)
        .map(|mut region| {
            region.attack_start -= offset;
            region.speech_start -= offset;
            region.speech_end -= offset;
            region.release_end -= offset;
            region
        })
        .collect();
    edits.brand = None;
    edits
}

/// A piece at `[start, end)` of the output of its video, moved back by
/// `offset` and kept to `[0, length)`: its new place and how much of its
/// start was cut off, or `None` when nothing of it is left.
fn kept_to_clip(start: i64, end: i64, offset: i64, length: i64) -> Option<(i64, i64, i64)> {
    let (start, end) = (start - offset, (end - offset).min(length));
    let cut = (-start).max(0);
    let start = start.max(0);
    (end > start).then_some((start, end, cut))
}

/// The captions of `scene` moved back by `offset` and kept to `[0, length)`.
fn shifted_scene(mut scene: Scene, offset: i64, length: i64) -> Scene {
    let clamp = |time: i64| (time - offset).clamp(0, length);
    scene
        .captions
        .retain(|caption| caption.end_us > offset && caption.start_us < offset + length);
    for caption in &mut scene.captions {
        caption.start_us = clamp(caption.start_us);
        caption.end_us = clamp(caption.end_us);
        for word in caption.lines.iter_mut().flatten() {
            word.start_us = clamp(word.start_us);
            word.end_us = clamp(word.end_us);
        }
    }
    scene
        .captions
        .retain(|caption| caption.end_us > caption.start_us);
    scene
}

/// What [`export_sequence`] wrote.
#[derive(Debug, Clone, PartialEq)]
pub struct SequenceExported {
    pub output: PathBuf,
    pub report: ExportReport,
    /// Segments joined, the opener and the closer included.
    pub segments: usize,
    /// The windows of the transitions: the only frames encoded twice, once
    /// without loss and once in the window (ADR 0030, item 16).
    pub windows: usize,
    pub window_frames: i64,
    /// The frames of the clips out of the windows, each encoded once.
    pub main_frames: i64,
}

/// A folder of the cache removed when dropped: on success, on error and on
/// cancel alike (ADR 0025, clarification of item 14).
struct WorkFolder(PathBuf);

impl WorkFolder {
    fn new(cache: &Path) -> std::io::Result<Self> {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos());
        let path = cache
            .join("sequence-export")
            .join(format!("{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&path)?;
        Ok(Self(path))
    }
}

impl Drop for WorkFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn check(cancel: &CancelToken) -> Result<(), BatchError> {
    if cancel.is_cancelled() {
        Err(BatchError::Cancelled)
    } else {
        Ok(())
    }
}

/// One piece of the joined file: its picture, its sound and its frames.
struct Piece {
    video: PathBuf,
    sound: Option<PathBuf>,
    frames: i64,
    /// The opener or the closer: keeps its own level.
    bumper: bool,
    /// For the part of a clip next to a transition: the sample of `sound`
    /// where the clip starts and the frame of the clip the piece starts on.
    /// The sound of the piece is read from there (ADR 0030, item 8);
    /// `None` reads it from the start of the file.
    sound_at: Option<(i128, i64)>,
}

/// The sample of the sound of a clip where a piece of it starts: the clip
/// starts at sample `first` of its file, and the piece at frame `frame` of
/// the clip, at frame `at` of the program. Counted by [`samples_through`]
/// from the start of the program, as the borders of the pieces are, so two
/// pieces of one clip meet on the same sample.
fn sound_start(first: i128, frame: i64, at: i64, rate: Rational) -> i128 {
    first + samples_through(at, rate) - samples_through(at - frame, rate)
}

/// Frames of a length at `rate`, rounded to the nearest.
fn frames_in(duration: Micros, rate: Rational) -> i64 {
    let (num, den) = (i128::from(rate.num()), i128::from(rate.den()));
    let frames = (i128::from(duration.0) * num + den * 500_000) / (den * 1_000_000);
    i64::try_from(frames).unwrap_or(i64::MAX).max(1)
}

/// Length of `frames` at `rate`.
fn frames_to_micros(frames: i64, rate: Rational) -> Micros {
    let micros = i128::from(frames) * i128::from(rate.den()) * 1_000_000 / i128::from(rate.num());
    Micros(i64::try_from(micros).unwrap_or(i64::MAX))
}

/// Samples at 48 kHz up to the end of frame `frames`: the borders of the
/// sound of every piece, from the start, so the rounding never adds up.
fn samples_through(frames: i64, rate: Rational) -> i128 {
    let (num, den) = (i128::from(rate.num()), i128::from(rate.den()));
    (i128::from(frames) * SAMPLE_RATE * den + num / 2) / num
}

/// Everything the export of the sequence applies, read from the project at
/// one moment: what is edited while the export runs does not change it.
#[derive(Debug, Clone)]
pub struct SequenceEdits {
    /// Each clip: its video and the edits of the clip.
    pub clips: Vec<(MediaAsset, AssetEdits)>,
    /// Every video of the project: none may be overwritten.
    pub sources: Vec<PathBuf>,
    pub format: SequenceFormat,
    /// Loudness of the whole sequence, in LUFS.
    pub target_lufs: f64,
    /// The brand of the video of the first clip: its opener and closer.
    pub brand: Option<ae_brand::BrandParams>,
    /// The music of the sequence, in sequence time (ADR 0025, item 18).
    pub music: Vec<MusicClip>,
    /// The regions where it goes down follow these settings.
    pub ducking: DuckingParams,
    /// And these adjustments of single regions (ADR 0029, item 17).
    pub adjustments: Vec<ae_tracks::ducking::SequenceAdjustment>,
    /// The speech of each clip, in the time of the clip (its cuts closed,
    /// from its entry), aligned with `clips`; empty when no music goes
    /// down under it.
    pub speech: Vec<Vec<(i64, i64)>>,
    /// The transition into each clip from the clip before it, aligned with
    /// `clips`; never on the first (ADR 0030, item 1).
    pub entries: Vec<Option<ae_core::sequence::Transition>>,
    /// What the export reads around each clip to give it handles, aligned
    /// with `clips`; empty when the sequence has no transition.
    pub around: Vec<Around>,
    /// The overlays of the sequence, in sequence time, from the lowest
    /// layer up (ADR 0031).
    pub overlays: Vec<SequenceOverlay>,
}

/// The video of a clip around it, for the handles of its transitions (ADR
/// 0030, items 6 to 8).
#[derive(Debug, Clone)]
pub struct Around {
    /// The edits of the whole video, before they are held to the clip.
    pub edits: AssetEdits,
    /// The stretch of the video the clip shows.
    pub source: SourceRange,
    /// The speech of the video up to [`MAX_TRANSITION`] before and after
    /// the clip, in the output time of the clip: negative before it.
    pub speech: Vec<(i64, i64)>,
}

impl SequenceEdits {
    /// Every file of the user the export reads: the videos, the music of
    /// the sequence, the opener and the closer, and the sound of an external
    /// recorder of any clip. The export never writes over one of them
    /// (invariant 1), as the export of one video checks them.
    pub fn inputs(&self) -> impl Iterator<Item = &Path> {
        let music = self
            .music
            .iter()
            .map(|clip| Path::new(&clip.params.file.path));
        let bumpers = self
            .brand
            .iter()
            .flat_map(|brand| brand.intro.iter().chain(brand.outro.iter()))
            .map(|file| Path::new(&file.path));
        let recorders = self
            .clips
            .iter()
            .filter_map(|(_, clip)| clip.external.as_ref())
            .map(|sound| sound.path.as_path());
        // The music and the overlays each clip keeps (ADR 0029, item 8).
        let tracks = self.clips.iter().flat_map(|(_, clip)| {
            clip.music
                .iter()
                .map(|piece| Path::new(&piece.params.file.path))
                .chain(
                    clip.overlays
                        .iter()
                        .map(|overlay| Path::new(&overlay.params.file.path)),
                )
        });
        // The pictures of the overlays of the sequence (ADR 0031, item 13).
        let pictures = self
            .overlays
            .iter()
            .filter_map(|overlay| overlay.params.file.as_ref())
            .map(|file| Path::new(&file.path));
        self.sources
            .iter()
            .map(PathBuf::as_path)
            .chain(music)
            .chain(bumpers)
            .chain(recorders)
            .chain(tracks)
            .chain(pictures)
    }
}

/// Exports the sequence of the project to `output`.
pub fn export_sequence(
    store: &ProjectStore,
    output: &Path,
    settings: ExportSettings,
    env: &Environment<'_>,
    cancel: &CancelToken,
    on_progress: impl FnMut(f32),
) -> Result<SequenceExported, BatchError> {
    let edits = read_sequence_edits(store, env.sounds, env.cache)?;
    export_sequence_edits(&edits, output, settings, env, cancel, on_progress)
}

/// Reads the sequence of the project and the edits of each clip.
pub fn read_sequence_edits(
    store: &ProjectStore,
    sounds: &ae_effects::Catalog,
    cache: &Path,
) -> Result<SequenceEdits, BatchError> {
    read_sequence(store, sounds, cache, true).map(|(edits, _, _)| edits)
}

/// What the preview of the sequence plays: for each clip, the same edits
/// the export gives its segment ([`clip_edits`]), and the music of the
/// sequence with where it goes down, in the time of the export (ADR 0027,
/// items 1 and 9a).
#[derive(Debug, Clone)]
pub struct SequencePreview {
    pub format: SequenceFormat,
    /// The size of the export with the preset asked for: what the picture
    /// of every clip is fitted into.
    pub size: (u32, u32),
    /// The rate of the sequence: the frames of every clip are on its grid.
    pub rate: FrameRate,
    pub clips: Vec<ClipPreview>,
    /// The music of the sequence, in the time of the export: each piece
    /// moved with the clip it falls in, as the export moves it.
    pub music: Vec<MusicClip>,
    pub ducking: DuckingParams,
    /// Where the music goes down under the speech of the clips, in the time
    /// of the export.
    pub regions: Vec<ae_tracks::ducking::DuckRegion>,
    /// The video each region's speech starts on, aligned with `regions`
    /// (ADR 0029, item 9).
    pub region_assets: Vec<Option<ae_core::project::AssetId>>,
    /// The videos whose speech is not analysed yet: under their clips the
    /// music does not go down, and the export refuses (ADR 0027, item 2).
    pub not_analysed: Vec<String>,
    /// The overlays of the sequence in the time of the export, as the
    /// export moves them (ADR 0031, item 14).
    pub overlays: Vec<SequenceOverlay>,
}

impl SequencePreview {
    /// The instant `at` of the export on the timeline of the sequence: moved
    /// back as the clip it falls in was moved (ADR 0029, item 9).
    pub fn to_timeline(&self, at: i64) -> i64 {
        let index = self
            .clips
            .partition_point(|clip| clip.export_at_us <= at)
            .saturating_sub(1);
        self.clips
            .get(index)
            .map_or(at, |clip| at - clip.export_at_us + clip.start_us)
    }
}

/// One clip of [`SequencePreview`].
#[derive(Debug, Clone)]
pub struct ClipPreview {
    /// The operation of the clip, from the same reading as its edits.
    pub clip_id: ae_core::ops::OpId,
    /// Its entry and exit in the time of its video.
    pub source: SourceRange,
    pub asset: MediaAsset,
    /// Where the clip starts, in sequence time.
    pub start_us: i64,
    /// Where the export starts its segment: the frames of the clips before
    /// it, at the rate of the sequence. The music and its ducking follow
    /// this clock (ADR 0027, item 9a).
    pub export_at_us: i64,
    /// The edits of the clip, as the export reads them.
    pub edits: AssetEdits,
    /// The frames the clip keeps, at the rate of the sequence.
    pub kept_frames: Vec<ae_core::timemap::FrameSpan>,
    /// The transition into the clip, in frames of the sequence, as the
    /// export makes it (ADR 0030, item 11).
    pub entry: Option<Window>,
}

/// Reads what the preview of the sequence plays with `preset`; see
/// [`SequencePreview`]. Unlike the export, a video not analysed yet is no
/// error: its clips just have no speech for the music to go down under.
pub fn sequence_preview(
    store: &ProjectStore,
    sounds: &ae_effects::Catalog,
    cache: &Path,
    preset: ExportPreset,
) -> Result<SequencePreview, BatchError> {
    let (edits, placed, not_analysed) = read_sequence(store, sounds, cache, false)?;
    let ratio = edits.format.rate().ok_or(ExportError::InvalidFrameRate)?;
    let rate = FrameRate::try_from(ratio).map_err(|_| ExportError::InvalidFrameRate)?;
    let settings = ExportSettings {
        preset,
        ..ExportSettings::default()
    };
    let size = output_size(edits.format, &settings, ratio).ok_or(ExportError::InvalidFrameRate)?;
    // The music and its ducking in the time of the program, the clock that
    // wins (ADR 0027, item 9a): the same reading as the export.
    let program = program(&edits, rate);
    let mut export_at = program.starts.iter();
    let mut windows = program.windows.iter();
    let mut last = 0;
    let clips = edits
        .clips
        .into_iter()
        .zip(placed)
        .zip(&program.frames)
        .map(|(((asset, edits), (clip_id, source, start_us)), &frames)| {
            // A clip with no frame starts and ends where the next starts.
            let export_at_us = export_at.next().copied().flatten().unwrap_or(last);
            last = export_at_us + frames_to_micros(frames, ratio).0;
            ClipPreview {
                entry: windows.next().copied().flatten(),
                kept_frames: edits.cuts.kept_frames(rate),
                clip_id,
                source,
                asset,
                start_us,
                export_at_us,
                edits,
            }
        })
        .collect();
    Ok(SequencePreview {
        format: edits.format,
        size,
        rate,
        clips,
        music: program.music,
        ducking: edits.ducking,
        regions: program.regions,
        region_assets: program.region_assets,
        not_analysed,
        overlays: program.overlays,
    })
}

/// The edits of a sequence, the operation of each clip with where it
/// starts in sequence time, and the videos whose speech is not analysed.
type ReadSequence = (SequenceEdits, Vec<Placed>, Vec<String>);

/// A clip as [`read_sequence`] reads it: its operation, its stretch of the
/// video and where it starts in sequence time.
type Placed = (ae_core::ops::OpId, SourceRange, i64);

/// The reading shared by the export and the preview. With `strict`, a video
/// whose speech the music needs and is not analysed is an error; without,
/// its name is returned and its clips have no speech. Also returns the
/// operation of each clip and where it starts, in sequence time, in the
/// order of the clips.
fn read_sequence(
    store: &ProjectStore,
    sounds: &ae_effects::Catalog,
    cache: &Path,
    strict: bool,
) -> Result<ReadSequence, BatchError> {
    let sequence = ae_sequence::Sequence::read(store)?;
    if sequence.clips.is_empty() {
        return Err(BatchError::Sequence("the project has no sequence".into()));
    }
    let assets = store.assets()?;
    let asset_of = |id| {
        assets
            .iter()
            .find(|asset| asset.id == id)
            .ok_or_else(|| BatchError::Sequence(format!("a clip names the missing video {id:?}")))
    };
    let first = asset_of(sequence.clips[0].asset_id)?;
    let format = sequence_format(store, Some(first))?
        .ok_or_else(|| BatchError::Sequence("the first clip has no picture".into()))?;
    let target_lufs = match ae_audio::chain_of(store, first)? {
        Some(chain) => chain.target_lufs(),
        None => DEFAULT_TARGET_LUFS,
    };
    let brand = ae_brand::brand_of(&store.operations(Some(first.id))?)?;
    let operations = ae_tracks::sequence_operations(store)?;
    let music = ae_tracks::music::clips(&operations)?;
    let ducking = ae_tracks::ducking::settings(&operations)?;
    let adjustments = ae_tracks::ducking::sequence_adjustments(&operations)?;
    let overlays = ae_tracks::sequence_overlay::sequence_overlays(&operations)?;
    // The speech is read only when some music goes down under it.
    let needs_speech = ducking.enabled && music.iter().any(|clip| clip.params.ducked);
    let mut clips = Vec::new();
    let mut speech = Vec::new();
    let mut not_analysed: Vec<String> = Vec::new();
    let mut placed = Vec::new();
    let mut entries = Vec::new();
    let mut around = Vec::new();
    let transitions = sequence
        .clips
        .iter()
        .skip(1)
        .any(|clip| clip.entry.is_some());
    for (clip, place) in sequence.clips.iter().zip(sequence.map.clips()) {
        entries.push(clip.entry.filter(|_| !placed.is_empty()));
        // The map places the same clips, in the same order.
        if place.clip.id != clip.id {
            return Err(BatchError::Sequence(format!(
                "the clip {:?} is not where the sequence places it",
                clip.id
            )));
        }
        placed.push((clip.id, clip.source, place.start.0));
        let asset = asset_of(clip.asset_id)?;
        // The music of the video goes down under its own speech; in the
        // preview, a video not analysed yet just plays it at its level
        // (ADR 0029, item 18).
        let read = match read_edits(store, asset, sounds, cache) {
            Err(BatchError::Tracks(ae_tracks::TracksError::NotAnalysed)) if !strict => {
                let name = file_name(&asset.original_path);
                if !not_analysed.contains(&name) {
                    not_analysed.push(name);
                }
                read_edits_with(store, asset, sounds, cache, false)?
            }
            Err(BatchError::Tracks(ae_tracks::TracksError::NotAnalysed)) => {
                return Err(BatchError::SequenceNotAnalysed(file_name(
                    &asset.original_path,
                )));
            }
            other => other?,
        };
        let whole = transitions.then(|| read.clone());
        let edits = clip_edits(read, clip.source);
        let mut source_speech = Vec::new();
        speech.push(if needs_speech {
            match ae_tracks::ducking::speech_of(asset, cache) {
                Ok(source) => {
                    let inside = speech_in_output(&edits.cuts, &source);
                    source_speech = source;
                    inside
                }
                Err(ae_tracks::TracksError::NotAnalysed) => {
                    let name = file_name(&asset.original_path);
                    if strict {
                        return Err(BatchError::SequenceNotAnalysed(name));
                    }
                    if !not_analysed.contains(&name) {
                        not_analysed.push(name);
                    }
                    Vec::new()
                }
                Err(other) => return Err(other.into()),
            }
        } else {
            Vec::new()
        });
        if let Some(whole) = whole {
            let speech = speech_around(&whole.cuts, clip.source, &source_speech);
            around.push(Around {
                edits: whole,
                source: clip.source,
                speech,
            });
        }
        clips.push((asset.clone(), edits));
    }
    if placed.len() != sequence.clips.len() {
        return Err(BatchError::Sequence(
            "the sequence places fewer clips than it has".into(),
        ));
    }
    let edits = SequenceEdits {
        clips,
        sources: assets
            .iter()
            .map(|asset| PathBuf::from(&asset.original_path))
            .collect(),
        format,
        target_lufs,
        brand,
        music,
        ducking,
        adjustments,
        speech,
        entries,
        around,
        overlays,
    };
    Ok((edits, placed, not_analysed))
}

/// The speech of a video up to [`MAX_TRANSITION`] of its edited time before
/// and after the clip `clip`, in the output time of the clip (ADR 0030,
/// item 7).
fn speech_around(
    cuts: &ae_core::timemap::TimeMap,
    clip: SourceRange,
    speech: &[SourceRange],
) -> Vec<(i64, i64)> {
    let at = cuts.to_output_clamped(clip.start);
    let from = Micros((at.0 - MAX_TRANSITION.0).max(0));
    let until = Micros(
        (cuts.to_output_clamped(clip.end).0 + MAX_TRANSITION.0).min(cuts.output_duration().0),
    );
    let (Some(start), Some(end)) = (cuts.to_source(from), source_end(cuts, until)) else {
        return Vec::new();
    };
    speech_in_output(&cuts.within(SourceRange::new(start, end)), speech)
        .into_iter()
        .map(|(start, end)| (start - (at.0 - from.0), end - (at.0 - from.0)))
        .collect()
}

/// The source instant where an output stretch that ends at `output` ends:
/// the end of the frame of source before it.
fn source_end(cuts: &ae_core::timemap::TimeMap, output: Micros) -> Option<Micros> {
    if output.0 <= 0 {
        return None;
    }
    cuts.to_source(Micros(output.0 - 1))
        .map(|source| Micros(source.0 + 1))
}

/// The name of the file of `path`, as messages show it.
fn file_name(path: &str) -> String {
    Path::new(path).file_name().map_or_else(
        || path.to_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// Exports `edits` to `output`; see [`export_sequence`].
pub fn export_sequence_edits(
    edits: &SequenceEdits,
    output: &Path,
    settings: ExportSettings,
    env: &Environment<'_>,
    cancel: &CancelToken,
    on_progress: impl FnMut(f32),
) -> Result<SequenceExported, BatchError> {
    export_sequence_edits_with(
        edits,
        output,
        settings,
        env,
        cancel,
        on_progress,
        SliceRule::Program,
    )
}

/// How the export times the fades of the overlays of the sequence in each
/// piece. Only the test of S17-A1 asks for anything but `Program`, as the
/// control of the rule of the seams (ADR 0031, item 22).
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SliceRule {
    /// The fades in the time of the program: the same value of the formula
    /// on both sides of a seam.
    Program,
    /// The error item 12 avoids: the fade in starts again at the first
    /// frame of each piece.
    RestartFades,
}

/// [`export_sequence_edits`] with the rule of the slices of the overlays.
#[doc(hidden)]
pub fn export_sequence_edits_with(
    edits: &SequenceEdits,
    output: &Path,
    settings: ExportSettings,
    env: &Environment<'_>,
    cancel: &CancelToken,
    mut on_progress: impl FnMut(f32),
    rule: SliceRule,
) -> Result<SequenceExported, BatchError> {
    let format = edits.format;
    let target = edits.target_lufs;
    let brand = &edits.brand;
    let rate = settings
        .frame_rate
        .or(format.rate())
        .ok_or(ExportError::InvalidFrameRate)?;
    let frame_rate = FrameRate::try_from(rate).map_err(|_| ExportError::InvalidFrameRate)?;
    let size = output_size(format, &settings, rate).ok_or(ExportError::InvalidFrameRate)?;
    if let Some(folder) = output.parent() {
        std::fs::create_dir_all(folder)?;
    }
    // Never over a file of the user (invariant 1).
    for source in edits.inputs() {
        if ae_export::is_same_file(source, output)? {
            return Err(ExportError::WouldOverwriteSource.into());
        }
    }
    if let Some(brand) = brand {
        ae_brand::check_brand(brand)?;
    }
    // A music file that is gone stops the export before anything is encoded.
    for clip in &edits.music {
        ae_tracks::check(&clip.params.file)?;
    }
    // So does a picture of an overlay of the sequence.
    for file in edits
        .overlays
        .iter()
        .filter_map(|overlay| overlay.params.file.as_ref())
    {
        ae_tracks::check(file)?;
    }
    let work = WorkFolder::new(env.cache)?;

    let Program {
        frames: kept,
        regions,
        music,
        windows,
        overlays,
        ..
    } = program(edits, frame_rate);
    let pictures = overlay_pictures(&overlays, &work.0, size)?;
    let slices_of =
        |first: i64, frames: i64| slices(&overlays, &pictures, (first, frames), rate, rule);
    let clips: Vec<(usize, &MediaAsset, &AssetEdits, i64)> = edits
        .clips
        .iter()
        .enumerate()
        .zip(&kept)
        .filter(|(_, &frames)| frames > 0)
        .map(|((index, (asset, clip)), &frames)| (index, asset, clip, frames))
        .collect();
    if clips.is_empty() {
        return Err(ExportError::NothingToExport.into());
    }
    let total: i64 = clips.iter().map(|&(.., frames)| frames).sum();
    let segment_settings = ExportSettings {
        frame_rate: Some(rate),
        ..settings
    };
    let mut encoder: Option<H264Encoder> = None;
    let mut pieces = Vec::new();
    let mut done = 0i64;
    // The opener, before the clips.
    let bumper = |file: &ae_tracks::FileRef, name: &str, encoder: &[H264Encoder]| {
        bumper_piece(
            env, file, &work.0, name, size, rate, &settings, encoder, cancel,
        )
    };
    // The frame of the program where the next piece starts, the opener
    // included: the sound of a window is read from the same count as the
    // borders of the pieces.
    let mut at = brand
        .as_ref()
        .and_then(|brand| brand.intro.as_ref())
        .map_or(0, |intro| frames_in(Micros(intro.duration_us), rate));
    // The frames of the opener, which the program does not count.
    let intro = at;
    // The handle of the clip before, for the window into the next one.
    let mut leaving: Option<Handle> = None;
    let (mut window_count, mut window_frames, mut main_frames) = (0usize, 0i64, 0i64);
    for (position, &(index, asset, clip, frames)) in clips.iter().enumerate() {
        check(cancel)?;
        let entry = windows.get(index).copied().flatten();
        let exit = clips
            .get(position + 1)
            .and_then(|&(next, ..)| windows.get(next).copied().flatten());
        let video = work.0.join(format!("seg-{position:03}.mp4"));
        let sound = work.0.join(format!("seg-{position:03}.wav"));
        let lead_file = work.0.join(format!("lead-{position:03}.mkv"));
        let tail_file = work.0.join(format!("tail-{position:03}.mkv"));
        let encoders = encoder.as_ref().map_or(env.encoders, std::slice::from_ref);
        let share = 0.85 * frames as f32 / total as f32;
        let start = 0.85 * done as f32 / total as f32;
        // Every segment after the first uses the encoder of the first: the
        // join by copy needs the same headers (ADR 0025, item 14).
        let segment_env = Environment { encoders, ..*env };
        let (into, out_of) = (
            entry.map_or((0, 0), |window| (window.before, window.after)),
            exit.map_or((0, 0), |window| (window.before, window.after)),
        );
        let handles = match (entry, exit) {
            (None, None) => None,
            _ => {
                let around = edits.around.get(index).ok_or_else(|| {
                    BatchError::Sequence(
                        "a clip next to a transition was read without its handles".into(),
                    )
                })?;
                Some(handle_plan(around, clip, frame_rate, into.0, out_of.1)?)
            }
        };
        // The overlays of the sequence over the main part of the clip: it
        // starts after the window into it.
        let main_first = at - intro + entry.map_or(0, |window| window.before + window.after);
        let main_slices = slices_of(main_first, frames - into.1 - out_of.0);
        let report = match &handles {
            None => {
                let target = Target {
                    output: &video,
                    settings: segment_settings,
                    segment: Some(Segment {
                        size,
                        sound: &sound,
                        hold: (0, 0),
                        keep: None,
                        taps: &[],
                        overlays: &main_slices,
                    }),
                };
                export_segment_of(asset, clip, &target, &segment_env, cancel, |fraction| {
                    on_progress(start + share * fraction)
                })?
            }
            Some(plan) => {
                // The frames of the clip in the picture of the export: after
                // the frames held where the video has no lead (ADR 0030,
                // item 6).
                let front = (into.0 - plan.lead).max(0);
                let back = (out_of.1 - plan.trail).max(0);
                let first = front + plan.lead;
                let mut taps = Vec::new();
                if entry.is_some() {
                    taps.push(SegmentTap {
                        frames: (first - into.0, first + into.1),
                        output: &lead_file,
                    });
                }
                if exit.is_some() {
                    taps.push(SegmentTap {
                        frames: (first + frames - out_of.0, first + frames + out_of.1),
                        output: &tail_file,
                    });
                }
                let target = Target {
                    output: &video,
                    settings: segment_settings,
                    segment: Some(Segment {
                        size,
                        sound: &sound,
                        hold: (front, back),
                        keep: Some((first + into.1, first + frames - out_of.0)),
                        taps: &taps,
                        overlays: &main_slices,
                    }),
                };
                export_segment_of(
                    asset,
                    &plan.edits,
                    &target,
                    &segment_env,
                    cancel,
                    |fraction| on_progress(start + share * fraction),
                )?
            }
        };
        let encoder = *encoder.get_or_insert(report.encoder);
        done += frames;
        let sound = sound.is_file().then_some(sound);
        let first_sample = handles.as_ref().map_or(0, |plan| plan.first_sample);
        if let Some(window) = entry {
            let from = leaving.take().ok_or_else(|| {
                BatchError::Sequence("a transition without the clip it comes from".into())
            })?;
            let into_handle = Handle {
                video: lead_file,
                sound: sound.clone(),
                first_sample,
                frame: -window.before,
                black: black_level(asset),
                marks: segment_marks_of(asset),
                colour: colour_of(asset),
            };
            let name = format!("win-{position:03}");
            let window_slices = slices_of(at - intro, window.before + window.after);
            let piece = window_piece(
                env,
                &work.0,
                &name,
                window,
                (&from, &into_handle),
                &window_slices,
                at,
                (size, rate),
                &settings,
                encoder,
                cancel,
            )?;
            at += piece.frames;
            window_count += 1;
            window_frames += piece.frames;
            pieces.push(piece);
        }
        let main = frames - into.1 - out_of.0;
        pieces.push(Piece {
            video,
            sound: sound.clone(),
            frames: main,
            bumper: false,
            sound_at: handles.is_some().then_some((first_sample, into.1)),
        });
        at += main;
        main_frames += main;
        if exit.is_some() {
            leaving = Some(Handle {
                video: tail_file,
                sound,
                first_sample,
                frame: frames - out_of.0,
                black: black_level(asset),
                marks: segment_marks_of(asset),
                colour: colour_of(asset),
            });
        }
    }
    let encoder = encoder.ok_or(ExportError::NothingToExport)?;
    if let Some(brand) = brand {
        if let Some(intro) = &brand.intro {
            pieces.insert(0, bumper(intro, "intro", &[encoder])?);
        }
        if let Some(outro) = &brand.outro {
            pieces.push(bumper(outro, "outro", &[encoder])?);
        }
    }
    check(cancel)?;
    check_segments(env, &pieces, size, rate, cancel)?;
    on_progress(0.88);

    // The picture, joined by copy.
    let list = work.0.join("segments.txt");
    let names: String = pieces
        .iter()
        .filter_map(|piece| piece.video.file_name())
        .map(|name| format!("file '{}'\n", name.to_string_lossy()))
        .collect();
    std::fs::write(&list, names)?;
    let joined = work.0.join("video.mp4");
    let mut args: Vec<OsString> = ["-y", "-f", "concat", "-safe", "0", "-i"]
        .map(OsString::from)
        .to_vec();
    args.push(list.into());
    args.extend(["-map", "0:v", "-c", "copy", "-f", "mp4"].map(OsString::from));
    args.push(joined.clone().into());
    RunningFfmpeg::spawn(env.ffmpeg, args)?.wait(cancel, |_| {})?;
    on_progress(0.9);

    // The sound: each piece to its border, the clips finished together.
    let graph_file = work.0.join("sound.txt");
    let silence = work.0.join("silence.wav");
    let sound_of = |piece: &Piece| piece.sound.clone().unwrap_or_else(|| silence.clone());
    if pieces.iter().any(|piece| piece.sound.is_none()) {
        let mut args: Vec<OsString> = ["-y", "-f", "lavfi", "-i"].map(OsString::from).to_vec();
        args.push(format!("anullsrc=r={SAMPLE_RATE}:cl=stereo").into());
        args.extend(["-t", "1", "-c:a", "pcm_f32le", "-f", "wav"].map(OsString::from));
        args.push(silence.clone().into());
        RunningFfmpeg::spawn(env.ffmpeg, args)?.wait(cancel, |_| {})?;
    }
    let mut borders = Vec::new();
    // Where the sound of each piece starts in its file (ADR 0030, item 8).
    let mut firsts = Vec::new();
    let mut frames_so_far = 0;
    for piece in &pieces {
        let before = samples_through(frames_so_far, rate);
        firsts.push(piece.sound_at.map_or(0, |(first, frame)| {
            sound_start(first, frame, frames_so_far, rate)
        }));
        frames_so_far += piece.frames;
        borders.push(samples_through(frames_so_far, rate) - before);
    }
    let program: Vec<usize> = (0..pieces.len()).filter(|&i| !pieces[i].bumper).collect();
    let program_samples: i128 = program.iter().map(|&i| borders[i]).sum();
    // The music of the sequence, with its ducking, in the time of the
    // program: the clips joined, without the opener and the closer.
    let music = if edits.music.is_empty() {
        None
    } else {
        let path = work.0.join("music.flac");
        let mut bed = MusicBed::new(env.ffmpeg, &music, &regions)?;
        encode_bus(
            env.ffmpeg,
            &[],
            &Bank::load(&HashMap::new())?,
            frames_to_micros(total, rate).0,
            &path,
            cancel,
            |first, window| {
                bed.add(first, window)
                    .map_err(|error| BusError::Bed(error.to_string()))
            },
        )?;
        Some(path)
    };
    // Measures the clips joined, before or after the finishing.
    let mut program_inputs: Vec<PathBuf> = program.iter().map(|&i| sound_of(&pieces[i])).collect();
    program_inputs.extend(music.clone());
    let program_refs: Vec<&Path> = program_inputs.iter().map(PathBuf::as_path).collect();
    let fitted = |input: usize, samples: i128, label: &str| {
        format!(
            "[{input}:a]aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo,\
             apad=whole_len={samples},atrim=end_sample={samples},asetpts=N/SR/TB[{label}];\n"
        )
    };
    // A piece that starts inside its file (a part of a clip next to a
    // transition) is read from there.
    let fitted_from = |input: usize, first: i128, samples: i128, label: &str| {
        if first == 0 {
            return fitted(input, samples, label);
        }
        format!(
            "[{input}:a]aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo,\
             atrim=start_sample={first},asetpts=N/SR/TB,\
             apad=whole_len={samples},atrim=end_sample={samples},asetpts=N/SR/TB[{label}];\n"
        )
    };
    // The clips `names` joined, the music added when there is one (input
    // `music_input`), then `tail`: before the finishing, so the loudness is
    // that of the whole program (clarification of item 18).
    let joined_program = |names: &str, music_input: usize, tail: &str| match music {
        None => format!("{names}concat=n={}:v=0:a=1,{tail}[program]", program.len()),
        Some(_) => format!(
            "{names}concat=n={}:v=0:a=1[clips];\n{}\
             [clips][music]amix=inputs=2:duration=first:normalize=0,{tail}[program]",
            program.len(),
            fitted(music_input, program_samples, "music")
        ),
    };
    let program_graph = |finish: &str, measure: bool| -> String {
        let mut graph = String::new();
        for (input, &piece) in program.iter().enumerate() {
            graph.push_str(&fitted_from(
                input,
                firsts[piece],
                borders[piece],
                &format!("p{input}"),
            ));
        }
        let labels: String = (0..program.len())
            .map(|input| format!("[p{input}]"))
            .collect();
        let tail = match (finish.is_empty(), measure) {
            (true, true) => MEASURE_FILTERS.to_owned(),
            (false, true) => format!("{finish},{MEASURE_FILTERS}"),
            (true, false) => "anull".to_owned(),
            (false, false) => finish.to_owned(),
        };
        graph.push_str(&joined_program(&labels, program.len(), &tail));
        graph.push('\n');
        graph
    };
    let gain = normalised_gain(target, |gain| {
        let finish = gain.map(finishing_filters_stereo).unwrap_or_default();
        std::fs::write(&graph_file, program_graph(&finish, true))?;
        let loudness = measure_graph(env.ffmpeg, &program_refs, &graph_file, "program", cancel)?;
        Ok(integrated_lufs(&loudness))
    })?;
    on_progress(0.94);

    // The file: the picture copied, the sound in AAC.
    let duration = frames_to_micros(total_frames(&pieces), rate);
    let intro_frames = pieces
        .iter()
        .take_while(|piece| piece.bumper)
        .map(|piece| piece.frames)
        .sum::<i64>();
    let has_bumpers = pieces.iter().any(|piece| piece.bumper);
    let mut graph = String::new();
    let mut inputs: Vec<PathBuf> = Vec::new();
    let mut labels = String::new();
    let mut program_done = false;
    for (index, piece) in pieces.iter().enumerate() {
        if piece.bumper {
            let input = 1 + inputs.len();
            inputs.push(sound_of(piece));
            graph.push_str(&fitted(input, borders[index], &format!("b{index}")));
            labels.push_str(&format!("[b{index}]"));
        } else if !program_done {
            program_done = true;
            let first_input = 1 + inputs.len();
            for &piece in &program {
                inputs.push(sound_of(&pieces[piece]));
            }
            let music_input = 1 + inputs.len();
            inputs.extend(music.clone());
            let mut part = String::new();
            for (offset, &piece) in program.iter().enumerate() {
                part.push_str(&fitted_from(
                    first_input + offset,
                    firsts[piece],
                    borders[piece],
                    &format!("p{offset}"),
                ));
            }
            let names: String = (0..program.len())
                .map(|offset| format!("[p{offset}]"))
                .collect();
            part.push_str(&joined_program(
                &names,
                music_input,
                &gain.map_or_else(|| "anull".to_owned(), finishing_filters_stereo),
            ));
            part.push_str(";\n");
            graph.push_str(&part);
            labels.push_str("[program]");
        }
    }
    let pieces_heard = labels.matches('[').count();
    graph.push_str(&format!("{labels}concat=n={pieces_heard}:v=0:a=1[sound]\n"));
    std::fs::write(&graph_file, &graph)?;
    let mut args: Vec<OsString> = vec!["-y".into(), "-i".into(), joined.into()];
    for input in &inputs {
        args.push("-i".into());
        args.push(input.into());
    }
    args.push("-/filter_complex".into());
    args.push(graph_file.clone().into());
    args.extend(
        [
            "-map",
            "0:v",
            "-c:v",
            "copy",
            "-map",
            "[sound]",
            "-c:a",
            "aac",
            "-ar",
            "48000",
            "-ac",
            "2",
            "-b:a",
            "192k",
            "-map_metadata",
            "-1",
            "-movflags",
            "+faststart",
            "-f",
            "mp4",
        ]
        .map(OsString::from),
    );
    let expected = ExpectedOutput {
        width: size.0,
        height: size.1,
        frame_rate: rate,
        duration,
        video_duration: Some(duration),
        has_audio: true,
        loudness: gain.map(|_| ExpectedLoudness {
            integrated_mlufs: (target * 1000.0).round() as i32,
            max_true_peak_mdbtp: (MAX_TRUE_PEAK_DBTP * 1000.0).round() as i32,
            window: has_bumpers.then(|| {
                (
                    frames_to_micros(intro_frames, rate),
                    frames_to_micros(intro_frames + total, rate),
                )
            }),
        }),
    };
    write_atomically(output, |part| -> Result<(), BatchError> {
        let mut args = args;
        args.push(part.into());
        RunningFfmpeg::spawn(env.ffmpeg, args)?.wait(cancel, |_| {})?;
        validate_export(env.ffmpeg, env.ffprobe, part, &expected)?;
        Ok(())
    })?;
    on_progress(1.0);
    Ok(SequenceExported {
        output: output.to_owned(),
        report: ExportReport {
            width: size.0,
            height: size.1,
            frame_rate: rate,
            duration,
            encoder,
            upscale: UpscaleReport::default(),
        },
        segments: pieces.len(),
        windows: window_count,
        window_frames,
        main_frames,
    })
}

/// The still picture of each overlay of the sequence, by its operation:
/// the file of the user, or its text drawn by the engine of the subtitles at
/// the size of the sequence into a PAM in the work folder (ADR 0031,
/// item 13).
fn overlay_pictures(
    overlays: &[SequenceOverlay],
    work: &Path,
    (width, height): (u32, u32),
) -> Result<HashMap<ae_core::ops::OpId, PathBuf>, BatchError> {
    let mut pictures = HashMap::new();
    let mut engine = None;
    for overlay in overlays {
        let params = &overlay.params;
        let path = match (&params.file, &params.text) {
            (Some(file), _) => PathBuf::from(&file.path),
            (None, Some(text)) => {
                let scene = ae_tracks::sequence_overlay::text_scene(text, params.y, params.width)?;
                let engine = engine.get_or_insert_with(|| {
                    ae_subtitles::Engine::new(ae_subtitles::builtin_fonts())
                });
                let mut canvas = ae_subtitles::Canvas::new(width, height);
                // `None` is a text that draws nothing: a blank picture would
                // be exported without a word, so it is an error.
                if engine.render_scene(&scene, 0, &mut canvas).is_none() {
                    return Err(BatchError::Sequence(format!(
                        "the text of the overlay {} of the sequence draws nothing: \
                         check its content and its template",
                        overlay.op.0
                    )));
                }
                let path = work.join(format!("texto-{}.pam", overlay.op.0));
                write_pam(&path, &canvas)?;
                path
            }
            (None, None) => {
                return Err(BatchError::Sequence(
                    "an overlay of the sequence has neither a picture nor a text".into(),
                ))
            }
        };
        pictures.insert(overlay.op, path);
    }
    Ok(pictures)
}

/// Writes `canvas` as a PAM with straight RGBA, which FFmpeg reads as an
/// image: no new dependency (ADR 0031, item 13).
fn write_pam(path: &Path, canvas: &ae_subtitles::Canvas) -> std::io::Result<()> {
    let mut bytes = format!(
        "P7\nWIDTH {}\nHEIGHT {}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n",
        canvas.width(),
        canvas.height()
    )
    .into_bytes();
    bytes.extend_from_slice(canvas.pixels());
    std::fs::write(path, bytes)
}

/// The slices of the overlays of the sequence that fall on the piece of
/// `frames` frames starting at frame `first` of the program (ADR 0031,
/// items 11 and 12), from the lowest layer up.
fn slices<'a>(
    overlays: &[SequenceOverlay],
    pictures: &'a HashMap<ae_core::ops::OpId, PathBuf>,
    (first, frames): (i64, i64),
    rate: Rational,
    rule: SliceRule,
) -> Vec<SequenceSlice<'a>> {
    overlays
        .iter()
        .filter_map(|overlay| {
            let path = pictures.get(&overlay.op)?;
            let (shown, after) =
                ae_core::sequence::overlay_frames(overlay.start_us, overlay.end_us, rate);
            let (from, to) = (shown.max(first), after.min(first + frames));
            if to <= from {
                return None;
            }
            let start_us = match rule {
                SliceRule::Program => overlay.start_us,
                SliceRule::RestartFades => overlay.start_us.max(frames_to_micros(first, rate).0),
            };
            let params = &overlay.params;
            let text = params.text.is_some();
            Some(SequenceSlice {
                path,
                // A text is drawn at the size of the frame, in its place.
                x: if text { 0.5 } else { params.x },
                y: if text { 0.5 } else { params.y },
                width: (!text).then_some(params.width),
                alpha: slice_alpha(
                    (start_us, overlay.end_us),
                    overlay.fades_us(),
                    f64::from(params.opacity),
                    first,
                    rate,
                ),
                frames: (from - first, to - first),
            })
        })
        .collect()
}

/// Where the clips, their speech and the music of the sequence fall in the
/// exported program, at `rate`: the export and the preview read it here
/// (ADR 0027, item 9a).
pub(crate) struct Program {
    /// The frames each clip keeps, at `rate`.
    pub frames: Vec<i64>,
    /// Where each clip starts in the program; `None` for a clip with no
    /// frame, which the export leaves out.
    pub starts: Vec<Option<i64>>,
    /// Where the music goes down under the speech of the clips, in the time
    /// of the program. The `source_at` of a region is the instant of the
    /// video where its speech starts.
    pub regions: Vec<ae_tracks::ducking::DuckRegion>,
    /// The video of the speech each region starts on, aligned with
    /// `regions`: with `source_at`, where its adjustment is held.
    pub region_assets: Vec<Option<ae_core::project::AssetId>>,
    /// The music of the sequence, moved with the clip each piece falls in.
    pub music: Vec<MusicClip>,
    /// The transition into each clip, in frames at `rate`; `None` where
    /// there is none or it does not fit (ADR 0030, items 3 and 5).
    pub windows: Vec<Option<Window>>,
    /// The overlays of the sequence in the time of the program: each end
    /// moved with the clip it falls in (ADR 0031, item 12, amended).
    pub overlays: Vec<SequenceOverlay>,
}

/// A transition in the exported program: `before` frames of the clip
/// leaving and `after` frames of the clip coming in, around the cut.
pub type Window = ae_core::sequence::TransitionWindow;

/// The windows of [`Program`]: see [`ae_core::sequence::transition_windows`].
fn windows(
    entries: &[Option<ae_core::sequence::Transition>],
    frames: &[i64],
    rate: FrameRate,
) -> Vec<Option<Window>> {
    ae_core::sequence::transition_windows(entries, frames, rate)
}

/// See [`Program`]. Each clip starts where its segment starts, with the
/// frames of the clips before it, not at the microsecond of the timeline;
/// its speech and the music go with it (clarification of ADR 0025, item
/// 18): the rate can change in the export, and the rounding of each clip
/// would add up.
pub(crate) fn program(edits: &SequenceEdits, frame_rate: FrameRate) -> Program {
    let rate = frame_rate.as_rational();
    let kept: Vec<(i64, i64)> = edits
        .clips
        .iter()
        .map(|(_, clip)| {
            let frames = clip
                .cuts
                .kept_frames(frame_rate)
                .iter()
                .map(|span| span.end - span.start)
                .sum();
            (clip.cuts.output_duration().0, frames)
        })
        .collect();
    let placed = placements(&kept, rate);
    let frames: Vec<i64> = kept.iter().map(|&(_, frames)| frames).collect();
    let windows = windows(&edits.entries, &frames, frame_rate);
    let mut speech = Vec::new();
    for (index, (&(_, frames), at)) in kept.iter().zip(&placed).enumerate() {
        let Some(at) = at else {
            continue;
        };
        let length = frames_to_micros(frames, rate).0;
        speech.extend(
            edits
                .speech
                .get(index)
                .into_iter()
                .flatten()
                .filter(|&&(start, _)| start < length)
                .map(|&(start, end)| (start + at.export, end.min(length) + at.export)),
        );
    }
    // The speech of the handles heard in each window (ADR 0030, item 7):
    // the clip coming in before its first frame, the clip leaving after its
    // last.
    let with_frames: Vec<usize> = (0..frames.len()).filter(|&i| placed[i].is_some()).collect();
    for pair in with_frames.windows(2) {
        let (leaving, coming) = (pair[0], pair[1]);
        let (Some(window), Some(at)) = (windows[coming], placed[coming]) else {
            continue;
        };
        let before = frames_to_micros(window.before, rate).0;
        let after = frames_to_micros(window.after, rate).0;
        let handle = |index: usize, from: i64, until: i64, shift: i64| {
            edits
                .around
                .get(index)
                .map(|around| &around.speech)
                .into_iter()
                .flatten()
                .filter_map(move |&(start, end)| {
                    let (start, end) = (start.max(from), end.min(until));
                    (end > start).then_some((start + shift, end + shift))
                })
        };
        speech.extend(handle(coming, -before, 0, at.export));
        let length = frames_to_micros(frames[leaving], rate).0;
        speech.extend(handle(leaving, length, length + after, at.export - length));
    }
    speech.sort_unstable();
    // Each clip in the program: its video, its cuts, where it starts and
    // how long it lasts.
    let spans: Vec<_> = edits
        .clips
        .iter()
        .zip(&kept)
        .zip(&placed)
        .filter_map(|(((asset, clip), &(_, frames)), at)| {
            at.map(|at| {
                (
                    asset.id,
                    &clip.cuts,
                    at.export,
                    frames_to_micros(frames, rate).0,
                )
            })
        })
        .collect();
    // The video and the instant of its source at `at` of the program.
    let anchor_at = |at: i64| {
        spans
            .iter()
            .find(|&&(_, _, start, length)| (start..start + length).contains(&at))
            .and_then(|&(asset, cuts, start, _)| {
                cuts.to_source(Micros(at - start))
                    .map(|source| (asset, source.0))
            })
    };
    // The adjustments in the time of the program: in every clip of their
    // video that keeps their instant.
    let anchored: Vec<(i64, ae_tracks::ducking::RegionChoice)> = edits
        .adjustments
        .iter()
        .flat_map(|adjustment| {
            spans
                .iter()
                .filter(move |&&(asset, ..)| asset == adjustment.asset)
                .filter_map(move |&(_, cuts, start, length)| {
                    let at = cuts.to_output(Micros(adjustment.source_at))?.0;
                    (at < length).then_some((start + at, adjustment.choice))
                })
        })
        .collect();
    let regions = ae_tracks::ducking::regions_in_output(&speech, &edits.ducking, &anchored, |at| {
        anchor_at(at).map_or(at, |(_, source)| source)
    });
    let region_assets = regions
        .iter()
        .map(|region| anchor_at(region.speech_start).map(|(asset, _)| asset))
        .collect();
    let starts: Vec<Placement> = placed.iter().flatten().copied().collect();
    let music = edits
        .music
        .iter()
        .map(|clip| {
            let start = to_export(&starts, clip.start_us);
            MusicClip {
                start_us: start,
                end_us: start + clip.end_us - clip.start_us,
                ..clip.clone()
            }
        })
        .collect();
    let overlays = edits
        .overlays
        .iter()
        .map(|overlay| SequenceOverlay {
            start_us: to_export(&starts, overlay.start_us),
            end_us: to_export(&starts, overlay.end_us),
            ..overlay.clone()
        })
        .collect();
    Program {
        overlays,
        windows,
        frames,
        starts: placed.iter().map(|at| at.map(|at| at.export)).collect(),
        regions,
        region_assets,
        music,
    }
}

/// Where a clip starts on the timeline (the microseconds of the
/// `SequenceMap`) and in the exported program (its first frame).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Placement {
    timeline: i64,
    export: i64,
}

/// The start of each clip, from its length on the timeline and the frames
/// it keeps at `rate`; `None` for a clip with no frame, which the export
/// leaves out.
fn placements(clips: &[(i64, i64)], rate: Rational) -> Vec<Option<Placement>> {
    let (mut timeline, mut frames) = (0, 0);
    clips
        .iter()
        .map(|&(length, kept)| {
            let placement = (kept > 0).then(|| Placement {
                timeline,
                export: frames_to_micros(frames, rate).0,
            });
            timeline += length;
            frames += kept;
            placement
        })
        .collect()
}

/// The instant `at` of the timeline in the exported program: moved as the
/// clip it falls in is, so the music stays on the picture it was put on.
fn to_export(starts: &[Placement], at: i64) -> i64 {
    let index = starts
        .partition_point(|start| start.timeline <= at)
        .saturating_sub(1);
    starts
        .get(index)
        .map_or(at, |start| at + start.export - start.timeline)
}

fn total_frames(pieces: &[Piece]) -> i64 {
    pieces.iter().map(|piece| piece.frames).sum()
}

/// The opener or the closer as a segment of the sequence: at its size and
/// rate, with the same encoder, its sound at its own level.
#[allow(clippy::too_many_arguments)]
fn bumper_piece(
    env: &Environment<'_>,
    file: &ae_tracks::FileRef,
    work: &Path,
    name: &str,
    (width, height): (u32, u32),
    rate: Rational,
    settings: &ExportSettings,
    encoders: &[H264Encoder],
    cancel: &CancelToken,
) -> Result<Piece, BatchError> {
    let path = Path::new(&file.path);
    let info = ae_media::probe(env.ffprobe, path)?;
    let frames = frames_in(Micros(file.duration_us), rate);
    let samples = samples_through(frames, rate);
    let video = work.join(format!("{name}.mp4"));
    let sound = work.join(format!("{name}.wav"));
    let graph_file = work.join(format!("{name}.txt"));
    let source = if file.has_audio && !info.audio.is_empty() {
        format!("[0:a]aresample={SAMPLE_RATE},")
    } else {
        format!("anullsrc=r={SAMPLE_RATE}:cl=stereo,")
    };
    let graph = format!(
        "[0:v]{},fps={}/{}:start_time=0,tpad=stop_mode=clone:stop=1,trim=end_frame={frames},\
         settb={}/{},setpts=N[v];\n\
         {source}aformat=sample_fmts=fltp:channel_layouts=stereo,\
         apad=whole_len={samples},atrim=end_sample={samples},asetpts=N/SR/TB[a]\n",
        fit_filter(width, height),
        rate.num(),
        rate.den(),
        rate.den(),
        rate.num(),
    );
    std::fs::write(&graph_file, graph)?;
    let plan = TranscodePlan {
        width,
        height,
        frame_rate: rate,
        filter: String::new(),
    };
    let (quality, bitrate_kbps) = settings.encoder_quality();
    let spec = EncodeSpec {
        ffmpeg: env.ffmpeg,
        input: path,
        info: &info,
        plan: &plan,
        voice_track: 0,
        encoders,
        quality,
        bits_per_pixel: 0.145,
        bitrate_kbps,
        gop_seconds: 2.0,
        b_frames: true,
        audio_kbps: 192,
        graph: Some(GraphArgs {
            file: &graph_file,
            video_label: "v",
            audio_label: Some("a"),
            output_duration: frames_to_micros(frames, rate),
        }),
        overlay: None,
        audio_inputs: &[],
        picture_inputs: &[],
        audio_file: Some(&sound),
        video_taps: &[],
    };
    encode_h264_mp4(&spec, &video, cancel, |_| {})?;
    Ok(Piece {
        video,
        sound: Some(sound),
        frames,
        bumper: true,
        sound_at: None,
    })
}

/// One side of the window of a transition: the frames of the window from
/// one clip, written without loss, and where its sound is.
struct Handle {
    video: PathBuf,
    sound: Option<PathBuf>,
    /// The sample of `sound` where the clip starts.
    first_sample: i128,
    /// The frame of the clip the window starts on: past its last frame for
    /// the clip leaving, before its first (negative) for the clip coming in.
    frame: i64,
    /// The level of black of the luma of its video (ADR 0030, item 8).
    black: i64,
    /// The colour description of its segment.
    marks: String,
    /// The matrix and the range its colour chain read its pixels with.
    colour: (&'static str, &'static str),
}

/// How a clip next to a transition is exported with its handles (ADR 0030,
/// item 8): its edits over the stretch with the handles, the frames of
/// video before and after the clip, and the sample of its sound where the
/// clip starts.
struct HandlePlan {
    edits: AssetEdits,
    lead: i64,
    trail: i64,
    first_sample: i128,
}

/// Every frame of `spans`, in order.
fn expand(spans: &[ae_core::timemap::FrameSpan]) -> Vec<i64> {
    spans.iter().flat_map(|span| span.start..span.end).collect()
}

/// The edits of the clip `clip` over its video stretched by `lead` frames
/// before and `tail` after, in the edited time of the video (ADR 0030,
/// item 8). The lead is a whole number of threes of frames, which is a
/// whole number of microseconds at the usual rates, so the frames of the
/// clip come out the same: that is checked, and where they would not (a
/// cut of less than half a frame in the lead), there is no lead and the
/// first frame is held. Where the video is shorter, the handles are too.
fn handle_plan(
    around: &Around,
    clip: &AssetEdits,
    rate: FrameRate,
    lead: i64,
    tail: i64,
) -> Result<HandlePlan, BatchError> {
    let ratio = rate.as_rational();
    let cuts = &around.edits.cuts;
    let at = cuts.to_output_clamped(around.source.start).0;
    let end = cuts.to_output_clamped(around.source.end).0;
    let length = |frames: i64| frames_to_micros(frames, ratio).0;
    let mut threes = (lead + 2) / 3 * 3;
    while threes > 0 && length(threes) > at {
        threes -= 3;
    }
    let until = Micros((end + length(tail + 2)).min(cuts.output_duration().0));
    let wanted = expand(&clip.cuts.kept_frames(rate));
    let first = *wanted
        .first()
        .ok_or_else(|| BatchError::Sequence("a clip next to a transition has no frame".into()))?;
    for threes in [threes, 0] {
        let from = at - length(threes);
        let (Some(start), Some(stop)) = (cuts.to_source(Micros(from)), source_end(cuts, until))
        else {
            continue;
        };
        let edits = clip_edits(around.edits.clone(), SourceRange::new(start, stop));
        let got = expand(&edits.cuts.kept_frames(rate));
        let Some(position) = got.iter().position(|&frame| frame == first) else {
            continue;
        };
        if got.get(position..position + wanted.len()) != Some(&wanted[..]) {
            continue;
        }
        let trail = got.len() - position - wanted.len();
        return Ok(HandlePlan {
            edits,
            lead: i64::try_from(position).unwrap_or(i64::MAX),
            trail: i64::try_from(trail).unwrap_or(i64::MAX),
            first_sample: (i128::from(at - from) * SAMPLE_RATE + 500_000) / 1_000_000,
        });
    }
    Err(BatchError::Sequence(
        "the handles of a clip next to a transition do not keep its frames".into(),
    ))
}

/// The luma of black of the picture of `asset`: 0 at the full range, 16 at
/// the limited one, which is what a video saying nothing is read as.
fn black_level(asset: &MediaAsset) -> i64 {
    match asset
        .probe
        .video
        .as_ref()
        .and_then(|video| video.color_range.as_deref())
    {
        Some("pc" | "jpeg") if asset.flags.hdr.is_none() => 0,
        _ => 16,
    }
}

/// The matrix and the range the colour chain reads the pixels of `asset`
/// with (`source_colour`).
fn colour_of(asset: &MediaAsset) -> (&'static str, &'static str) {
    asset.probe.video.as_ref().map_or(("bt709", "tv"), |video| {
        ae_media::source_colour(video, asset.flags.hdr.is_some())
    })
}

/// The colour description the segments of `asset` carry.
fn segment_marks_of(asset: &MediaAsset) -> String {
    asset.probe.video.as_ref().map_or_else(
        || "null".to_owned(),
        |video| segment_marks(video, asset.flags.hdr.is_some()),
    )
}

/// The picture of the window by the formula of ADR 0030, item 9a, frame
/// `k` of `D`, plane by plane in Y'CbCr: an affine function of R'G'B', so
/// the mix is the one in R'G'B'. The black is that of the clip leaving.
/// `k` comes from the time of the frame, its inputs retimed to one frame a
/// tick of `rate`: the `N` of `blend` counts from 1 in the FFmpeg of the
/// project, against its documentation (measured).
fn picture_mix(window: Window, black: i64, rate: Rational) -> String {
    let (before, after) = (window.before, window.after);
    let frames = before + after;
    let k = format!("floor(T*{}/{}+0.5)", rate.num(), rate.den());
    match window.kind {
        ae_core::sequence::TransitionKind::Dissolve => {
            format!("blend=all_expr='A*(1-({k}+0.5)/{frames})+B*(({k}+0.5)/{frames})'")
        }
        ae_core::sequence::TransitionKind::Black => {
            let plane = |level: i64| {
                format!(
                    "if(lt({k},{before}),{level}+(A-{level})*(1-({k}+0.5)/{before}),\
                     {level}+(B-{level})*(({k}-{before}+0.5)/{after}))"
                )
            };
            format!(
                "blend=c0_expr='{}':c1_expr='{}':c2_expr='{}'",
                plane(black),
                plane(128),
                plane(128)
            )
        }
    }
}

/// The window of a transition as a segment of the sequence (ADR 0030,
/// items 8 and 9): the frames of both handles mixed by [`picture_mix`],
/// encoded with the encoder of the sequence and a keyframe at its start,
/// and their sound crossed (`afade` with `qsin` gives the cos and the sin
/// of the dissolve), read from frame `at` of the program on.
#[allow(clippy::too_many_arguments)]
fn window_piece(
    env: &Environment<'_>,
    work: &Path,
    name: &str,
    window: Window,
    (leaving, coming): (&Handle, &Handle),
    overlays: &[SequenceSlice<'_>],
    at: i64,
    ((width, height), rate): ((u32, u32), Rational),
    settings: &ExportSettings,
    encoder: H264Encoder,
    cancel: &CancelToken,
) -> Result<Piece, BatchError> {
    let frames = window.before + window.after;
    let video = work.join(format!("{name}.mp4"));
    let sound = work.join(format!("{name}.wav"));
    let graph_file = work.join(format!("{name}.txt"));
    let info = ae_media::probe(env.ffprobe, &leaving.video)?;
    let samples = samples_through(at + frames, rate) - samples_through(at, rate);
    let cut = samples_through(at + window.before, rate) - samples_through(at, rate);
    let (fade_out, fade_in) = match window.kind {
        ae_core::sequence::TransitionKind::Dissolve => (
            format!("afade=t=out:ss=0:ns={samples}:curve=qsin"),
            format!("afade=t=in:ss=0:ns={samples}:curve=qsin"),
        ),
        ae_core::sequence::TransitionKind::Black => (
            format!("afade=t=out:ss=0:ns={cut}:curve=tri"),
            format!("afade=t=in:ss={cut}:ns={}:curve=tri", samples - cut),
        ),
    };
    let mut audio_inputs: Vec<&Path> = Vec::new();
    let mut graph = String::new();
    for (handle, fade, label) in [(leaving, &fade_out, "out"), (coming, &fade_in, "in")] {
        let first = sound_start(handle.first_sample, handle.frame, at, rate);
        let source = match &handle.sound {
            Some(file) => {
                audio_inputs.push(file);
                let shift = if first < 0 {
                    format!("adelay=delays={}S:all=1,", -first)
                } else {
                    format!("atrim=start_sample={first},asetpts=N/SR/TB,")
                };
                format!(
                    "[{}:a]aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo,{shift}",
                    audio_inputs.len()
                )
            }
            // A video without sound: its side of the window is silence.
            None => format!(
                "anullsrc=r={SAMPLE_RATE}:cl=stereo,aformat=sample_fmts=fltp:channel_layouts=stereo,"
            ),
        };
        graph.push_str(&format!(
            "{source}apad=whole_len={samples},atrim=end_sample={samples},asetpts=N/SR/TB,{fade}[{label}];\n"
        ));
    }
    let coming_input = 1 + audio_inputs.len();
    let retime = format!("settb={}/{},setpts=N", rate.den(), rate.num());
    graph.push_str(&format!(
        "[out][in]amix=inputs=2:duration=first:normalize=0[a];\n\
         [0:v]{retime}[leaving];\n\
         [{coming_input}:v]{retime}[coming];\n\
         [leaving][coming]{},{},{retime}[v]\n",
        picture_mix(window, leaving.black, rate),
        leaving.marks,
    ));
    // The overlays of the sequence over the mix (ADR 0031, item 11).
    let (slice_inputs, slices, video_label) = sequence_slice_graph(
        overlays,
        "v",
        coming_input + 1,
        (width, frames, rate),
        &work.join(name),
        ae_export::SliceColour {
            matrix: leaving.colour.0,
            range: leaving.colour.1,
            marks: &leaving.marks,
        },
    )?;
    graph.push_str(&slices);
    std::fs::write(&graph_file, graph)?;
    let plan = TranscodePlan {
        width,
        height,
        frame_rate: rate,
        filter: String::new(),
    };
    let mut picture_inputs = vec![PictureInput {
        path: &coming.video,
        options: Vec::new(),
    }];
    picture_inputs.extend(slice_inputs);
    let (quality, bitrate_kbps) = settings.encoder_quality();
    let spec = EncodeSpec {
        ffmpeg: env.ffmpeg,
        input: &leaving.video,
        info: &info,
        plan: &plan,
        voice_track: 0,
        encoders: &[encoder],
        quality,
        bits_per_pixel: 0.145,
        bitrate_kbps,
        gop_seconds: 2.0,
        b_frames: true,
        audio_kbps: 192,
        graph: Some(GraphArgs {
            file: &graph_file,
            video_label: &video_label,
            audio_label: Some("a"),
            output_duration: frames_to_micros(frames, rate),
        }),
        overlay: None,
        audio_inputs: &audio_inputs,
        picture_inputs: &picture_inputs,
        audio_file: Some(&sound),
        video_taps: &[],
    };
    encode_h264_mp4(&spec, &video, cancel, |_| {})?;
    Ok(Piece {
        video,
        sound: Some(sound),
        frames,
        bumper: false,
        sound_at: None,
    })
}

/// What the join by copy needs to be the same in every segment.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct Parameters {
    codec_name: Option<String>,
    profile: Option<String>,
    level: Option<i64>,
    width: Option<u32>,
    height: Option<u32>,
    pix_fmt: Option<String>,
    sample_aspect_ratio: Option<String>,
    r_frame_rate: Option<String>,
    time_base: Option<String>,
    extradata_hash: Option<String>,
}

#[derive(Deserialize)]
struct Probed {
    #[serde(default)]
    streams: Vec<ProbedStream>,
}

#[derive(Deserialize)]
struct ProbedStream {
    #[serde(flatten)]
    parameters: Parameters,
    nb_frames: Option<String>,
}

/// Checks by ffprobe, before the join, that every segment has the same
/// parameters as the first and the frames expected (ADR 0025, item 14).
fn check_segments(
    env: &Environment<'_>,
    pieces: &[Piece],
    (width, height): (u32, u32),
    rate: Rational,
    cancel: &CancelToken,
) -> Result<(), BatchError> {
    let mut first: Option<Parameters> = None;
    for (index, piece) in pieces.iter().enumerate() {
        check(cancel)?;
        let text = run_ffprobe(
            env.ffprobe,
            &[
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=codec_name,profile,level,width,height,pix_fmt,sample_aspect_ratio,\
                 r_frame_rate,time_base,nb_frames,extradata_hash",
                "-show_data_hash",
                "md5",
                "-of",
                "json",
            ],
            &piece.video,
        )?;
        let probed: Probed = serde_json::from_str(&text)
            .map_err(|error| BatchError::Sequence(format!("segment {index}: {error}")))?;
        let stream = probed
            .streams
            .into_iter()
            .next()
            .ok_or_else(|| BatchError::Sequence(format!("segment {index} has no picture")))?;
        let frames: Option<i64> = stream.nb_frames.as_deref().and_then(|n| n.parse().ok());
        if frames.is_some_and(|frames| frames != piece.frames) {
            return Err(BatchError::Sequence(format!(
                "segment {index} has {} frames instead of {}",
                frames.unwrap_or_default(),
                piece.frames
            )));
        }
        let parameters = stream.parameters;
        if parameters.width != Some(width)
            || parameters.height != Some(height)
            || parameters.r_frame_rate.as_deref() != Some(&format!("{}/{}", rate.num(), rate.den()))
        {
            return Err(BatchError::Sequence(format!(
                "segment {index} is {:?}x{:?} at {:?}, not {width}x{height} at {}/{}",
                parameters.width,
                parameters.height,
                parameters.r_frame_rate,
                rate.num(),
                rate.den()
            )));
        }
        match &first {
            None => first = Some(parameters),
            Some(first) if *first != parameters => {
                return Err(BatchError::Sequence(format!(
                    "segment {index} cannot be joined by copy: {parameters:?} differs from {first:?}"
                )));
            }
            Some(_) => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_window_joins_the_nearest_clips_with_frames_and_fits_both() {
        use ae_core::sequence::{Transition, TransitionKind};
        let rate = FrameRate::new(30, 1).expect("a valid rate");
        let dissolve = Some(Transition {
            kind: TransitionKind::Dissolve,
            duration: ae_core::time::Micros(500_000),
        });
        // The second clip has no frame: the transition of the third joins
        // it to the first. The fourth has 3 frames, so its window is 2.
        let windows = super::windows(&[None, dissolve, dissolve, dissolve], &[60, 0, 60, 3], rate);
        assert_eq!(windows[0], None);
        assert_eq!(windows[1], None);
        let middle = windows[2].expect("a window between the first and the third");
        assert_eq!((middle.before, middle.after), (7, 8));
        let short = windows[3].expect("a window into the short clip");
        assert_eq!(short.before + short.after, 2);
    }

    use ae_subtitles::{builtin_templates, Caption, CaptionWord};

    use super::*;

    fn caption(start: i64, end: i64) -> Caption {
        Caption {
            start_us: start,
            end_us: end,
            lines: vec![vec![CaptionWord {
                text: "a".into(),
                start_us: start,
                end_us: end,
            }]],
            style: None,
        }
    }

    fn file(image: bool) -> ae_tracks::FileRef {
        ae_tracks::FileRef {
            path: "C:/música/trilha.wav".into(),
            fast_hash: "x".into(),
            duration_us: if image { 0 } else { 60_000_000 },
            has_audio: !image,
            image,
            width: 0,
            height: 0,
        }
    }

    fn piece(start_us: i64, end_us: i64, trim_us: i64) -> MusicClip {
        MusicClip {
            op: ae_core::ops::OpId(1),
            start_us,
            end_us,
            params: ae_tracks::music::MusicParams {
                file: file(false),
                trim_us,
                volume_db: 0.0,
                fade_in_ms: 200,
                fade_out_ms: 0,
                ducked: true,
                beats: None,
            },
        }
    }

    fn overlay(
        start_us: i64,
        end_us: i64,
        trim_us: i64,
        image: bool,
    ) -> ae_tracks::overlay::OverlayClip {
        ae_tracks::overlay::OverlayClip {
            op: ae_core::ops::OpId(2),
            start_us,
            end_us,
            params: ae_tracks::overlay::OverlayParams {
                file: file(image),
                trim_us,
                x: 0.5,
                y: 0.5,
                width: 0.3,
                opacity: 1.0,
                layer: 0,
            },
        }
    }

    fn region(attack_start: i64, release_end: i64) -> ae_tracks::ducking::DuckRegion {
        ae_tracks::ducking::DuckRegion {
            source_at: attack_start + 200_000,
            attack_start,
            speech_start: attack_start + 200_000,
            speech_end: release_end - 500_000,
            release_end,
            depth_db: 15.0,
            adjusted: false,
        }
    }

    fn bare(cuts: ae_core::timemap::TimeMap) -> AssetEdits {
        AssetEdits {
            cuts,
            gains: Vec::new(),
            scene: None,
            chain: None,
            external: None,
            brand: None,
            effects: Vec::new(),
            music: Vec::new(),
            ducking: Vec::new(),
            overlays: Vec::new(),
            reframe: None,
            zooms: Vec::new(),
            colour: None,
        }
    }

    #[test]
    fn the_handles_keep_the_frames_of_the_clip_at_the_usual_rates() {
        let range = |start: i64, end: i64| SourceRange::new(Micros(start), Micros(end));
        // A video of 20 s with cuts before and inside the clips.
        let cuts = ae_core::timemap::TimeMap::from_cuts(
            Micros::from_secs(20),
            &[
                range(3_000_000, 3_370_000),
                range(5_500_000, 5_517_000),
                range(9_100_000, 9_400_000),
            ],
        );
        let whole = bare(cuts);
        for (num, den) in [(25, 1), (30_000, 1001), (30, 1)] {
            let rate = FrameRate::new(num, den).expect("a valid rate");
            for (start, end) in [
                (3_400_000, 7_013_000),
                (5_520_000, 9_250_000),
                (4_011_111, 12_000_000),
                (100_000, 2_000_000),
            ] {
                let source = range(start, end);
                let around = Around {
                    edits: whole.clone(),
                    source,
                    speech: Vec::new(),
                };
                let clip = clip_edits(whole.clone(), source);
                let plan = handle_plan(&around, &clip, rate, 7, 8)
                    .unwrap_or_else(|error| panic!("{num}/{den} at {start}: {error}"));
                // The lead is whole threes of frames, as many as the video
                // has before the clip: at 0.1 s of its start, 3 frames at
                // 30 fps and none at 25 or 29.97.
                let room = [9, 6, 3]
                    .into_iter()
                    .find(|&frames| frames_to_micros(frames, rate.as_rational()).0 <= start)
                    .unwrap_or(0);
                assert_eq!(plan.lead, room, "{num}/{den} at {start}");
                assert!(plan.trail >= 8, "{num}/{den} at {start}: {}", plan.trail);
                let lead_us = frames_to_micros(plan.lead, rate.as_rational()).0;
                assert_eq!(plan.first_sample, i128::from(lead_us) * 48_000 / 1_000_000);
            }
        }
    }

    #[test]
    fn the_music_the_overlays_and_the_ducking_of_a_video_stay_on_its_clip() {
        let edits = AssetEdits {
            cuts: ae_core::timemap::TimeMap::from_cuts(Micros::from_secs(10), &[]),
            gains: Vec::new(),
            scene: None,
            chain: None,
            external: None,
            brand: None,
            effects: Vec::new(),
            music: vec![
                piece(1_000_000, 3_000_000, 0),
                piece(4_000_000, 6_000_000, 500_000),
                piece(6_000_000, 7_000_000, 0),
            ],
            ducking: vec![region(1_800_000, 3_000_000), region(6_000_000, 7_500_000)],
            overlays: vec![
                overlay(1_000_000, 2_500_000, 0, true),
                overlay(1_500_000, 4_000_000, 200_000, false),
                overlay(5_000_000, 6_000_000, 0, true),
            ],
            reframe: None,
            zooms: Vec::new(),
            colour: None,
        };
        // The clip is [2 s, 5 s) of a video without cuts.
        let clip = clip_edits(
            edits,
            SourceRange::new(Micros::from_secs(2), Micros::from_secs(5)),
        );
        let music: Vec<_> = clip
            .music
            .iter()
            .map(|piece| (piece.start_us, piece.end_us, piece.params.trim_us))
            .collect();
        // Cut at its start, the first piece skips as much of its file; the
        // second is cut at the end of the clip; the third is after it.
        assert_eq!(
            music,
            [(0, 1_000_000, 1_000_000), (2_000_000, 3_000_000, 500_000)]
        );
        assert_eq!(clip.music[0].params.fade_in_ms, 200);
        let overlays: Vec<_> = clip
            .overlays
            .iter()
            .map(|overlay| (overlay.start_us, overlay.end_us, overlay.params.trim_us))
            .collect();
        // A still picture has nothing to skip; a video overlay does.
        assert_eq!(overlays, [(0, 500_000, 0), (0, 2_000_000, 700_000)]);
        let regions: Vec<_> = clip
            .ducking
            .iter()
            .map(|region| (region.attack_start, region.speech_start, region.release_end))
            .collect();
        assert_eq!(regions, [(-200_000, 0, 1_000_000)]);
        assert_eq!(clip.ducking[0].source_at, 2_000_000);
    }

    #[test]
    fn captions_move_to_the_time_of_the_clip() {
        let scene = Scene {
            template: builtin_templates().remove(0),
            captions: vec![
                caption(0, 1_000),
                caption(1_500, 2_500),
                caption(3_000, 9_000),
            ],
        };
        // The clip starts at 2 s of output and lasts 3 s.
        let shifted = shifted_scene(scene, 2_000, 3_000);
        let times: Vec<(i64, i64)> = shifted
            .captions
            .iter()
            .map(|caption| (caption.start_us, caption.end_us))
            .collect();
        assert_eq!(times, [(0, 500), (1_000, 3_000)]);
        assert_eq!(shifted.captions[1].lines[0][0].end_us, 3_000);
    }

    #[test]
    fn the_borders_of_the_sound_never_drift() {
        let rate = Rational::new(30_000, 1_001).unwrap();
        // Three pieces of 10 frames at 29.97: each border from the start.
        let borders: Vec<i128> = (1..=3)
            .map(|piece| samples_through(piece * 10, rate))
            .collect();
        assert_eq!(borders, [16_016, 32_032, 48_048]);
        let at_30 = Rational::new(30, 1).unwrap();
        assert_eq!(samples_through(45, at_30), 72_000);
        assert_eq!(frames_in(Micros(1_500_000), at_30), 45);
        assert_eq!(frames_to_micros(45, at_30), Micros(1_500_000));
    }

    #[test]
    fn the_music_follows_the_frames_its_clip_starts_on_in_the_file() {
        // Clips of 4.01 s and 4.03 s keep 100 frames each at 25 fps: in the
        // file the second starts at 4 s, not at 4.01 s, and the third at 8 s.
        let rate = Rational::new(25, 1).unwrap();
        let placed = placements(&[(4_010_000, 100), (10, 0), (4_030_000, 100), (1, 1)], rate);
        assert_eq!(
            placed,
            vec![
                Some(Placement {
                    timeline: 0,
                    export: 0
                }),
                None,
                Some(Placement {
                    timeline: 4_010_010,
                    export: 4_000_000
                }),
                Some(Placement {
                    timeline: 8_040_010,
                    export: 8_000_000
                }),
            ]
        );
        let starts: Vec<Placement> = placed.into_iter().flatten().collect();
        // A piece put at the start of the second clip starts with its picture.
        assert_eq!(to_export(&starts, 4_010_010), 4_000_000);
        assert_eq!(to_export(&starts, 5_010_010), 5_000_000);
        // Inside the first clip nothing moves.
        assert_eq!(to_export(&starts, 2_000_000), 2_000_000);
        assert_eq!(to_export(&starts, 8_040_010), 8_000_000);
        assert_eq!(to_export(&[], 3), 3);
    }

    #[test]
    fn a_stored_format_must_be_one_a_video_can_have() {
        let format = |width, height, frame_rate| SequenceFormat {
            width,
            height,
            frame_rate,
        };
        assert!(format(1920, 1080, (30, 1)).is_valid());
        assert!(format(1080, 1920, (30_000, 1_001)).is_valid());
        assert!(!format(0, 1080, (30, 1)).is_valid());
        assert!(!format(1920, 1080, (0, 1)).is_valid());
        assert!(!format(1920, 1080, (300, 1)).is_valid());
        assert!(!format(641, 360, (30, 1)).is_valid());
        assert!(!format(640, 361, (30, 1)).is_valid());
    }

    #[test]
    fn the_preset_limits_the_size_of_the_sequence() {
        let rate = Rational::new(30, 1).unwrap();
        let settings = |preset| ExportSettings {
            preset,
            frame_rate: None,
            quality: None,
        };
        let format = SequenceFormat {
            width: 3840,
            height: 2160,
            frame_rate: (30, 1),
        };
        let presets = [
            ae_export::ExportPreset::Full1080,
            ae_export::ExportPreset::Vertical,
        ];
        let sizes: Vec<Option<(u32, u32)>> = presets
            .into_iter()
            .map(|preset| output_size(format, &settings(preset), rate))
            .collect();
        assert_eq!(sizes, [Some((1920, 1080)), Some((1080, 1920))]);
    }

    fn text_overlay(content: &str) -> ae_tracks::sequence_overlay::SequenceOverlay {
        use ae_tracks::sequence_overlay::{
            SequenceOverlay, SequenceOverlayParams, TextParams, TEXT_SIZE, TEXT_TEMPLATE,
        };
        SequenceOverlay {
            op: ae_core::ops::OpId(7),
            start_us: 0,
            end_us: 1_000_000,
            params: SequenceOverlayParams {
                file: None,
                text: Some(TextParams {
                    content: content.into(),
                    template: TEXT_TEMPLATE.into(),
                    size: TEXT_SIZE,
                }),
                x: 0.5,
                y: 0.9,
                width: 0.8,
                opacity: 1.0,
                layer: 0,
                fade_in_ms: 0,
                fade_out_ms: 0,
            },
        }
    }

    /// S18-A5 (ADR 0032, item 8): a text with no word draws nothing, and the
    /// export stops with a message that names the overlay. The same overlay
    /// with a word is the control: it gives a picture.
    #[test]
    fn a_text_that_draws_nothing_is_an_error_that_names_the_overlay() {
        let work = std::env::temp_dir().join(format!("ae-s18a5-{}", std::process::id()));
        std::fs::create_dir_all(&work).expect("a work folder");
        let error = overlay_pictures(&[text_overlay(" \n\t ")], &work, (1280, 720))
            .expect_err("a text without a word draws nothing");
        assert_eq!(
            error.to_string(),
            BatchError::Sequence(
                "the text of the overlay 7 of the sequence draws nothing: \
                 check its content and its template"
                    .into()
            )
            .to_string()
        );
        assert!(matches!(error, BatchError::Sequence(_)));
        let pictures = overlay_pictures(&[text_overlay("Título")], &work, (1280, 720))
            .expect("a text with a word gives a picture");
        let picture = &pictures[&ae_core::ops::OpId(7)];
        assert!(picture.is_file());
        std::fs::remove_dir_all(&work).expect("the work folder removed");
    }
}
