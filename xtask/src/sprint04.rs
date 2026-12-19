//! Acceptance measurements of Sprint 4 (subtitles).

use std::collections::{BTreeSet, HashSet};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use ae_core::ops::{OpKind, OpState, Operation, SourceRange};
use ae_core::time::{FrameRate, Micros};
use ae_core::timemap::{FrameSpan, TimeMap};
use ae_export::{export_edited, Edits, ExportRequest, Subtitles};
use ae_media::{available_h264_encoders, classify, plan_transcode, probe};
use ae_subtitles::{
    builtin_fonts, builtin_template, builtin_templates, Canvas, Caption, CaptionWord, Engine,
    Scene, Template, BUILTIN_FONT_FILES,
};
use ae_tasks::CancelToken;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::accept::Metric;
use crate::sprint01::{build_cli, long_source, run_ae, FlowStep};

/// Instants of the parity scene (output time, microseconds): entries,
/// highlights, word-by-word steps and exits of both blocks.
const PARITY_TIMES_US: [i64; 12] = [
    1_000_000, 1_030_000, 1_090_000, 1_500_000, 1_950_000, 2_600_000, 3_100_000, 3_950_000,
    4_200_000, 4_700_000, 5_300_000, 5_980_000,
];

fn word(text: &str, start_ms: i64, end_ms: i64) -> CaptionWord {
    CaptionWord {
        text: text.into(),
        start_us: start_ms * 1000,
        end_us: end_ms * 1000,
    }
}

/// Two blocks in pt-BR with accents: the first on two lines, the second on one.
fn parity_scene(template: Template) -> Scene {
    let first = Caption {
        start_us: 1_000_000,
        end_us: 4_000_000,
        lines: vec![
            vec![
                word("Olá,", 1000, 1300),
                word("pessoal,", 1300, 1800),
                word("sejam", 1900, 2200),
                word("bem-vindos", 2200, 2800),
            ],
            vec![
                word("à", 2800, 2900),
                word("edição", 2900, 3300),
                word("de", 3300, 3400),
                word("vídeo!", 3400, 3900),
            ],
        ],
        style: None,
    };
    let second = Caption {
        start_us: 4_100_000,
        end_us: 6_000_000,
        lines: vec![vec![
            word("Isso", 4100, 4500),
            word("muda", 4500, 5000),
            word("tudo", 5000, 5900),
        ]],
        style: None,
    };
    Scene {
        template,
        captions: vec![first, second],
    }
}

/// Builds the WebAssembly module of the subtitle engine.
pub(crate) fn build_wasm(root: &Path) -> Result<std::path::PathBuf> {
    let status = Command::new(env!("CARGO"))
        .args(["build", "--quiet", "--release", "-p", "ae-subtitles"])
        .args(["--target", "wasm32-unknown-unknown"])
        .current_dir(root)
        .status()
        .context("failed to start cargo")?;
    if !status.success() {
        bail!("the wasm build of ae-subtitles failed");
    }
    Ok(root.join("target/wasm32-unknown-unknown/release/ae_subtitles.wasm"))
}

/// S4-paridade: every built-in template, at entry, highlight, word-by-word
/// and exit instants, drawn by the native and the WebAssembly builds.
fn parity_metric(root: &Path, work: &Path) -> Result<Metric> {
    parity_of(root, work, "S4-paridade", |_| true)
}

