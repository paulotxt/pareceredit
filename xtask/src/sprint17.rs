//! Sprint 17 acceptance (rules of docs/adr/0031-decisoes-da-sprint-17.md,
//! items 20 to 26, fixed before measuring):
//!
//! - S17-A4: the passages of the project of S14-A2 in the probe of the app,
//!   with the frame of each jump over a cut found by its position (item 20):
//!   the first music sample at the end of a cut inside its clip or up to a
//!   frame after it, at the early end of the instant it can be seen. The
//!   misses of the other samples, the guard of ADR 0028 and the passages and
//!   jumps of S14-A2 come from the same run, for the A/B of item 21.
//!
//! - S17-A1: the METRIC line of `ae-batch --test sequence_overlays` (item 22).
//! - S17-A2: the probe of the app on the project of the overlays (item 23).
//! - S17-A3: `sequence-overlay-lane.spec.ts` and `sequence-fps.spec.ts` with
//!   its control (item 24).
//! - S17-A5: the `compat` of S16-A7 with the overlays of the sequence
//!   (item 25).
//! - The regressions of item 26: S16-A2, S16-A4, S15-A1 and S16-A5 again.
//!
//! `PARECEREDIT_ACCEPT_PROBES` (for development only, as
//! `PARECEREDIT_ACCEPT_ONLY`) judges reports of the probe already written,
//! separated by `;`, instead of running the app: the judge was checked on
//! the reports of Sprint 15 that way (item 20).

use std::fs;
use std::path::Path;
use std::process::Stdio;

use anyhow::{Context, Result};
use serde_json::Value;

use crate::accept::Metric;
use crate::sprint14::PlacedClip;

/// A frame of the sequence of the probe, in seconds (ADR 0028: 1/30 s).
const FRAME: f64 = 1.0 / 30.0;

/// The jumps over the cuts of one report, by the rule of item 20.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct JumpMusic {
    /// Cuts inside the clips that have music.
    pub(crate) cuts: usize,
    /// Of them, those whose frame was found among the samples.
    pub(crate) found: usize,
    /// Of the found, those whose music is within a frame.
    pub(crate) inside: usize,
    /// The found ones the probe marks as a jump by the signature of today
    /// (the instant on screen more than 2 ms before the callback).
    pub(crate) with_signature: usize,
    /// Signature frames that are not the frame of a jump by position.
    pub(crate) signature_elsewhere: usize,
    /// Music samples outside the frames of the jumps, and their misses.
    pub(crate) outside: usize,
    pub(crate) outside_misses: usize,
    /// The worst music of a frame of a jump, in ms, at the early end.
    pub(crate) worst_ms: f64,
}

/// The ends of the cuts inside each clip, in seconds of its video: the
/// first kept frame after a frame that is not kept.
pub(crate) fn cut_ends(clips: &[PlacedClip]) -> Vec<Vec<f64>> {
    clips
        .iter()
        .map(|clip| {
            clip.native
                .windows(2)
                .filter(|pair| pair[1] > pair[0] + 1)
                .map(|pair| pair[1] as f64 / clip.fps)
                .collect()
        })
        .collect()
}

/// The instant the probe measured the music of `sample` at, in ms: the
/// latest of its `displayTime` and its callback (`onScreen` of the probe).
fn measured_at(sample: &Value) -> Option<f64> {
    let display = sample.get("displayTime").and_then(Value::as_f64)?;
    let callback = sample.get("callbackTime").and_then(Value::as_f64);
    Some(callback.map_or(display, |callback| callback.max(display)))
}

/// The music of `sample` at the instant it can be seen (item 20): the early
/// end of the instant the probe measured, or later the `revealTime` of a
/// still that covered it. The music runs at its rate while the picture
/// holds its frame.
fn music_seen(sample: &Value) -> Vec<Option<f64>> {
    let late = match (
        measured_at(sample),
        sample.get("revealTime").and_then(Value::as_f64),
    ) {
        (Some(measured), Some(reveal)) => (reveal - measured).max(0.0) / 1000.0,
        _ => 0.0,
    };
    sample
        .get("music")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|music| music.as_f64().map(|delta| delta + late))
        .collect()
}

