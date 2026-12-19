//! The edit of one video, or the sequence of the project, as a file for
//! another editor: FCPXML, CMX 3600 EDL or Premiere XML (ADR 0022, items 1
//! to 6; ADR 0025, item 21).

use std::path::{Path, PathBuf};

use ae_core::project::MediaAsset;
use ae_core::sequence::transition_windows;
use ae_core::time::FrameRate;
use ae_core::timemap::TimeMap;
use ae_export::{ExportError, ExportSettings};
use ae_interop::{
    sequence_events, timecode_to_frames, write, write_edit, Edit, Format, Program, Source,
    Transition,
};
use ae_media::MediaError;
use ae_store::ProjectStore;

use crate::pipeline::{read_edits, AssetEdits, BatchError};
use crate::sequence::sequence_format;

/// The edited program of `asset` in `format`. Only the cuts go in: the
/// rest of the edit is the export's (item 2). The frames kept are those
/// the export keeps, at the rate of the original export plan (item 3), and
/// the source timecode comes from the file (item 4).
pub fn interchange(
    ffprobe: &Path,
    asset: &MediaAsset,
    edits: &AssetEdits,
    format: Format,
) -> Result<String, BatchError> {
    let video = asset.probe.video.as_ref().ok_or(MediaError::NoVideo)?;
    let plan = ExportSettings::default()
        .plan(&asset.probe, &asset.flags)
        .ok_or(ExportError::InvalidFrameRate)?;
    let rate = FrameRate::try_from(plan.frame_rate)
        .map_err(|error| ExportError::Validation(error.to_string()))?;
    let source = Path::new(&asset.original_path);
    let start_frame = match ae_media::start_timecode(ffprobe, source)? {
        Some(timecode) => timecode_to_frames(&timecode, rate)?,
        None => 0,
    };
    let spans = edits.cuts.kept_frames(rate);
    let (width, height) = video.display_size();
    let audio = asset.probe.audio.first();
    let stem = source.file_stem().map_or_else(
        || "vídeo".into(),
        |stem| stem.to_string_lossy().into_owned(),
    );
    let name = format!("{stem} (editado)");
    let program = Program {
        name: &name,
        source,
        rate,
        source_frames: rate.round_to_frame(asset.probe.duration),
        width,
        height,
        audio_channels: audio.map_or(0, |audio| audio.channels),
        audio_rate: audio.map_or(48_000, |audio| audio.sample_rate),
        start_frame,
        spans: &spans,
    };
    Ok(write(format, &program)?)
}

/// A source of the sequence, owned until the file is written.
struct SequenceSource {
    path: PathBuf,
    rate: FrameRate,
    frames: i64,
    width: u32,
    height: u32,
    audio_channels: u16,
    audio_rate: u32,
    start_frame: i64,
}

/// `asset` as a source of an edit at `rate`: its own rate is the one of its
/// export plan, as for one video, and its frames and start timecode are
/// counted at `rate`.
fn sequence_source(
    ffprobe: &Path,
    asset: &MediaAsset,
    rate: FrameRate,
) -> Result<SequenceSource, BatchError> {
    let video = asset.probe.video.as_ref().ok_or(MediaError::NoVideo)?;
    let plan = ExportSettings::default()
        .plan(&asset.probe, &asset.flags)
        .ok_or(ExportError::InvalidFrameRate)?;
    let native = FrameRate::try_from(plan.frame_rate)
        .map_err(|error| ExportError::Validation(error.to_string()))?;
    let path = PathBuf::from(&asset.original_path);
    // Read at the rate of the source, then counted at the rate of the edit.
    let start_frame = match ae_media::start_timecode(ffprobe, &path)? {
        Some(timecode) => {
            let frame = timecode_to_frames(&timecode, native)?;
            native
                .frame_start(frame)
                .map_or(0, |start| rate.round_to_frame(start))
        }
        None => 0,
    };
    let (width, height) = video.display_size();
    let audio = asset.probe.audio.first();
    Ok(SequenceSource {
        path,
        rate: native,
        frames: rate.round_to_frame(asset.probe.duration),
        width,
        height,
        audio_channels: audio.map_or(0, |audio| audio.channels),
        audio_rate: audio.map_or(48_000, |audio| audio.sample_rate),
        start_frame,
    })
}

/// The sequence of the project in `format` (ADR 0025, item 21): one event
/// per stretch each clip keeps, at the rate of the sequence, with the same
/// frames as the export of the sequence. Like the file of one video, only
/// the cuts go in.
pub fn sequence_interchange(
    ffprobe: &Path,
    store: &ProjectStore,
    sounds: &ae_effects::Catalog,
    cache: &Path,
    format: Format,
) -> Result<String, BatchError> {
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
    let sequence_format = sequence_format(store, Some(first))?
        .ok_or_else(|| BatchError::Sequence("the first clip has no picture".into()))?;
    let rate = sequence_format
        .rate()
        .and_then(|rate| FrameRate::try_from(rate).ok())
        .ok_or(ExportError::InvalidFrameRate)?;
    // The sources in the order the clips first use them, each with the
    // time map of its cuts.
    let mut used: Vec<(&MediaAsset, SequenceSource, TimeMap)> = Vec::new();
    let mut clips: Vec<(usize, TimeMap)> = Vec::new();
    for clip in &sequence.clips {
        let asset = asset_of(clip.asset_id)?;
        let index = match used.iter().position(|(known, _, _)| known.id == asset.id) {
            Some(index) => index,
            None => {
                let cuts = read_edits(store, asset, sounds, cache)?.cuts;
                used.push((asset, sequence_source(ffprobe, asset, rate)?, cuts));
                used.len() - 1
            }
        };
        clips.push((index, used[index].2.within(clip.source)));
    }
    let clip_maps: Vec<(usize, &TimeMap)> =
        clips.iter().map(|(index, map)| (*index, map)).collect();
    let events = sequence_events(&clip_maps, rate);
    // The transitions, with the windows of the export, on the first event
    // of the clip each one enters (ADR 0030, item 14).
    let kept: Vec<Vec<ae_core::timemap::FrameSpan>> =
        clips.iter().map(|(_, map)| map.kept_frames(rate)).collect();
    let frames: Vec<i64> = kept
        .iter()
        .map(|spans| spans.iter().map(|span| span.end - span.start).sum())
        .collect();
    let entries: Vec<_> = sequence.clips.iter().map(|clip| clip.entry).collect();
    let mut first_event = 0;
    let mut transitions = Vec::new();
    for (window, spans) in transition_windows(&entries, &frames, rate)
        .into_iter()
        .zip(&kept)
    {
        if let Some(window) = window {
            transitions.push(Transition {
                event: first_event,
                kind: window.kind,
                before: window.before,
                after: window.after,
            });
        }
        first_event += spans.len();
    }
    let sources: Vec<Source<'_>> = used
        .iter()
        .map(|(_, source, _)| Source {
            path: &source.path,
            rate: source.rate,
            frames: source.frames,
            width: source.width,
            height: source.height,
            audio_channels: source.audio_channels,
            audio_rate: source.audio_rate,
            start_frame: source.start_frame,
        })
        .collect();
    let name = store.project()?.name;
    Ok(write_edit(
        format,
        &Edit {
            name: &name,
            rate,
            width: sequence_format.width,
            height: sequence_format.height,
            sources: &sources,
            events: &events,
            transitions: &transitions,
        },
    )?)
}