/// The parity measurement on the built-in templates `wanted` accepts.
pub(crate) fn parity_of(
    root: &Path,
    work: &Path,
    id: &str,
    wanted: impl Fn(&str) -> bool,
) -> Result<Metric> {
    let metric_id = id;
    let wasm = build_wasm(root)?;
    let (width, height) = (1080u32, 1920u32);
    let mut engine = Engine::new(builtin_fonts());
    let mut frames = 0usize;
    let mut drawn = 0usize;
    let mut different = 0usize;
    let mut differing_frames = Vec::new();
    for template in builtin_templates() {
        if !wanted(&template.id) {
            continue;
        }
        let id = template.id.clone();
        let scene = parity_scene(template);
        let dir = work.join(format!("paridade-{id}"));
        fs::create_dir_all(&dir)?;
        let scene_file = dir.join("cena.json");
        fs::write(&scene_file, serde_json::to_vec(&scene)?)?;
        let output = Command::new("node")
            .arg(root.join("xtask/scripts/subtitle-scene.mjs"))
            .arg(&wasm)
            .arg(&scene_file)
            .args([width.to_string(), height.to_string()])
            .arg(&dir)
            .args(
                BUILTIN_FONT_FILES
                    .iter()
                    .map(|f| root.join("assets/fonts").join(f)),
            )
            .arg("--")
            .args(PARITY_TIMES_US.iter().map(i64::to_string))
            .output()
            .context("failed to run node")?;
        if !output.status.success() {
            bail!(
                "the wasm render of {id} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        for at in PARITY_TIMES_US {
            let mut canvas = Canvas::new(width, height);
            engine.render_scene(&scene, at, &mut canvas);
            let native = canvas.pixels();
            let from_wasm = fs::read(dir.join(format!("{at}.rgba")))?;
            if from_wasm.len() != native.len() {
                bail!("{id} at {at} us: frame sizes differ");
            }
            let ink = native
                .chunks_exact(4)
                .zip(from_wasm.chunks_exact(4))
                .filter(|(a, b)| a[3] > 0 || b[3] > 0)
                .count();
            let differ = native
                .chunks_exact(4)
                .zip(from_wasm.chunks_exact(4))
                .filter(|(a, b)| a != b)
                .count();
            frames += 1;
            drawn += ink;
            different += differ;
            if differ > 0 {
                differing_frames.push(format!("{id}@{}ms", at / 1000));
            }
        }
    }
    Ok(Metric {
        id: metric_id.into(),
        description:
            "pixels that differ between native and wasm, all templates and animation instants"
                .into(),
        value: different as f64,
        unit: "pixels".into(),
        target: "= 0, and something drawn".into(),
        pass: different == 0 && drawn > 0,
        note: Some(if differing_frames.is_empty() {
            format!("{frames} frames at {width}x{height}, {drawn} drawn pixels, all identical")
        } else {
            format!(
                "{different} of {drawn} drawn pixels differ, in {}",
                differing_frames.join(", ")
            )
        }),
    })
}

/// Words of the dense scenes, in pt-BR with accents.
const WORDS: [&str; 12] = [
    "Legenda",
    "na",
    "prévia",
    "igual",
    "à",
    "exportação",
    "quadro",
    "por",
    "quadro",
    "sem",
    "atraso",
    "nenhum",
];

/// One block per second of output, from 0 to `blocks` s: three words of
/// 300 ms each, then 100 ms without subtitles. Every word changes the
/// picture (highlight, word by word), the worst case for the frame cache.
fn dense_scene(template: Template, blocks: i64) -> Scene {
    let captions = (0..blocks)
        .map(|block| {
            let start = block * 1_000_000;
            let words = (0..3)
                .map(|index| CaptionWord {
                    text: WORDS[((block * 3 + index) % 12) as usize].into(),
                    start_us: start + index * 300_000,
                    end_us: start + (index + 1) * 300_000,
                })
                .collect();
            Caption {
                start_us: start,
                end_us: start + 900_000,
                lines: vec![words],
                style: None,
            }
        })
        .collect();
    Scene { template, captions }
}

/// The source of the preview measurements: 24 s of flat grey at 1080p30,
/// so what differs between preview and export is the subtitle.
fn flat_source(root: &Path) -> Result<PathBuf> {
    let dir = root.join("target/accept/cache");
    let source = dir.join("cinza-24s-1080p.mp4");
    if source.exists() {
        return Ok(source);
    }
    fs::create_dir_all(&dir)?;
    let part = dir.join("cinza-24s-1080p.part.mp4");
    let status = Command::new("ffmpeg")
        .args(["-hide_banner", "-v", "error", "-nostdin", "-y"])
        .args([
            "-f",
            "lavfi",
            "-i",
            "color=c=0x505050:size=1920x1080:rate=30",
        ])
        .args(["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"])
        .args(["-t", "24", "-c:v", "libx264", "-preset", "ultrafast"])
        .args(["-crf", "18", "-pix_fmt", "yuv420p", "-g", "60"])
        .args(["-c:a", "aac", "-b:a", "128k"])
        .arg(&part)
        .status()
        .context("failed to start ffmpeg")?;
    if !status.success() {
        bail!("could not generate the flat source");
    }
    fs::rename(&part, &source)?;
    Ok(source)
}

/// Cuts of the preview measurements: their joins land at 4, 9 and 14 s of
/// output, where blocks start.
fn preview_cuts() -> Vec<SourceRange> {
    [(4_000, 5_000), (10_000, 12_000), (17_000, 18_500)]
        .iter()
        .map(|&(start, end)| SourceRange::new(Micros::from_millis(start), Micros::from_millis(end)))
        .collect()
}

/// Output frames compared between preview and export: the first frame of
/// a block after each join (120, 270, 420), of other blocks, and the
/// frames where a new word appears and takes the highlight. In each one
/// the picture differs from the frame before, so a preview one frame off
/// cannot pass.
const SAMPLE_OUTPUT_FRAMES: [i64; 20] = [
    120, 270, 420, 30, 60, 180, 330, 480, 69, 78, 159, 168, 249, 258, 309, 318, 399, 408, 459, 468,
];

/// Largest difference, on any channel, for two pixels to count as equal:
/// the H.264 export is 4:2:0, so colour is shared by 2x2 pixels and the
/// edges of the letters cannot match a full-resolution picture exactly.
pub(crate) const PIXEL_TOLERANCE: u8 = 32;
/// S4-A1: at most this fraction of the pixels of a frame may differ.
pub(crate) const MAX_DIFFERENT: f64 = 0.005;

/// Source frame shown at output frame `output`, if the output has it.
fn source_frame(kept: &[FrameSpan], mut output: i64) -> Option<i64> {
    for span in kept {
        let length = span.end - span.start;
        if output < length {
            return Some(span.start + output);
        }
        output -= length;
    }
    None
}

/// Output frame of source frame `source`, if it is kept.
pub(crate) fn output_frame(kept: &[FrameSpan], source: i64) -> Option<i64> {
    let mut before = 0;
    for span in kept {
        if source < span.start {
            return None;
        }
        if source < span.end {
            return Some(before + source - span.start);
        }
        before += span.end - span.start;
    }
    None
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProbeSpan {
    start: i64,
    end: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProbeSkip {
    start_us: i64,
    end_us: i64,
}

/// `CaptionsProbeConfig` of apps/desktop/src-tauri/src/probe.rs.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CaptionsProbeConfig {
    media_path: PathBuf,
    duration_ms: i64,
    frame_rate: (i64, i64),
    width: u32,
    height: u32,
    scene: String,
    kept_frames: Vec<ProbeSpan>,
    skips: Vec<ProbeSkip>,
    samples: Vec<i64>,
    play_from_us: i64,
    play_ms: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProbeSample {
    source_frame: i64,
    at_us: Option<i64>,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    pixels: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProbePlayback {
    media_times: Vec<f64>,
    drawn_at_us: Vec<Option<i64>>,
    render_ms: Vec<f64>,
    dropped_video_frames: u64,
    layer: bool,
    long_tasks: Vec<(f64, f64)>,
    raf_intervals: Vec<f64>,
    focused: (bool, bool),
    visible: (bool, bool),
}

#[derive(Deserialize)]
struct ProbeReport {
    error: Option<String>,
    #[serde(default)]
    samples: Vec<ProbeSample>,
    #[serde(default)]
    passes: Vec<ProbePlayback>,
}

pub(crate) fn decode_base64(text: &str) -> Result<Vec<u8>> {
    let value = |c: u8| -> Result<u32> {
        Ok(match c {
            b'A'..=b'Z' => u32::from(c - b'A'),
            b'a'..=b'z' => u32::from(c - b'a') + 26,
            b'0'..=b'9' => u32::from(c - b'0') + 52,
            b'+' => 62,
            b'/' => 63,
            _ => bail!("not base64: {c}"),
        })
    };
    let bytes: Vec<u8> = text.bytes().filter(|&c| c != b'=').collect();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    for chunk in bytes.chunks(4) {
        let mut word = 0u32;
        for (index, &c) in chunk.iter().enumerate() {
            word |= value(c)? << (18 - 6 * index);
        }
        let [_, a, b, c] = word.to_be_bytes();
        out.extend_from_slice(&[a, b, c][..chunk.len().saturating_sub(1)]);
    }
    Ok(out)
}

/// Decodes the frames `wanted` (output indices) of `video` as RGB.
pub(crate) fn decode_frames(
    video: &Path,
    wanted: &BTreeSet<i64>,
    size: usize,
) -> Result<Vec<Vec<u8>>> {
    let select = wanted
        .iter()
        .map(|frame| format!("eq(n\\,{frame})"))
        .collect::<Vec<_>>()
        .join("+");
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-v", "error", "-nostdin", "-i"])
        .arg(video)
        .args([
            "-vf",
            &format!("select='{select}'"),
            "-fps_mode",
            "passthrough",
        ])
        .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"])
        .stdin(Stdio::null())
        .output()
        .context("failed to start ffmpeg")?;
    if !output.status.success() {
        bail!("ffmpeg: {}", String::from_utf8_lossy(&output.stderr));
    }
    let frames: Vec<Vec<u8>> = output
        .stdout
        .chunks_exact(size)
        .map(<[u8]>::to_vec)
        .collect();
    if frames.len() != wanted.len() {
        bail!("{} frames decoded, {} wanted", frames.len(), wanted.len());
    }
    Ok(frames)
}

/// Fraction of the pixels of `frame` (RGB, `width` wide) that differ by
/// more than the tolerance from the preview `sample` laid over `background`.
fn different_fraction(
    frame: &[u8],
    width: usize,
    sample: &ProbeSample,
    rgba: &[u8],
    background: [u8; 3],
) -> f64 {
    let pixels = frame.len() / 3;
    let mut different = 0usize;
    for (index, got) in frame.chunks_exact(3).enumerate() {
        let (x, y) = (index % width, index / width);
        let mut expected = background;
        let inside = x >= sample.x
            && y >= sample.y
            && x < sample.x + sample.width
            && y < sample.y + sample.height;
        if inside {
            let at = ((y - sample.y) * sample.width + (x - sample.x)) * 4;
            let alpha = u32::from(rgba[at + 3]);
            for channel in 0..3 {
                let over = u32::from(rgba[at + channel]) * alpha
                    + u32::from(background[channel]) * (255 - alpha);
                expected[channel] = ((over + 127) / 255) as u8;
            }
        }
        if (0..3).any(|channel| got[channel].abs_diff(expected[channel]) > PIXEL_TOLERANCE) {
            different += 1;
        }
    }
    different as f64 / pixels as f64
}

pub(crate) fn percentile(values: &[f64], fraction: f64) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    match sorted.len() {
        0 => 0.0,
        n => sorted[((n - 1) as f64 * fraction).round() as usize],
    }
}

/// S4-A1 and S4-A4, in the built app: its player plays the proxy of the
/// flat source with the cuts, and its subtitle layer draws the scene the
/// export burns in. The layer is captured at 20 frames and compared with
/// the decoded export; then 15 s are played across the joins.
/// S4-A1 and S4-A4 with the subtitles of the built-in template `template_id`
/// (the Sprint 4 acceptance uses the highlight, which redraws when the word
/// changes; Sprint 5 adds a pass with the pop of social-media).
pub(crate) fn preview_metrics(
    ae: &Path,
    root: &Path,
    data: &Path,
    work: &Path,
    template_id: &str,
) -> Result<Vec<Metric>> {
    let source = flat_source(root)?;
    let (ffmpeg, ffprobe) = (Path::new("ffmpeg"), Path::new("ffprobe"));
    let info = probe(ffprobe, &source)?;
    let flags = classify(&info, &source);
    let plan = plan_transcode(&info, &flags, u32::MAX).context("the source has no picture")?;
    let rate = FrameRate::try_from(plan.frame_rate)?;
    let (width, height) = (plan.width, plan.height);
    let cuts = preview_cuts();
    let map = TimeMap::from_cuts(info.duration, &cuts);
    let kept = map.kept_frames(rate);
    let blocks = map.output_duration().0 / 1_000_000 - 1;
    let template =
        builtin_template(template_id).with_context(|| format!("no {template_id} template"))?;
    let scene = dense_scene(template, blocks);

    // The export, through the library, as the app makes it.
    let encoders = available_h264_encoders(ffmpeg);
    let exported = work.join("previa-vs-exportacao.mp4");
    let fonts = builtin_fonts();
    let request = ExportRequest {
        ffmpeg,
        ffprobe,
        input: &source,
        output: &exported,
        info: &info,
        flags: &flags,
        voice_track: 0,
        encoders: &encoders,
        settings: ae_export::ExportSettings::default(),
    };
    let edits = Edits {
        framing: None,
        cuts: &map,
        gains: &[],
        subtitles: Some(Subtitles {
            scene: &scene,
            fonts: &fonts,
        }),
        sound: None,
        voice: None,
        effects: None,
        overlays: &[],
        bumpers: Default::default(),
    };
    export_edited(&request, &edits, &CancelToken::new(), |_| {})?;

    // The probe in the app, on the proxy the app would play.
    let proxy = work.join("previa-proxy.mp4");
    run_ae(
        ae,
        &[
            OsString::from("proxy"),
            source.clone().into(),
            proxy.clone().into(),
        ],
    )?;
    let samples: Vec<i64> = SAMPLE_OUTPUT_FRAMES
        .iter()
        .map(|&frame| source_frame(&kept, frame).context("a sample is past the output"))
        .collect::<Result<_>>()?;
    let ratio = rate.as_rational();
    let config = CaptionsProbeConfig {
        media_path: proxy,
        duration_ms: info.duration.0 / 1000,
        frame_rate: (ratio.num(), ratio.den()),
        width,
        height,
        scene: serde_json::to_string(&scene)?,
        kept_frames: kept
            .iter()
            .map(|span| ProbeSpan {
                start: span.start,
                end: span.end,
            })
            .collect(),
        skips: cuts
            .iter()
            .map(|cut| ProbeSkip {
                start_us: cut.start.0,
                end_us: cut.end.0,
            })
            .collect(),
        samples: samples.clone(),
        play_from_us: 2_000_000,
        play_ms: 15_000,
    };
    let config_file = work.join("sonda-legendas.json");
    fs::write(&config_file, serde_json::to_vec_pretty(&config)?)?;
    let report = crate::sprint00::run_probe_with(
        root,
        data,
        &work.join("sonda-legendas-relatorio.json"),
        &[("PARECEREDIT_PROBE_CAPTIONS", config_file.as_os_str())],
    )?;
    let report: ProbeReport = serde_json::from_str(&report).context("the captions probe report")?;
    if let Some(error) = report.error {
        bail!("captions probe: {error}");
    }
    if report.samples.len() != samples.len() {
        bail!(
            "{} of {} samples captured",
            report.samples.len(),
            samples.len()
        );
    }

    // S4-A1: each captured frame against the same frame of the export, and
    // against the frame before it (the control).
    let wanted: BTreeSet<i64> = SAMPLE_OUTPUT_FRAMES
        .iter()
        .flat_map(|&frame| [frame, frame - 1])
        .collect();
    let (w, h) = (width as usize, height as usize);
    let frames = decode_frames(&exported, &wanted, w * h * 3)?;
    let frame_of = |output: i64| -> Result<&[u8]> {
        let index = wanted
            .iter()
            .position(|&frame| frame == output)
            .with_context(|| format!("output frame {output} was not decoded"))?;
        Ok(&frames[index])
    };
    // The grey of the export where nothing is drawn: a corner of a frame.
    let corner = frame_of(SAMPLE_OUTPUT_FRAMES[0])?;
    let background = [corner[0], corner[1], corner[2]];
    let mut aligned = Vec::new();
    let mut shifted = Vec::new();
    let mut late = Vec::new();
    for (sample, &output) in report.samples.iter().zip(&SAMPLE_OUTPUT_FRAMES) {
        let expected_at = rate.frame_start(output).context("frame start")?.0;
        if sample.at_us != Some(expected_at)
            || output_frame(&kept, sample.source_frame) != Some(output)
        {
            late.push(format!(
                "output frame {output}: the layer showed {:?} us, expected {expected_at}",
                sample.at_us
            ));
        }
        let rgba = decode_base64(&sample.pixels)?;
        if rgba.len() != sample.width * sample.height * 4 {
            bail!(
                "sample of frame {output}: {} bytes for {}x{}",
                rgba.len(),
                sample.width,
                sample.height
            );
        }
        aligned.push(different_fraction(
            frame_of(output)?,
            w,
            sample,
            &rgba,
            background,
        ));
        shifted.push(different_fraction(
            frame_of(output - 1)?,
            w,
            sample,
            &rgba,
            background,
        ));
    }
    let worst = aligned.iter().copied().fold(0.0, f64::max);
    let control_caught = shifted
        .iter()
        .filter(|&&fraction| fraction > MAX_DIFFERENT)
        .count();
    let least_shifted = shifted.iter().copied().fold(f64::INFINITY, f64::min);
    let percents = |list: &[f64]| {
        list.iter()
            .map(|fraction| format!("{:.3}", fraction * 100.0))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let a1 = Metric {
        id: "S4-A1".into(),
        description: "pixels that differ between the preview layer of the app and the export, \
                      worst of 20 frames"
            .into(),
        value: worst * 100.0,
        unit: "% of the frame".into(),
        target: "<= 0.5, on the output frame the export shows".into(),
        pass: worst <= MAX_DIFFERENT && late.is_empty(),
        note: Some(format!(
            "{template_id} template, {blocks} blocks, cuts joining at 4, 9 and 14 s of output; \
             tolerance {PIXEL_TOLERANCE} per channel (4:2:0 export); per frame: {}; {}",
            percents(&aligned),
            if late.is_empty() {
                "every capture showed the output time of its own frame".to_owned()
            } else {
                late.join("; ")
            }
        )),
    };
    let control = Metric {
        id: "S4-A1-controle".into(),
        description: "the same captures against the export frame before: comparisons that \
                      fail, as they must"
            .into(),
        value: control_caught as f64,
        unit: "of 20".into(),
        target: "= 20 (a preview one frame off is caught)".into(),
        pass: control_caught == SAMPLE_OUTPUT_FRAMES.len(),
        note: Some(format!(
            "least difference one frame off: {:.3}% of the frame; per frame: {}",
            least_shifted * 100.0,
            percents(&shifted)
        )),
    };

    // S4-A4: the frames the video presented in each pass; the layer passes
    // count, the still ones tell what the machine drops on its own.
    let fps = ratio.num() as f64 / ratio.den() as f64;
    let mut worst_layer = f64::INFINITY;
    let mut worst_sync = f64::INFINITY;
    let mut fewest_redraws = usize::MAX;
    let mut lines = Vec::new();
    for (index, pass) in report.passes.iter().enumerate() {
        let (presented, expected) = presented_frames(pass, &kept, fps)?;
        let shown = expected
            .iter()
            .filter(|frame| presented.contains(frame))
            .count();
        let share = shown as f64 / expected.len().max(1) as f64;
        let missing: Vec<String> = expected
            .iter()
            .filter(|frame| !presented.contains(frame))
            .map(i64::to_string)
            .collect();
        let long_tasks = pass
            .long_tasks
            .iter()
            .map(|task| task.1)
            .fold(0.0, f64::max);
        if pass.layer {
            worst_layer = worst_layer.min(share);
            fewest_redraws = fewest_redraws.min(pass.render_ms.len());
            let drawn: HashSet<i64> = pass.drawn_at_us.iter().flatten().copied().collect();
            let in_sync = presented
                .iter()
                .filter_map(|&frame| output_frame(&kept, frame))
                .filter(|&output| {
                    rate.frame_start(output)
                        .is_some_and(|at| drawn.contains(&at.0))
                })
                .count();
            worst_sync = worst_sync.min(in_sync as f64 / presented.len().max(1) as f64);
        }
        lines.push(format!(
            "pass {} ({}): {shown} of {} ({:.1}%), {} dropped, missing [{}], {} redraws \
             (p95 {:.1} ms), {} long tasks (longest {long_tasks:.0} ms), animation frames \
             p95 {:.1} ms max {:.1} ms, focus {:?}, visible {:?}",
            index + 1,
            if pass.layer { "layer" } else { "still" },
            expected.len(),
            share * 100.0,
            pass.dropped_video_frames,
            missing.join(" "),
            pass.render_ms.len(),
            percentile(&pass.render_ms, 0.95),
            pass.long_tasks.len(),
            percentile(&pass.raf_intervals, 0.95),
            pass.raf_intervals.iter().copied().fold(0.0, f64::max),
            pass.focused,
            pass.visible,
        ));
    }
    if !worst_layer.is_finite() {
        bail!("the probe played no pass with the layer");
    }
    let a4 = Metric {
        id: "S4-A4".into(),
        description: format!(
            "frames presented by the player of the app while the {template_id} subtitles \
             animate, 30 fps (requestVideoFrameCallback), worst of the layer passes"
        ),
        value: worst_layer * 100.0,
        unit: "%".into(),
        target: ">= 97, and the layer redrawn as it plays".into(),
        pass: worst_layer >= 0.97 && fewest_redraws >= 20,
        note: Some(format!(
            "15 s from 2 s of source, across the joins, four passes in one launch, layer and \
             still in turn; {}",
            lines.join("; ")
        )),
    };
    let sync = Metric {
        id: "S4-previa-sincronia".into(),
        description: "presented frames whose own subtitle frame the worker drew, worst of the \
                      layer passes"
            .into(),
        value: worst_sync * 100.0,
        unit: "%".into(),
        target: ">= 95".into(),
        pass: worst_sync >= 0.95,
        note: None,
    };
    Ok(vec![a1, control, a4, sync])
}

/// Source frames the video presented while playing, and the kept frames
/// between the first and the last of them (those it should have presented).
fn presented_frames(
    playback: &ProbePlayback,
    kept: &[FrameSpan],
    fps: f64,
) -> Result<(BTreeSet<i64>, Vec<i64>)> {
    let presented: BTreeSet<i64> = playback
        .media_times
        .iter()
        .map(|&time| (time * fps).round() as i64)
        .collect();
    let (Some(&first), Some(&last)) = (presented.first(), presented.last()) else {
        bail!("no frame was presented");
    };
    let expected: Vec<i64> = (first..=last)
        .filter(|&frame| output_frame(kept, frame).is_some())
        .collect();
    Ok((presented, expected))
}

/// Names of the processor and the graphics adapters of this machine.
fn machine() -> String {
    let query = "$c=(Get-CimInstance Win32_Processor | Select-Object -First 1).Name.Trim(); \
                 $g=(Get-CimInstance Win32_VideoController | ForEach-Object { $_.Name }) -join ' + '; \
                 \"$c; $g\"";
    Command::new("powershell")
        .args(["-NoProfile", "-Command", query])
        .stdin(Stdio::null())
        .output()
        .ok()
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "machine not identified".into())
}

/// S4-A6: ten minutes of 1080p with a cut every ten seconds and a block of
/// animated subtitles every second, exported with the best encoder.
fn long_export_metric(root: &Path, work: &Path) -> Result<Metric> {
    let source = long_source(root)?;
    let (ffmpeg, ffprobe) = (Path::new("ffmpeg"), Path::new("ffprobe"));
    let info = probe(ffprobe, &source)?;
    let flags = classify(&info, &source);
    let cuts: Vec<SourceRange> = (0..60)
        .map(|index| {
            let start = Micros::from_millis(index * 10_000 + 5_000);
            SourceRange::new(start, start + Micros::from_millis(800))
        })
        .collect();
    let map = TimeMap::from_cuts(info.duration, &cuts);
    let template = builtin_template("social-media").context("no social-media template")?;
    let scene = dense_scene(template, map.output_duration().0 / 1_000_000 - 1);
    let encoders = available_h264_encoders(ffmpeg);
    let output = work.join("dez-minutos-com-legendas.mp4");
    let fonts = builtin_fonts();
    let request = ExportRequest {
        ffmpeg,
        ffprobe,
        input: &source,
        output: &output,
        info: &info,
        flags: &flags,
        voice_track: 0,
        encoders: &encoders,
        settings: ae_export::ExportSettings::default(),
    };
    let edits = Edits {
        framing: None,
        cuts: &map,
        gains: &[],
        subtitles: Some(Subtitles {
            scene: &scene,
            fonts: &fonts,
        }),
        sound: None,
        voice: None,
        effects: None,
        overlays: &[],
        bumpers: Default::default(),
    };
    let started = Instant::now();
    let report = export_edited(&request, &edits, &CancelToken::new(), |_| {})?;
    let seconds = started.elapsed().as_secs_f64();
    let duration = report.duration.0 as f64 / 1e6;
    let factor = seconds / duration;
    Ok(Metric {
        id: "S4-A6".into(),
        description: "export of 10 min of 1080p with cuts and subtitles, time over duration".into(),
        value: factor,
        unit: "x".into(),
        target: "<= 1.0 with a hardware encoder".into(),
        pass: factor <= 1.0 && report.encoder.ffmpeg_name() != "libx264",
        note: Some(format!(
            "{seconds:.1} s for {duration:.1} s of output, validation included; {} cuts, {} \
             blocks of social-media (pop and highlight); encoder {}; {}",
            cuts.len(),
            scene.captions.len(),
            report.encoder.ffmpeg_name(),
            machine()
        )),
    })
}

#[derive(Deserialize)]
struct StoredWord {
    text: String,
    start: i64,
    end: i64,
    removed: bool,
}

#[derive(Deserialize)]
struct StoredTranscript {
    words: Vec<StoredWord>,
}

/// Start and end of each packet of a subtitle file, as ffprobe reads it.
fn packets(file: &Path) -> Result<Vec<(i64, i64)>> {
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "packet=pts_time,duration_time",
        ])
        .args(["-of", "csv=p=0"])
        .arg(file)
        .stdin(Stdio::null())
        .output()
        .context("failed to start ffprobe")?;
    if !output.status.success() {
        bail!(
            "ffprobe cannot read {}: {}",
            file.display(),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let mut parts = line.split(',');
            let mut next = || -> Result<f64> {
                Ok(parts.next().context("short ffprobe line")?.trim().parse()?)
            };
            let start = next()?;
            let length = next()?;
            Ok((
                (start * 1e6).round() as i64,
                ((start + length) * 1e6).round() as i64,
            ))
        })
        .collect()
}

/// Texts of the cues of an SRT file, in order.
fn srt_texts(file: &Path) -> Result<Vec<String>> {
    let text = fs::read_to_string(file)?;
    Ok(text
        .replace("\r\n", "\n")
        .split("\n\n")
        .filter(|cue| !cue.trim().is_empty())
        .map(|cue| cue.lines().skip(2).collect::<Vec<_>>().join(" "))
        .collect())
}

/// S4-A5: a real speech transcribed and cut by the CLI, exported with
/// subtitles. Each file must be read by ffprobe, with as many cues as the
/// SRT has; each cue starts where its first word lands in the edited
/// timeline (its source time through the cuts) and ends after its last
/// word and before the next cue.
fn subtitle_files_metric(ae: &Path, root: &Path, work: &Path) -> Result<Metric> {
    let dir = work.join("arquivos");
    fs::create_dir_all(&dir)?;
    let project = dir.join("legendas.autoedit");
    run_ae(
        ae,
        &[
            OsString::from("import"),
            project.clone().into(),
            root.join("tests/fixtures/fala-base.mp4").into(),
        ],
    )?;
    let processed = run_ae(
        ae,
        &[
            OsString::from("process"),
            project.clone().into(),
            "--transcribe".into(),
            "--cuts".into(),
            "balanced".into(),
            "--captions".into(),
            "minimalista".into(),
            "--models".into(),
            root.join("models").into(),
            "--cache".into(),
            dir.join("cache").into(),
            "--fonts".into(),
            dir.join("fontes").into(),
            "--export".into(),
            dir.clone().into(),
        ],
    )?;
    let line: Value = serde_json::from_str(
        processed
            .lines()
            .find(|line| line.starts_with('{'))
            .context("process printed nothing")?,
    )?;
    let files: Vec<PathBuf> = line
        .pointer("/exported/subtitle_files")
        .and_then(Value::as_array)
        .context("no subtitle files")?
        .iter()
        .filter_map(Value::as_str)
        .map(PathBuf::from)
        .collect();
    let transcript: StoredTranscript = serde_json::from_str(
        run_ae(ae, &[OsString::from("transcript"), project.into()])?
            .lines()
            .find(|line| line.starts_with('{'))
            .context("no transcript")?,
    )?;
    // The cuts the export used, as `process` reports them.
    let cuts: Vec<SourceRange> =
        serde_json::from_value(line.get("cut_ranges").cloned().context("no cut ranges")?)?;
    let duration = line
        .get("source_duration_us")
        .and_then(Value::as_i64)
        .context("no source duration")?;
    let map = TimeMap::from_cuts(Micros(duration), &cuts);
    let kept: Vec<&StoredWord> = transcript
        .words
        .iter()
        .filter(|word| !word.removed)
        .collect();

    // Which words each cue holds, from the text of the SRT.
    let srt = files
        .iter()
        .find(|file| file.extension().is_some_and(|e| e == "srt"))
        .context("no SRT")?;
    let texts = srt_texts(srt)?;
    let mut next_word = 0;
    let mut expected = Vec::new();
    for text in &texts {
        let first = next_word;
        for token in text.split_whitespace() {
            let word = kept
                .get(next_word)
                .with_context(|| format!("cue `{text}` runs past the words"))?;
            if word.text.trim() != token {
                bail!(
                    "cue `{text}`: `{token}` where the transcript has `{}`",
                    word.text
                );
            }
            next_word += 1;
        }
        let (Some(a), Some(b)) = (
            kept.get(first),
            next_word.checked_sub(1).and_then(|i| kept.get(i)),
        ) else {
            bail!("empty cue");
        };
        expected.push((
            map.to_output_clamped(Micros(a.start)).0,
            map.to_output_clamped(Micros(b.end)).0,
        ));
    }
    let mut problems = Vec::new();
    let mut checked = 0usize;
    for file in &files {
        let format = file
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        // SRT and VTT keep milliseconds, ASS centiseconds.
        let tolerance = if format == "ass" { 10_000 } else { 1_000 };
        let read = packets(file)?;
        if read.len() != expected.len() {
            problems.push(format!(
                "{format}: {} cues read, {} expected",
                read.len(),
                expected.len()
            ));
            continue;
        }
        for (index, (&(start, end), &(word_start, word_end))) in
            read.iter().zip(&expected).enumerate()
        {
            let next = read.get(index + 1).map_or(i64::MAX, |cue| cue.0);
            if (start - word_start).abs() > tolerance
                || end + tolerance < word_end
                || end > next.saturating_add(tolerance)
            {
                problems.push(format!(
                    "{format} cue {index}: {start}-{end} us, words at {word_start}-{word_end} us"
                ));
            }
            checked += 1;
        }
    }
    Ok(Metric {
        id: "S4-A5".into(),
        description: "SRT, VTT and ASS cues read by ffprobe whose times match the edited timeline"
            .into(),
        value: checked.saturating_sub(problems.len()) as f64,
        unit: format!("of {checked}"),
        target: format!("= {checked}, three files of {} cues", expected.len()),
        pass: problems.is_empty() && files.len() == 3 && !expected.is_empty(),
        note: Some(if problems.is_empty() {
            format!(
                "fala-base.mp4 transcribed and cut ({} cuts) by the CLI, minimalista; each cue \
                 starts on its first word through the cuts (1 ms, ASS 10 ms) and ends after \
                 its last word and before the next",
                cuts.len()
            )
        } else {
            problems.join("; ")
        }),
    })
}

/// Steps of the flow probe of the app (`flowProbe.ts`) that belong to this sprint.
const FLOW_STEPS: [&str; 4] = [
    "captions on",
    "caption template and block",
    "caption preview draws",
    "export with captions",
];

/// The sprint in the real app, after the earlier flows: subtitles on,
/// another template, a block split, the layer drawn by the engine in the
/// webview, and the export with subtitles; then checked from the outside.
fn app_flow(ae: &Path, root: &Path, data: &Path, work: &Path) -> Result<Metric> {
    let media = root.join("tests/fixtures/ação e vídeos/fala base.mp4");
    let dir = work.join("sonda ação");
    if dir.exists() {
        fs::remove_dir_all(&dir)?;
    }
    fs::create_dir_all(&dir)?;
    let model = root.join("models/ggml-small-q5_1.bin");
    let report = crate::sprint00::run_probe_with(
        root,
        data,
        &work.join("fluxo-app.json"),
        &[
            ("PARECEREDIT_PROBE_FLOW", media.as_os_str()),
            ("PARECEREDIT_PROBE_MODEL", model.as_os_str()),
        ],
    )?;
    let steps: Vec<FlowStep> = serde_json::from_str(&report)?;
    let mut problems: Vec<String> = steps
        .iter()
        .filter(|step| !step.ok)
        .map(|step| format!("{}: {}", step.name, step.detail))
        .collect();
    let own: Vec<&FlowStep> = steps
        .iter()
        .filter(|step| FLOW_STEPS.contains(&step.name.as_str()))
        .collect();
    let done = own.iter().filter(|step| step.ok).count();

    let project = dir.join("segundo projeto.autoedit");
    let operations: Vec<Operation> = run_ae(ae, &[OsString::from("operations"), project.into()])?
        .lines()
        .filter(|line| line.starts_with('{'))
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()?;
    let accepted = |kind: OpKind| {
        operations
            .iter()
            .filter(|operation| operation.kind == kind && operation.state == OpState::Accepted)
            .count()
    };
    let (styles, blocks) = (
        accepted(OpKind::CaptionStyle),
        accepted(OpKind::CaptionBlock),
    );
    if styles != 1 || blocks != 2 {
        problems.push(format!(
            "{styles} subtitle styles and {blocks} pinned blocks stored, expected 1 and 2"
        ));
    }
    let mut sizes = Vec::new();
    for extension in ["mp4", "srt", "vtt", "ass"] {
        let file = dir.join(format!("exportado com legendas.{extension}"));
        match fs::metadata(&file) {
            Ok(meta) if meta.len() > 0 => sizes.push(format!("{extension} {} B", meta.len())),
            _ => problems.push(format!("no {}", file.display())),
        }
    }
    Ok(Metric {
        id: "S4-app-fluxo".into(),
        description: "steps of subtitles on, template, block edit, preview and export done by \
                      the built app"
            .into(),
        value: done as f64,
        unit: format!("of {}", FLOW_STEPS.len()),
        target: format!("= {}", FLOW_STEPS.len()),
        pass: done == FLOW_STEPS.len() && problems.is_empty(),
        note: Some(if problems.is_empty() {
            format!(
                "{}; from the outside: 1 style and 2 pinned blocks in the project, export \
                 files: {}",
                own.iter()
                    .map(|step| format!("{}: {}", step.name, step.detail))
                    .collect::<Vec<_>>()
                    .join("; "),
                sizes.join(", ")
            )
        } else {
            problems.join("; ")
        }),
    })
}

pub fn measure(root: &Path) -> Result<Vec<Metric>> {
    let work = root.join("target/accept/sprint04");
    if work.exists() {
        fs::remove_dir_all(&work)?;
    }
    fs::create_dir_all(&work)?;
    if !root.join("models/ggml-small-q5_1.bin").is_file() {
        bail!("models/ggml-small-q5_1.bin is missing: see crates/ae-transcribe/models.json");
    }
    let mut metrics = vec![parity_metric(root, &work)?];
    let ae = build_cli(root)?;
    crate::sprint00::build_app(root)?;
    let data = crate::sprint00::fresh_app_data(&work)?;
    let real = crate::sprint00::RealData::snapshot();
    metrics.extend(preview_metrics(&ae, root, &data, &work, "highlight")?);
    metrics.push(subtitle_files_metric(&ae, root, &work)?);
    metrics.push(long_export_metric(root, &work)?);
    metrics.push(app_flow(&ae, root, &data, &work)?);
    metrics.push(crate::sprint00::data_folder_metric(
        "S4-INV-dados",
        &data,
        &real,
    ));
    Ok(metrics)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_is_read_back() {
        assert_eq!(decode_base64("TWFu").unwrap(), b"Man");
        assert_eq!(decode_base64("TWE=").unwrap(), b"Ma");
        assert_eq!(decode_base64("TQ==").unwrap(), b"M");
        assert_eq!(decode_base64("").unwrap(), b"");
    }

    #[test]
    fn frames_go_both_ways_through_the_kept_spans() {
        let kept = [
            FrameSpan { start: 0, end: 10 },
            FrameSpan { start: 25, end: 50 },
        ];
        assert_eq!(source_frame(&kept, 9), Some(9));
        assert_eq!(source_frame(&kept, 10), Some(25));
        assert_eq!(source_frame(&kept, 35), None);
        assert_eq!(output_frame(&kept, 25), Some(10));
        assert_eq!(output_frame(&kept, 12), None);
        for output in 0..35 {
            let back = source_frame(&kept, output).and_then(|s| output_frame(&kept, s));
            assert_eq!(back, Some(output));
        }
    }

    #[test]
    fn the_dense_scene_changes_on_the_sample_frames() {
        let scene = dense_scene(builtin_template("highlight").unwrap(), 19);
        let rate = FrameRate::new(30, 1).unwrap();
        for frame in SAMPLE_OUTPUT_FRAMES {
            let at = rate.frame_start(frame).unwrap().0;
            let before = rate.frame_start(frame - 1).unwrap().0;
            assert_ne!(
                scene.frame_key(at),
                scene.frame_key(before),
                "frame {frame}"
            );
            assert!(scene.frame_key(at).is_some(), "frame {frame}");
        }
    }
}