/// Judges the jumps of `report` against the cuts of the project (item 20).
pub(crate) fn jump_music(report: &Value, ends: &[Vec<f64>]) -> Result<JumpMusic> {
    let samples = report
        .get("samples")
        .and_then(Value::as_array)
        .context("the probe reported no samples")?;
    let fps = |clip: usize| -> Option<f64> {
        report
            .get("clips")
            .and_then(Value::as_array)?
            .get(clip)?
            .get("fps")?
            .as_f64()
    };
    let signature = |sample: &Value| {
        let display = sample.get("displayTime").and_then(Value::as_f64);
        let callback = sample.get("callbackTime").and_then(Value::as_f64);
        matches!((display, callback), (Some(d), Some(c)) if d - c < -2.0)
    };
    let within = |delta: &Option<f64>| delta.is_some_and(|delta| delta.abs() <= FRAME);
    // The index of the sample of each jump: (clip, end) -> sample.
    let mut jump_samples = std::collections::BTreeSet::new();
    let mut judged = JumpMusic::default();
    for (clip, clip_ends) in ends.iter().enumerate() {
        let Some(rate) = fps(clip) else { continue };
        let with_music = samples.iter().any(|sample| {
            sample.get("clip").and_then(Value::as_u64) == Some(clip as u64)
                && sample
                    .get("music")
                    .and_then(Value::as_array)
                    .is_some_and(|music| !music.is_empty())
        });
        if !with_music {
            continue;
        }
        for &end in clip_ends {
            judged.cuts += 1;
            let found = samples.iter().position(|sample| {
                let media = sample.get("mediaTime").and_then(Value::as_f64);
                sample.get("clip").and_then(Value::as_u64) == Some(clip as u64)
                    && sample.get("settled").and_then(Value::as_bool) == Some(true)
                    && sample
                        .get("music")
                        .and_then(Value::as_array)
                        .is_some_and(|music| !music.is_empty())
                    && media
                        .is_some_and(|media| media >= end - 0.5 / rate && media < end + 1.5 / rate)
            });
            let Some(index) = found else { continue };
            jump_samples.insert(index);
            judged.found += 1;
            let music = music_seen(&samples[index]);
            judged.inside += usize::from(music.iter().all(within));
            judged.with_signature += usize::from(signature(&samples[index]));
            for delta in music.iter().flatten() {
                judged.worst_ms = judged.worst_ms.max(delta.abs() * 1000.0);
            }
        }
    }
    for (index, sample) in samples.iter().enumerate() {
        if sample.get("settled").and_then(Value::as_bool) != Some(true)
            || jump_samples.contains(&index)
        {
            continue;
        }
        let music = music_seen(sample);
        if signature(sample) && !music.is_empty() {
            judged.signature_elsewhere += 1;
        }
        for delta in &music {
            judged.outside += 1;
            judged.outside_misses += usize::from(!within(delta));
        }
    }
    Ok(judged)
}

/// The metrics of one report of the passages (item 20, per run).
fn jump_metrics(report: &Value, ends: &[Vec<f64>], tag: &str) -> Result<Vec<Metric>> {
    let judged = jump_music(report, ends)?;
    let needed = (judged.cuts as f64 * 0.95).ceil() as usize;
    let guard = crate::sprint14::ressalva_guard(report, None)?;
    let passages = crate::sprint13::judge_passages(report)?;
    let jumps = crate::sprint14::judge_jumps(report)?;
    let note = |extra: String| Some(format!("{tag}{extra}"));
    Ok(vec![
        Metric {
            id: "S17-A4".into(),
            description: "na prévia da sequência, a música a até 1 quadro da imagem no quadro de \
                          cada pulo de corte, achado pela posição (ADR 0031, item 20)"
                .into(),
            value: judged.inside as f64,
            unit: format!("de {} pulos", judged.cuts),
            target: format!(">= {needed} (95 %)"),
            pass: judged.cuts > 0 && judged.inside >= needed,
            note: note(format!(
                "achados {}, com a assinatura da busca {}, assinatura fora dos pulos {}; \
                 pior música no pulo {:.1} ms",
                judged.found, judged.with_signature, judged.signature_elsewhere, judged.worst_ms
            )),
        },
        Metric {
            id: "S17-A4-fora".into(),
            description: "faltas de música fora dos quadros dos pulos (o A/B compara a soma de \
                          3 rodadas, item 20)"
                .into(),
            value: judged.outside_misses as f64,
            unit: format!("de {} amostras", judged.outside),
            target: "diagnóstico por rodada".into(),
            pass: judged.outside > 0,
            note: None,
        },
        Metric {
            id: "S17-A4-guarda".into(),
            description: "a guarda do ADR 0028 na mesma rodada".into(),
            value: f64::from(u8::from(guard.0)),
            unit: "passa".into(),
            target: "1".into(),
            pass: guard.0,
            note: Some(format!(
                "clipes fora {:?}, pior amostra {:.1} ms, pior mediana {:.1} ms",
                guard.1, guard.2, guard.3
            )),
        },
        Metric {
            id: "S17-A4-passagens".into(),
            description: "as passagens do S14-A2 na mesma rodada".into(),
            value: passages.on_time as f64,
            unit: format!("de {}", passages.total),
            target: format!("todas, {} erradas", 0),
            pass: passages.total > 0
                && passages.on_time == passages.total
                && passages.wrong == 0
                && passages.not_found == 0,
            note: Some(format!(
                "atraso de {:.2} a {:.2} quadro",
                passages.earliest, passages.latest
            )),
        },
        Metric {
            id: "S17-A4-pulos".into(),
            description: "os pulos do S14-A2 na mesma rodada".into(),
            value: jumps.on_time as f64,
            unit: format!("de {}", jumps.total),
            target: "todos, 0 errados".into(),
            pass: jumps.total > 0 && jumps.on_time == jumps.total && jumps.wrong == 0,
            note: None,
        },
    ])
}

fn jump_group(root: &Path, work: &Path) -> Result<Vec<Metric>> {
    let (project, _rates) = crate::sprint14::sequence_project(root, work)?;
    let (clips, _rate) = crate::sprint14::placed_clips(&project, work)?;
    let ends = cut_ends(&clips);
    if let Ok(paths) = std::env::var("PARECEREDIT_ACCEPT_PROBES") {
        let mut metrics = Vec::new();
        for path in paths.split(';').filter(|path| !path.trim().is_empty()) {
            let text = fs::read_to_string(path.trim())
                .with_context(|| format!("reading the probe report {path}"))?;
            let report: Value = serde_json::from_str(&text)?;
            metrics.extend(jump_metrics(&report, &ends, &format!("{}: ", path.trim()))?);
        }
        return Ok(metrics);
    }
    crate::sprint00::build_app(root)?;
    let data = crate::sprint00::fresh_app_data(&work.join("app"))?;
    let report =
        crate::sprint14::project_probe(root, work, &project, "pulo", true, Value::Null, &data)?;
    jump_metrics(&report, &ends, "")
}

