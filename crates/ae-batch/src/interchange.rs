//! The edit of one video as a file for another editor: FCPXML, CMX 3600
//! EDL or Premiere XML (ADR 0022, items 1 to 6).

use std::path::Path;

use ae_core::project::MediaAsset;
use ae_core::time::FrameRate;
use ae_export::{ExportError, ExportSettings};
use ae_interop::{timecode_to_frames, write, Format, Program};
use ae_media::MediaError;

use crate::pipeline::{AssetEdits, BatchError};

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
