//! The treated voice for the preview, on the source timeline, and the
//! loudness the meter shows while it plays.
//!
//! The preview plays the picture of the proxy with this sound beside it:
//! the stages that do not depend on the cuts (high-pass filter,
//! DeepFilterNet, equaliser, compressor) and the gain and limiter of the
//! export, with the gain measured on the whole source instead of the cut
//! result. A new cut changes nothing here, so nothing is rendered again.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use ae_analysis::measure_loudness;
use ae_media::{capture_stdout, write_atomically};
use ae_store::{cache_key, cache_path};
use ae_tasks::CancelToken;
use serde::{Deserialize, Serialize};

use crate::chain::{finishing_filters, normalization_gain, VoiceChain, TO_STEREO};
use crate::loudness::{integrated_lufs, measure_graph, MEASURE_FILTERS};
use crate::prepare::PrepareError;

/// Part of the cache key: bump when the preview changes.
pub const PREVIEW_VERSION: u32 = 1;

/// Cache folder of the previews.
const CACHE_KIND: &str = "voice-preview";

/// Interval of the loudness curves, in milliseconds.
pub const CURVE_STEP_MS: u32 = 100;

/// Samples per curve point at 48 kHz.
const CURVE_SAMPLES: u32 = 4800;

/// Quietest level the curves keep, in LUFS.
const FLOOR_LUFS: f32 = -70.0;

/// What the meter needs, and where the treated voice is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoicePreview {
    /// The treated voice, AAC in MP4, mono.
    pub audio: PathBuf,
    /// Gain of the normalisation, in dB.
    pub gain_db: f64,
    /// Integrated loudness of the voice as recorded and as treated, in LUFS.
    pub before_lufs: Option<f64>,
    pub after_lufs: Option<f64>,
    /// Momentary loudness every [`CURVE_STEP_MS`], from the start of the
    /// source, in LUFS (at least [`FLOOR_LUFS`]).
    pub before: Vec<f32>,
    pub after: Vec<f32>,
}

/// Where the preview of `prepared` with `chain` is kept.
pub fn preview_paths(cache_root: &Path, prepared: &Path, chain: &VoiceChain) -> (PathBuf, PathBuf) {
    let params = format!(
        "prepared={};chain={}",
        prepared.display(),
        serde_json::to_string(chain).unwrap_or_default()
    );
    let key = cache_key("", CACHE_KIND, PREVIEW_VERSION, &params);
    (
        cache_path(cache_root, CACHE_KIND, &key, "m4a"),
        cache_path(cache_root, CACHE_KIND, &key, "json"),
    )
}

/// The preview, if it was already rendered.
pub fn cached_preview(
    cache_root: &Path,
    prepared: &Path,
    chain: &VoiceChain,
) -> Option<VoicePreview> {
    let (audio, meta) = preview_paths(cache_root, prepared, chain);
    if !audio.is_file() {
        return None;
    }
    let text = std::fs::read_to_string(meta).ok()?;
    serde_json::from_str(&text).ok()
}

/// Reads the momentary loudness `ebur128` printed for each block.
fn parse_curve(output: &str) -> Vec<f32> {
    output
        .lines()
        .filter_map(|line| line.trim().strip_prefix("lavfi.r128.M="))
        .map(|value| {
            value
                .trim()
                .parse::<f32>()
                .ok()
                .filter(|value| value.is_finite())
                .map_or(FLOOR_LUFS, |value| value.max(FLOOR_LUFS))
        })
        .collect()
}

/// Filters that print the momentary loudness every [`CURVE_STEP_MS`] of a
/// mono sound, as a player hears it on two speakers.
fn curve_filters() -> String {
    format!(
        "asetnsamples=n={CURVE_SAMPLES}:p=0,ebur128=metadata=1:dualmono=true,\
         ametadata=mode=print:key=lavfi.r128.M:file=-"
    )
}

/// What [`render_preview`] works on.
#[derive(Debug, Clone, Copy)]
pub struct PreviewRequest<'a> {
    pub ffmpeg: &'a Path,
    /// The source, for the loudness of the voice as recorded.
    pub original: &'a Path,
    pub audio_stream: u32,
    /// The voice after the high-pass filter and DeepFilterNet.
    pub prepared: &'a Path,
    pub chain: &'a VoiceChain,
    pub cache_root: &'a Path,
}