/// The logo of S17-A2 (ADR 0031, item 23, amended): a badge with rounded
/// corners filled with a gradient, a white disc in it, around it a
/// transparent background whose pixels are black, as in most PNG files;
/// drawn at 512 × 288 and reduced by area to 128 × 72. `{M}` is the badge.
const LOGO: &str = "geq=r='{M}*if(lt(hypot(X-170,Y-144),70),245,40+X/4)':\
                    g='{M}*if(lt(hypot(X-170,Y-144),70),245,60+Y/6)':\
                    b='{M}*if(lt(hypot(X-170,Y-144),70),245,200-X/8)':a='255*{M}',\
                    scale=128:72:flags=area";
const LOGO_SHAPE: &str = "lte(hypot(max(abs(X-256)-200,0),max(abs(Y-144)-80,0)),40)";
/// The size of the logo.
const LOGO_SIZE: (usize, usize) = (128, 72);
/// The picture's place: centred, a quarter of the width of the frame.
const LOGO_WIDTH: f64 = 0.25;

/// The size of the project of S17-A2.
const OVERLAY_SIZE: (usize, usize) = (640, 360);
/// The frames of the program S17-A2 samples (ADR 0031, item 23, amended):
/// the picture in the middle of its fade in, on its plateau and in the
/// middle of its fade out, then the text the same; all out of the window of
/// the dissolve (frames 112 to 127).
const OVERLAY_SAMPLES: [(i64, Shown); 6] = [
    (54, Shown::Picture),
    (90, Shown::Picture),
    (144, Shown::Picture),
    (18, Shown::Text),
    (75, Shown::Text),
    (161, Shown::Text),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shown {
    Picture,
    Text,
}

fn ffmpeg(args: &[&std::ffi::OsStr]) -> Result<()> {
    let output = std::process::Command::new("ffmpeg")
        .args(["-hide_banner", "-v", "error", "-nostdin", "-y"])
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .context("failed to start ffmpeg")?;
    if !output.status.success() {
        anyhow::bail!("ffmpeg: {}", String::from_utf8_lossy(&output.stderr));
    }
    Ok(())
}

/// The project of S17-A1 at 640 × 360 (ADR 0031, items 22 and 23): red,
/// green and blue clips of 2 s, a dissolve of 500 ms into the third; with
/// `overlays`, the logo of [`LOGO`] from 1 s to 5 s at 0.8 with fades of
/// 1.6 s and 0.4 s, and the text "Sequência ação" from 0.2 s to 5.8 s with
/// fades of 0.8 s.
fn overlay_project(work: &Path, name: &str, overlays: bool) -> Result<std::path::PathBuf> {
    use ae_core::ops::SourceRange;
    use ae_core::time::Micros;
    use ae_tracks::sequence_overlay as so;
    use std::ffi::OsStr;

    let videos = work.join("vídeos");
    fs::create_dir_all(&videos)?;
    let project = work.join(format!("{name}.autoedit"));
    let mut store = ae_store::ProjectStore::create(&project, "Sobreposições", "accept")?;
    for (colour, seconds) in [("red", 2), ("green", 4), ("blue", 3)] {
        let path = videos.join(format!("{colour}.mkv"));
        if !path.is_file() {
            let (width, height) = OVERLAY_SIZE;
            ffmpeg(&[
                OsStr::new("-f"),
                OsStr::new("lavfi"),
                OsStr::new("-i"),
                OsStr::new(&format!(
                    "color=c={colour}:s={width}x{height}:r=30:d={seconds},format=yuv420p"
                )),
                OsStr::new("-f"),
                OsStr::new("lavfi"),
                OsStr::new("-i"),
                OsStr::new(&format!(
                    "sine=frequency=1000:sample_rate=48000:duration={seconds}"
                )),
                OsStr::new("-c:v"),
                OsStr::new("libx264"),
                OsStr::new("-qp"),
                OsStr::new("0"),
                OsStr::new("-c:a"),
                OsStr::new("pcm_s16le"),
                path.as_os_str(),
            ])?;
        }
        let info = ae_media::probe(Path::new("ffprobe"), &path)?;
        store.add_asset(ae_store::NewAsset {
            original_path: &path.to_string_lossy(),
            fast_hash: &ae_store::fast_hash(&path)?,
            probe: &info,
            flags: ae_media::classify(&info, &path),
        })?;
    }
    ae_sequence::assemble(&mut store)?;
    let clips: Vec<_> = ae_sequence::Sequence::read(&store)?
        .clips
        .iter()
        .map(|clip| clip.id)
        .collect();
    let ranges = [
        (0, 2_000_000),
        (1_000_000, 3_000_000),
        (1_000_000, 3_000_000),
    ];
    for (&id, (start, end)) in clips.iter().zip(ranges) {
        ae_sequence::trim(&mut store, id, SourceRange::new(Micros(start), Micros(end)))?;
    }
    let third = *clips
        .get(2)
        .context("the sequence has fewer than 3 clips")?;
    ae_sequence::set_transition(
        &mut store,
        third,
        ae_core::sequence::Transition {
            kind: ae_core::sequence::TransitionKind::Dissolve,
            duration: Micros(500_000),
        },
    )?;
    if !overlays {
        return Ok(project);
    }
    let picture = work.join("logotipo ação.png");
    if !picture.is_file() {
        ffmpeg(&[
            OsStr::new("-f"),
            OsStr::new("lavfi"),
            OsStr::new("-i"),
            OsStr::new("color=black@0:s=512x288,format=rgba"),
            OsStr::new("-vf"),
            OsStr::new(&LOGO.replace("{M}", LOGO_SHAPE)),
            OsStr::new("-frames:v"),
            OsStr::new("1"),
            picture.as_os_str(),
        ])?;
    }
    let file = ae_tracks::probe_file(Path::new("ffprobe"), &picture)?.file;
    so::add_sequence_image(&mut store, file, 1_000_000, 6_000_000)?;
    so::add_sequence_text(&mut store, "Sequência ação", 200_000, 6_000_000)?;
    let overlays = so::sequence_overlays(&ae_tracks::sequence_operations(&store)?)?;
    for overlay in overlays {
        if overlay.params.text.is_some() {
            so::set_sequence_overlay_span(&mut store, overlay.op, 200_000, 5_800_000)?;
            so::set_sequence_overlay_fades(&mut store, overlay.op, 800, 800)?;
            so::set_sequence_overlay_text(
                &mut store,
                overlay.op,
                so::TextParams {
                    content: "Sequência ação".into(),
                    template: "minimalista".into(),
                    size: 0.1,
                },
            )?;
        } else {
            so::set_sequence_overlay_span(&mut store, overlay.op, 1_000_000, 5_000_000)?;
            so::set_sequence_overlay_fades(&mut store, overlay.op, 1600, 400)?;
            so::set_sequence_overlay_placement(
                &mut store,
                overlay.op,
                ae_tracks::overlay::Placement {
                    x: 0.5,
                    y: 0.5,
                    width: LOGO_WIDTH as f32,
                    opacity: 0.8,
                    layer: 1,
                },
            )?;
        }
    }
    Ok(project)
}

/// Where the export puts the logo on the frame of S17-A2, by the rule of
/// ADR 0031, item 23, amended: (left, top, width, height) in pixels.
fn logo_box() -> (usize, usize, usize, usize) {
    let (width, height) = OVERLAY_SIZE;
    let (logo_width, logo_height) = LOGO_SIZE;
    let w = ((LOGO_WIDTH * width as f64 / 2.0).round() as usize * 2).max(2);
    let h = ((w * logo_height) as f64 / (logo_width * 2) as f64).round() as usize * 2;
    let even = |at: f64| 2 * ((at / 2.0).floor() as usize);
    (
        even(width as f64 * 0.5 - w as f64 / 2.0),
        even(height as f64 * 0.5 - h as f64 / 2.0),
        w,
        h,
    )
}

/// The box each overlay of the project of S17-A2 covers in the export, in
/// pixels, two pixels in from each edge: the logo where the export puts
/// it, the text as the native engine draws it.
fn overlay_regions() -> Result<[(std::ops::Range<usize>, std::ops::Range<usize>); 2]> {
    let (width, height) = OVERLAY_SIZE;
    let (x, y, w, h) = logo_box();
    let picture = (x + 2..x + w - 2, y + 2..y + h - 2);
    let scene = ae_tracks::sequence_overlay::text_scene(
        &ae_tracks::sequence_overlay::TextParams {
            content: "Sequência ação".into(),
            template: "minimalista".into(),
            size: 0.1,
        },
        0.9,
        0.8,
    )?;
    let mut engine = ae_subtitles::Engine::new(ae_subtitles::builtin_fonts());
    let mut canvas = ae_subtitles::Canvas::new(width as u32, height as u32);
    let drawn = engine
        .render_scene(&scene, 0, &mut canvas)
        .context("the engine drew nothing of the text")?;
    let (left, top) = (drawn.x as usize, drawn.y as usize);
    let text = (
        left + 2..left + drawn.width as usize - 2,
        top + 2..top + drawn.height as usize - 2,
    );
    Ok([picture, text])
}

/// A picture the browser saved, through the 4:2:0 of the export and back,
/// as RGB: what the export can keep of it at best (ADR 0031, item 23,
/// amended).
fn through_420(file: &Path, size: usize) -> Result<Vec<u8>> {
    let output = std::process::Command::new("ffmpeg")
        .args(["-hide_banner", "-v", "error", "-nostdin", "-i"])
        .arg(file)
        .args([
            "-vf",
            "scale=out_color_matrix=bt709:out_range=tv:flags=accurate_rnd+full_chroma_int,\
             format=yuv420p,scale=in_color_matrix=bt709:in_range=tv:\
             flags=accurate_rnd+full_chroma_int,format=rgb24",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .stdin(std::process::Stdio::null())
        .output()
        .context("failed to start ffmpeg")?;
    if !output.status.success() || output.stdout.len() != size {
        anyhow::bail!(
            "{}: {} bytes through 4:2:0, {size} wanted; {}",
            file.display(),
            output.stdout.len(),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(output.stdout)
}

/// S17-A2 (ADR 0031, item 23, amended): the overlays of the sequence in the
/// preview against the export, on six frames, with the control without the
/// fades and the guard without the overlays.
pub(crate) fn overlay_preview_metrics(root: &Path, work: &Path) -> Result<Vec<Metric>> {
    use crate::sprint14::{
        decode_picture, decode_read, export_project, file_reading, placed_clips, region_difference,
        source_reading,
    };

    let work = work.join("sobreposicao");
    fs::create_dir_all(&work)?;
    let with = overlay_project(&work, "com sobreposições", true)?;
    let without = overlay_project(&work, "sem sobreposições", false)?;
    let (with_file, without_file) = (work.join("com.mp4"), work.join("sem.mp4"));
    export_project(&with, &work, &with_file, None)?;
    export_project(&without, &work, &without_file, None)?;
    let (clips, _rate) = placed_clips(&with, &work)?;

    let data = crate::sprint00::fresh_app_data(&work.join("app"))?;
    let dump = crate::sprint14::project_probe(
        root,
        &work,
        &with,
        "sobreposicoes",
        true,
        serde_json::json!({ "dump": true }),
        &data,
    )?;
    let folder = work.join("palco");
    fs::create_dir_all(&folder)?;
    fs::write(folder.join("dump.json"), serde_json::to_vec(&dump)?)?;

    let (width, height) = OVERLAY_SIZE;
    let size = width * height * 3;
    let store = ae_store::ProjectStore::open(&with)?;
    let assets = store.assets()?;
    let mut manifest = Vec::new();
    for (index, &(frame, _)) in OVERLAY_SAMPLES.iter().enumerate() {
        let (clip, placed) = clips
            .iter()
            .enumerate()
            .rev()
            .find(|(_, clip)| clip.export_frame <= frame)
            .context("a sample before the first clip")?;
        let source = *placed
            .native
            .get((frame - placed.export_frame) as usize)
            .with_context(|| format!("frame {frame} is not in clip {clip}"))?;
        let asset = assets.get(clip).context("a clip without its video")?;
        let decoded = decode_read(
            Path::new(&asset.original_path),
            &[source].into(),
            size,
            source_reading(asset),
        )?;
        let file = format!("fonte-{index}.rgb");
        fs::write(folder.join(&file), &decoded[0])?;
        manifest.push(serde_json::json!({
            "clip": clip,
            "sourceUs": ((source as f64 + 0.5) / placed.fps * 1e6).round() as i64,
            "source": file,
            "sourceWidth": width,
            "sourceHeight": height,
            "frame": frame,
        }));
    }
    fs::write(
        folder.join("manifest.json"),
        serde_json::to_vec(&serde_json::json!({ "samples": manifest }))?,
    )?;
    let log = "accept-playwright-s17-sobreposicao.log";
    let passed = crate::sprint09::playwright(
        root,
        "e2e/sequence-overlay.spec.ts",
        log,
        &[("PARECEREDIT_STAGE_DUMP", &folder)],
    )?;
    let results: Value = serde_json::from_str(
        &fs::read_to_string(folder.join("results.json"))
            .with_context(|| format!("the browser test wrote no results: see logs/{log}"))?,
    )?;
    if !passed {
        anyhow::bail!("the browser test failed: see logs/{log}");
    }
    if let Some(errors) = results.get("errors").and_then(Value::as_array) {
        if !errors.is_empty() {
            anyhow::bail!("the page failed: {errors:?}");
        }
    }
    for box_ in results
        .get("boxes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let number = |key: &str| box_.get(key).and_then(Value::as_f64).unwrap_or(-1.0);
        if number("width") != width as f64 || number("height") != height as f64 {
            anyhow::bail!("the box of the format on the page is {box_}, not {width}x{height}");
        }
    }
    let files = |key: &str| -> Vec<String> {
        results
            .get(key)
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    };
    let (captures, guards, controls) = (files("captures"), files("guards"), files("controls"));
    let layers = results
        .get("layers")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if captures.len() != OVERLAY_SAMPLES.len()
        || guards.len() != OVERLAY_SAMPLES.len()
        || controls.len() != OVERLAY_SAMPLES.len()
        || layers.len() != OVERLAY_SAMPLES.len()
    {
        anyhow::bail!(
            "the browser test captured {} of {} frames",
            captures.len(),
            OVERLAY_SAMPLES.len()
        );
    }
    let wanted: std::collections::BTreeSet<i64> =
        OVERLAY_SAMPLES.iter().map(|&(frame, _)| frame).collect();
    let with_frames = decode_read(&with_file, &wanted, size, file_reading(&with_file)?)?;
    let without_frames = decode_read(&without_file, &wanted, size, file_reading(&without_file)?)?;
    let at = |frames: &[Vec<u8>], frame: i64| -> Result<Vec<u8>> {
        let index = wanted
            .iter()
            .position(|&n| n == frame)
            .context("a frame not decoded")?;
        Ok(frames[index].clone())
    };
    let regions = overlay_regions()?;
    let (mut worst, mut guard_worst, mut control_least) = (0.0f64, 0.0f64, f64::INFINITY);
    let mut frames_ok = true;
    let (mut boxes_ok, mut floor_worst) = (true, 0.0f64);
    let logo = logo_box();
    let mut lines = Vec::new();
    for (index, &(frame, shown)) in OVERLAY_SAMPLES.iter().enumerate() {
        let layer_frame = layers[index].get("frame").and_then(Value::as_i64);
        frames_ok &= layer_frame == Some(frame);
        // The box of the logo on the page, at the pixels of the export.
        let picture_box = layers[index]
            .get("elements")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|element| element.get("box"))
            .map(|found| {
                let number = |key: &str| found.get(key).and_then(Value::as_f64).unwrap_or(-1.0);
                [
                    number("left"),
                    number("top"),
                    number("width"),
                    number("height"),
                ]
            })
            .find(|found| found[2] < width as f64);
        if shown == Shown::Picture {
            let wanted = [logo.0, logo.1, logo.2, logo.3].map(|value| value as f64);
            boxes_ok &= picture_box.is_some_and(|found| {
                found
                    .iter()
                    .zip(wanted)
                    .all(|(value, wanted)| (value - wanted).abs() < 0.01)
            });
        }
        let (columns, rows) = regions[usize::from(shown == Shown::Text)].clone();
        let export = at(&with_frames, frame)?;
        let plain = at(&without_frames, frame)?;
        let read = |file: &str| decode_picture(&folder.join(file), size);
        let difference = region_difference(
            &export,
            &read(&captures[index])?,
            width,
            columns.clone(),
            rows.clone(),
            0,
        );
        let guard = region_difference(
            &plain,
            &read(&guards[index])?,
            width,
            columns.clone(),
            rows.clone(),
            0,
        );
        let control = region_difference(
            &export,
            &read(&controls[index])?,
            width,
            columns.clone(),
            rows.clone(),
            0,
        );
        // What the 4:2:0 of the export alone takes from the capture.
        let floor = region_difference(
            &read(&captures[index])?,
            &through_420(&folder.join(&captures[index]), size)?,
            width,
            columns,
            rows,
            0,
        );
        floor_worst = floor_worst.max(floor);
        worst = worst.max(difference);
        guard_worst = guard_worst.max(guard);
        // The control counts on the frames in the middle of a fade.
        let in_fade = index % 3 != 1;
        if in_fade {
            control_least = control_least.min(control);
        }
        lines.push(format!(
            "quadro {frame} ({}): {difference:.3} %, piso 4:2:0 {floor:.3} %, guarda {guard:.3} %, sem fades {control:.3} %{}, camada no quadro {}{}",
            if shown == Shown::Text { "texto" } else { "imagem" },
            if in_fade { "" } else { " (patamar)" },
            layer_frame.map_or("?".to_owned(), |n| n.to_string()),
            match (shown, picture_box) {
                (Shown::Picture, Some(found)) => format!(
                    ", caixa {:.2},{:.2} {:.2}x{:.2}",
                    found[0], found[1], found[2], found[3]
                ),
                (Shown::Picture, None) => ", sem caixa".to_owned(),
                _ => String::new(),
            },
        ));
    }
    let note = format!(
        "{}; caixa da exportação {},{} {}x{}; piso 4:2:0 da captura, pior {floor_worst:.3} %",
        lines.join("; "),
        logo.0,
        logo.1,
        logo.2,
        logo.3
    );
    Ok(vec![
        Metric {
            id: "S17-A2".into(),
            description: "diferença média por pixel entre a prévia (a imagem da página, com a \
                          camada da sequência por cima do palco) e a exportação, na caixa de cada \
                          sobreposição, pior de 6 quadros: a imagem e o texto no meio do fade de \
                          entrada, no patamar e no meio do fade de saída"
                .into(),
            value: worst,
            unit: "% de 255".into(),
            target:
                "<= 1, a camada no quadro da amostra e a caixa da imagem nos pixels da exportação"
                    .into(),
            pass: worst <= 1.0 && frames_ok && boxes_ok,
            note: Some(note.clone()),
        },
        Metric {
            id: "S17-A2-controle".into(),
            description: "a mesma captura com a opacidade sem os fades, nos 4 quadros do meio de \
                          um fade: a menor diferença"
                .into(),
            value: control_least,
            unit: "% de 255".into(),
            target: "> 1 (o controle reprova)".into(),
            pass: control_least > 1.0,
            note: None,
        },
        Metric {
            id: "S17-A2-guarda".into(),
            description: "a mesma região sem as sobreposições dos dois lados (a camada escondida \
                          e a exportação sem elas): a pior diferença"
                .into(),
            value: guard_worst,
            unit: "% de 255".into(),
            target: "<= 1".into(),
            pass: guard_worst <= 1.0,
            note: None,
        },
    ])
}

/// S16-A4-quadro again (item 26): its caveat (ADR 0030, item 18) still
/// holds, so it is measured and reported, and what counts is its handle
/// with the guard, as in Sprint 16.
fn frame_again(metrics: Vec<Metric>) -> Vec<Metric> {
    let mut metrics = again_metrics(metrics, |id| id.starts_with("S16-A4"));
    let passes = |id: &str| metrics.iter().any(|metric| metric.id == id && metric.pass);
    let caveat_holds = passes("S17-S16-A4-quadro-alca") && passes("S17-S16-A4-quadro-guarda");
    for metric in &mut metrics {
        if metric.id == "S17-S16-A4-quadro" && !metric.pass {
            metric.target = format!(
                "relatado: {} (a ressalva do ADR 0030, item 18, vale: passam o \
                 S16-A4-quadro-alca e a guarda; ADR 0031, item 26)",
                metric.target
            );
            metric.pass = caveat_holds;
        }
    }
    metrics
}

/// The tests of `sequence-overlay-lane.spec.ts` (ADR 0031, item 24).
const OVERLAY_LANE_TESTS: u32 = 4;

/// S17-A1 (item 22): the opacity of an overlay of the sequence across its
/// seams, in the real export.
pub(crate) fn export_metric(root: &Path) -> Result<Metric> {
    let log = "accept-s17-exportacao.log";
    let (lines, passed) = crate::sprint16::json_lines(root, "ae-batch", "sequence_overlays", log)?;
    let a1 = lines
        .iter()
        .find(|(name, _)| name == "s17a1")
        .map(|(_, value)| value.clone())
        .with_context(|| format!("the export test printed no METRIC s17a1: see logs/{log}"))?;
    let judged = a1.get("judged").cloned().unwrap_or(Value::Null);
    let first = judged.get("first").and_then(Value::as_u64);
    let last = judged.get("last").and_then(Value::as_u64);
    let side = crate::sprint16::number(&judged, "worstSide")?;
    let step = crate::sprint16::number(&judged, "worstStep")?;
    let flag = |line: &Value, key: &str| crate::sprint16::flag(line, key);
    let controls = flag(&a1, "controlWithoutFails") && flag(&a1, "controlRestartFailsSeams");
    let pass = passed
        && flag(&a1, "passes")
        && flag(&judged, "endsOk")
        && flag(&judged, "seamsOk")
        && controls
        && flag(&a1, "sameEncodes");
    Ok(Metric {
        id: "S17-A1".into(),
        description: "a imagem da sequência com fades atravessa um corte seco (no fade de \
                      entrada) e um dissolver (no patamar) sem salto de opacidade, na \
                      exportação real"
            .into(),
        value: side.max(step),
        unit: "pontos de opacidade".into(),
        target: "começo e fim a ± 1 quadro da regra do item 10; <= 2 de cada lado de cada \
                 emenda e na diferença entre os lados; os dois controles reprovam"
            .into(),
        pass,
        note: Some(format!(
            "primeiro quadro {}, último {}; pior lado {side:.2}, pior degrau {step:.2}; \
             controle sem a sobreposição reprova: {}; controle com o fade recomeçado em cada \
             fatia reprova as emendas: {}; {} pedaços, {} janelas, as mesmas codificações \
             sem a sobreposição: {}; log em logs/{log}",
            first.map_or("nenhum".into(), |n| n.to_string()),
            last.map_or("nenhum".into(), |n| n.to_string()),
            flag(&a1, "controlWithoutFails"),
            flag(&a1, "controlRestartFailsSeams"),
            a1.get("pieces").and_then(Value::as_u64).unwrap_or(0),
            a1.get("windows").and_then(Value::as_u64).unwrap_or(0),
            flag(&a1, "sameEncodes"),
        )),
    })
}

/// S17-A3, the gestures: the e2e of the lane of the overlays.
fn gesture_metric(root: &Path) -> Result<Metric> {
    let log = "accept-s17-a3-gestos.log";
    let ok = crate::sprint09::playwright(root, "e2e/sequence-overlay-lane.spec.ts", log, &[])?;
    let text = fs::read_to_string(root.join("logs").join(log))?;
    let passed = crate::sprint16::playwright_passed(&text);
    Ok(Metric {
        id: "S17-A3-gestos".into(),
        description: "arrastar, aparar, mudar os fades, apagar e desfazer na faixa de \
                      sobreposições da sequência, e o painel, contra as chamadas que cada gesto \
                      faz (e2e com IPC simulado)"
            .into(),
        value: f64::from(passed),
        unit: "testes".into(),
        target: format!("{OVERLAY_LANE_TESTS} de {OVERLAY_LANE_TESTS}"),
        pass: ok && passed == OVERLAY_LANE_TESTS,
        note: Some(format!(
            "e2e/sequence-overlay-lane.spec.ts; log em logs/{log}"
        )),
    })
}

/// The timeline test of the sequence with one of its simulations taken away
/// (`variable`): it has to fail.
fn fps_control(root: &Path, work: &Path, name: &str, variable: &str) -> Result<bool> {
    let report = work.join(format!("sequence-timeline-fps-{name}.json"));
    let log = fs::File::create(root.join(format!("logs/accept-s17-timeline-{name}.log")))?;
    Ok(crate::util::shim("pnpm")
        .args(["-C", "apps/desktop", "exec", "playwright", "test"])
        .arg("e2e/sequence-fps.spec.ts")
        .env("PARECEREDIT_SEQUENCE_TIMELINE_REPORT", &report)
        .env(variable, "1")
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .status()
        .context("failed to start pnpm")?
        .success())
}

/// S17-A3, the frame rate with 50 overlays and its control; S15-A1 and
/// S16-A5 again from the same run (item 26), right after the ceiling of the
/// machine.
fn timeline_metrics(root: &Path, work: &Path) -> Result<Vec<Metric>> {
    let ceiling = crate::sprint11::ceiling(root, "S17-teto-fps")?;
    let timeline = crate::sprint13::fps_metric(root, work)?;
    let report_path = work.join("sequence-timeline-fps.json");
    let text = fs::read_to_string(&report_path)
        .with_context(|| format!("no report at {}", report_path.display()))?;
    let report: Value = serde_json::from_str(&text)?;
    let count = |key: &str| report.get(key).and_then(Value::as_u64).unwrap_or(0);
    let (blocks, pieces) = (count("transitionBlocks"), count("musicPieces"));
    let rows: Vec<u64> = report
        .get("overlayBlocks")
        .and_then(Value::as_array)
        .map(|rows| rows.iter().filter_map(Value::as_u64).collect())
        .unwrap_or_default();
    let overlays_ok = rows == [25, 25];
    let control = fps_control(
        root,
        work,
        "controle",
        "PARECEREDIT_SEQUENCE_OVERLAYS_UNSIMULATED",
    )?;
    let base = timeline.note.clone().unwrap_or_default();
    let a3 = Metric {
        id: "S17-A3-fps".into(),
        description: "quadros por segundo da timeline de sequência com 50 sobreposições: 20 \
                      clipes, 2 h, 3000 cortes, a música e 19 transições (regra do S13-A4)"
            .into(),
        value: timeline.value,
        unit: "fps".into(),
        target: ">= 58, no máximo 5% dos quadros acima de 25 ms, 50 sobreposições desenhadas \
                 (25 em cada linha)"
            .into(),
        pass: timeline.pass && overlays_ok,
        note: Some(format!(
            "sobreposições desenhadas por linha: {rows:?}; {base}"
        )),
    };
    let control = Metric {
        id: "S17-A3-fps-controle".into(),
        description: "controle: o mesmo teste com as sobreposições sem simulação precisa \
                      reprovar"
            .into(),
        value: f64::from(u8::from(control)),
        unit: "passou (1) ou não (0)".into(),
        target: "0".into(),
        pass: !control,
        note: Some("log em logs/accept-s17-timeline-controle.log".into()),
    };
    let again = |id: &str, description: &str, pass: bool, note: String| Metric {
        id: id.into(),
        description: format!("de novo, ADR 0031: {description}"),
        value: timeline.value,
        unit: "fps".into(),
        target: timeline.target.clone(),
        pass,
        note: Some(note),
    };
    Ok(vec![
        ceiling,
        a3,
        control,
        again(
            "S17-S15-A1",
            "a timeline da sequência com os 50 trechos da música (S15-A1)",
            timeline.pass && pieces == 50,
            format!("{pieces} trechos desenhados"),
        ),
        again(
            "S17-S16-A5",
            "a timeline da sequência com as 19 transições (S16-A5)",
            timeline.pass && blocks == 19,
            format!("{blocks} transições desenhadas"),
        ),
    ])
}

/// Item 26: the metrics of Sprint 16 measured again, under ids of this
/// sprint. `keep` picks which of them count.
fn again_metrics(metrics: Vec<Metric>, keep: impl Fn(&str) -> bool) -> Vec<Metric> {
    metrics
        .into_iter()
        .filter(|metric| keep(&metric.id))
        .map(|mut metric| {
            metric.description = format!("de novo, ADR 0031: {}", metric.description);
            metric.id = format!("S17-{}", metric.id);
            metric
        })
        .collect()
}

/// The metrics a development run measures: all of them, unless
/// `PARECEREDIT_ACCEPT_ONLY` names some (exportacao, pulo, sobreposicao,
/// timeline, gestos, compat, regressao). The acceptance of the sprint always
/// runs without it.
fn wanted(group: &str) -> bool {
    std::env::var("PARECEREDIT_ACCEPT_ONLY").map_or(true, |only| {
        only.split(',').any(|name| name.trim() == group)
    })
}

pub fn measure(root: &Path) -> Result<Vec<Metric>> {
    let work = root.join("target/accept/sprint17");
    if work.exists() {
        fs::remove_dir_all(&work)?;
    }
    fs::create_dir_all(&work)?;
    fs::create_dir_all(root.join("logs"))?;
    let mut metrics = Vec::new();
    if wanted("exportacao") {
        metrics.push(export_metric(root)?);
    }
    if wanted("pulo") {
        metrics.extend(jump_group(root, &work)?);
    }
    if wanted("sobreposicao") || wanted("regressao") {
        crate::sprint00::build_app(root)?;
    }
    if wanted("sobreposicao") {
        metrics.extend(overlay_preview_metrics(root, &work)?);
    }
    if wanted("timeline") {
        metrics.extend(timeline_metrics(root, &work)?);
    }
    if wanted("gestos") {
        metrics.push(gesture_metric(root)?);
    }
    if wanted("compat") {
        metrics.push(crate::sprint13::compat_with_overlays(root)?);
    }
    if wanted("regressao") {
        metrics.extend(again_metrics(
            crate::sprint16::export_metrics(root)?,
            |id| id.starts_with("S16-A2"),
        ));
        metrics.extend(frame_again(crate::sprint16::frame_metrics(root, &work)?));
        metrics.extend(again_metrics(
            crate::sprint16::passage_metrics(root, &work)?,
            |id| id.starts_with("S16-A4"),
        ));
    }
    Ok(metrics)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample(clip: u64, media: f64, display: f64, callback: f64, music: f64) -> Value {
        json!({
            "settled": true, "clip": clip, "mediaTime": media,
            "displayTime": display, "callbackTime": callback, "music": [music],
        })
    }

    #[test]
    fn the_frame_of_a_jump_is_found_by_its_position_and_seen_when_revealed() {
        // One clip at 30 fps, a cut ending at frame 39 (1.3 s).
        let mut jump = sample(0, 1.3, 96.5, 99.9, -0.035);
        let report = json!({
            "clips": [{ "fps": 30.0 }],
            "samples": [
                sample(0, 1.1, 0.0, -16.6, 0.0),
                sample(0, 1.133_333, 33.3, 16.7, 0.0),
                jump.clone(),
                sample(0, 1.333_333, 166.7, 150.0, 0.001),
            ],
        });
        let ends = vec![vec![1.3]];
        let judged = jump_music(&report, &ends).unwrap();
        assert_eq!(judged.cuts, 1);
        assert_eq!(judged.found, 1);
        assert_eq!(judged.with_signature, 1);
        assert_eq!(judged.inside, 0, "-35 ms is out at the early end");
        assert_eq!((judged.outside, judged.outside_misses), (3, 0));

        // Measured at its callback (99.9); a still lifted 20 ms later shows
        // it then: -15 ms, inside.
        jump["revealTime"] = json!(119.9);
        let report = json!({ "clips": [{ "fps": 30.0 }], "samples": [jump] });
        let judged = jump_music(&report, &ends).unwrap();
        assert_eq!(judged.inside, 1);
    }

    #[test]
    fn a_jump_whose_frame_is_not_sampled_is_a_miss() {
        let report = json!({
            "clips": [{ "fps": 30.0 }],
            "samples": [sample(0, 1.1, 0.0, -16.6, 0.0), sample(0, 1.5, 33.0, 16.0, 0.0)],
        });
        let judged = jump_music(&report, &[vec![1.3]]).unwrap();
        assert_eq!((judged.cuts, judged.found, judged.inside), (1, 0, 0));
    }
}