/// Renders the preview of the voice of `original` (stream `audio_stream`),
/// prepared as `prepared`, through `chain`. Three passes over the sound
/// alone, after one over the prepared voice for the compressor threshold:
/// the loudness of the original, the loudness of the shaped voice (for the
/// gain) and the render with its curve.
pub fn render_preview(
    request: &PreviewRequest<'_>,
    cancel: &CancelToken,
) -> Result<VoicePreview, PrepareError> {
    let PreviewRequest {
        ffmpeg,
        original,
        audio_stream,
        prepared,
        chain,
        cache_root,
    } = *request;
    // The compressor threshold follows the voice as recorded, as in the export.
    let voice_lufs = integrated_lufs(&measure_loudness(ffmpeg, prepared, 0, cancel)?);
    let (audio, meta) = preview_paths(cache_root, prepared, chain);
    let shaping = chain.shaping_filters(voice_lufs);
    let join = |first: &str, second: &str| match (first.is_empty(), second.is_empty()) {
        (true, _) => second.to_owned(),
        (_, true) => first.to_owned(),
        _ => format!("{first},{second}"),
    };

    // The original, decoded like the analyses do.
    let mut args: Vec<OsString> = vec!["-i".into(), original.into()];
    let before_filter = format!(
        "aresample=48000:async=1:first_pts=0,aformat=channel_layouts=mono,{}",
        curve_filters()
    );
    args.extend(
        [
            "-map",
            &format!("0:a:{audio_stream}"),
            "-vn",
            "-af",
            &before_filter,
            "-f",
            "null",
            "-",
        ]
        .map(OsString::from),
    );
    let before_text = String::from_utf8_lossy(&capture_stdout(ffmpeg, args, cancel)?).into_owned();
    let before = parse_curve(&before_text);
    let before_lufs = integrated_of(&before);

    // The gain that brings the shaped voice to the target.
    let graph_file = audio.with_extension("graph.txt");
    if let Some(parent) = graph_file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(
        &graph_file,
        format!(
            "[0:a]{}[m]",
            join(&join(&shaping, TO_STEREO), MEASURE_FILTERS)
        ),
    )?;
    let measured = measure_graph(ffmpeg, &[prepared], &graph_file, "m", cancel);
    let _ = std::fs::remove_file(&graph_file);
    let gain_db = normalization_gain(chain.target_lufs(), integrated_lufs(&measured?));

    // The render, mono, and its curve. One channel of the stereo export, not
    // a downmix: FFmpeg's downmix of two equal channels is 3 dB louder, and
    // the player sends this mono sound to both speakers, as the export does.
    let finishing = finishing_filters(gain_db);
    let graph = format!(
        "[0:a]{},pan=mono|c0=c0,asplit=2[enc][m];[m]{}[curve]",
        join(&shaping, &finishing),
        curve_filters()
    );
    std::fs::write(&graph_file, graph)?;
    let curve = write_atomically(&audio, |part| -> Result<String, PrepareError> {
        let mut args: Vec<OsString> = vec!["-y".into(), "-i".into(), prepared.into()];
        args.push("-/filter_complex".into());
        args.push(graph_file.clone().into());
        args.extend(
            [
                "-map",
                "[enc]",
                "-c:a",
                "aac",
                "-b:a",
                "128k",
                "-f",
                "mp4",
                "-movflags",
                "+faststart",
            ]
            .map(OsString::from),
        );
        args.push(part.into());
        args.extend(["-map", "[curve]", "-f", "null", "-"].map(OsString::from));
        let output = capture_stdout(ffmpeg, args, cancel)?;
        Ok(String::from_utf8_lossy(&output).into_owned())
    });
    let _ = std::fs::remove_file(&graph_file);
    let after = parse_curve(&curve?);
    let preview = VoicePreview {
        audio,
        gain_db,
        before_lufs,
        after_lufs: integrated_of(&after),
        before,
        after,
    };
    let text = serde_json::to_string(&preview)
        .map_err(|error| PrepareError::Io(std::io::Error::other(error)))?;
    write_atomically(&meta, |part| -> Result<(), PrepareError> {
        std::fs::write(part, text.as_bytes())?;
        Ok(())
    })?;
    Ok(preview)
}

/// Integrated loudness of a momentary curve with the gating of BS.1770:
/// blocks below -70 LUFS and then those 10 LU below the mean are left out.
/// Close to `ebur128`'s own (the blocks here do not overlap); for display.
fn integrated_of(curve: &[f32]) -> Option<f64> {
    let energy = |lufs: f32| 10f64.powf((f64::from(lufs) + 0.691) / 10.0);
    let loudness = |sum: f64, count: usize| -0.691 + 10.0 * (sum / count as f64).log10();
    let gated: Vec<f64> = curve
        .iter()
        .filter(|&&lufs| lufs > FLOOR_LUFS)
        .map(|&lufs| energy(lufs))
        .collect();
    if gated.is_empty() {
        return None;
    }
    let relative = loudness(gated.iter().sum(), gated.len()) - 10.0;
    let kept: Vec<f64> = gated
        .into_iter()
        .filter(|&value| -0.691 + 10.0 * value.log10() > relative)
        .collect();
    (!kept.is_empty()).then(|| loudness(kept.iter().sum(), kept.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_curve_reads_the_momentary_values_in_order() {
        let text = "frame:0 pts:0 pts_time:0\nlavfi.r128.M=-120.7\nframe:1 pts:4800 pts_time:0.1\nlavfi.r128.M=-23.25\nlavfi.r128.M=nan\n";
        assert_eq!(parse_curve(text), vec![-70.0, -23.25, -70.0]);
    }

    #[test]
    fn a_steady_curve_integrates_to_its_level() {
        let curve = vec![-20.0; 50];
        let integrated = integrated_of(&curve).unwrap();
        assert!((integrated + 20.0).abs() < 1e-6, "{integrated}");
        assert_eq!(integrated_of(&[-70.0; 10]), None);
        // Quiet blocks 10 LU below are gated out.
        let mut mixed = vec![-20.0; 50];
        mixed.extend(vec![-40.0; 50]);
        assert!((integrated_of(&mixed).unwrap() + 20.0).abs() < 1e-6);
    }
}
