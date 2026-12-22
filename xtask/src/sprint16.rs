//! Sprint 16 acceptance (rules of docs/adr/0030-decisoes-da-sprint-16.md,
//! items 15 to 19, fixed before measuring):
//!
//! - S16-A1, S16-A2 (but its clock) and S16-A3: the `METRIC s16a1`, `s16a2`
//!   and `s16a3` lines of `ae-batch --test transitions`, a real export of
//!   the sequence of four solid colours with a tone each.
//! - S16-A2, its clock: the sequence of three clips of 30 s of
//!   `fala-base.mp4` in 1080p30, with subtitles and the voice chain,
//!   exported with and without its two transitions, the median of 3 runs of
//!   each, after one run of each that is not counted.
//! - S16-A4: the frame after the cut of each transition of the project of
//!   S14-A3, on the stage of the page (`sequence-colour.spec.ts`) against
//!   the export; and the passages of the project of S14-A2 with every clip
//!   coming in by a dissolve, and then by a black, in the probe of the app,
//!   by the rule of item 12 for the layers inside the windows.
//! - S16-A5: the e2e of the timeline (`sequence-timeline.spec.ts`), and the
//!   timeline of 20 clips with 19 transitions by the report of
//!   `sequence-fps.spec.ts` (the rule of S13-A4), with the transitions not
//!   simulated as the control, which must fail.
//! - S16-A6: the `METRIC s16a6` lines of `ae-interop --test roundtrip`: a
//!   sequence with transitions of both kinds in the three formats, read back
//!   by the independent parser of S13-A3, transitions included, at three
//!   rates, with its controls; S13-A3 and S10-A1 in the same run.
//! - S16-A7: the compatibility of S13-A5 with a transition in the project,
//!   by the CLI of v2.0.0 built from its tag.
//! - Regressions, no limit changed: the ceiling of the machine right before
//!   the timeline, S13-A4 and S15-A1 from the same run as S16-A5, and
//!   S14-A4 with the guard of ADR 0028 on the project without transitions
//!   (S14-A4 only as a diagnostic, as in Sprint 15).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use anyhow::{bail, Context, Result};
use serde_json::Value;

use ae_core::sequence::TransitionKind;
use ae_core::time::Micros;

use crate::accept::Metric;
use crate::sprint14::{self, PlacedClip};

/// The tests of `sequence-timeline.spec.ts`.
const TIMELINE_TESTS: u32 = 14;
const MAX_CLICK_DB: f64 = -50.0;
const MAX_MISSING_DB: f64 = -60.0;

/// The `METRIC <label> {json}` lines of the test `test` of `krate`, with
/// whether it passed; its output goes to `logs/<log>`.
pub(crate) fn json_lines(
    root: &Path,
    krate: &str,
    test: &str,
    log: &str,
) -> Result<(Vec<(String, Value)>, bool)> {
    let output = Command::new(env!("CARGO"))
        .current_dir(root)
        .args(["test", "-p", krate, "--test", test, "--"])
        .args(["--nocapture", "--test-threads=1"])
        .env("AE_REQUIRE_H264", "1")
        .stdin(Stdio::null())
        .output()
        .context("failed to start cargo test")?;
    let text =
        String::from_utf8_lossy(&[&output.stdout[..], &output.stderr[..]].concat()).into_owned();
    fs::write(root.join("logs").join(log), &text)?;
    let mut lines = Vec::new();
    for line in text.lines() {
        let Some((_, rest)) = line.split_once("METRIC ") else {
            continue;
        };
        let Some((label, json)) = rest.split_once(' ') else {
            continue;
        };
        if let Ok(value) = serde_json::from_str::<Value>(json) {
            lines.push((label.to_owned(), value));
        }
    }
    Ok((lines, output.status.success()))
}

pub(crate) fn number(line: &Value, key: &str) -> Result<f64> {
    line.get(key)
        .and_then(Value::as_f64)
        .with_context(|| format!("the METRIC line has no {key}"))
}

pub(crate) fn flag(line: &Value, key: &str) -> bool {
    line.get(key).and_then(Value::as_bool) == Some(true)
}

fn numbers(line: &Value, key: &str) -> Vec<f64> {
    line.get(key)
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(Value::as_f64).collect())
        .unwrap_or_default()
}

/// S16-A1, S16-A2 (but its clock) and S16-A3, from the export test.
pub(crate) fn export_metrics(root: &Path) -> Result<Vec<Metric>> {
    let log = "accept-s16-exportacao.log";
    let (lines, passed) = json_lines(root, "ae-batch", "transitions", log)?;
    let line = |label: &str| {
        lines
            .iter()
            .find(|(name, _)| name == label)
            .map(|(_, value)| value.clone())
            .with_context(|| format!("the export test printed no METRIC {label}: see logs/{log}"))
    };
    let (a1, a2, a3) = (line("s16a1")?, line("s16a2")?, line("s16a3")?);

    let frames = number(&a1, "frames")?;
    let formula = number(&a1, "formulaFrames")?;
    let luma = number(&a1, "blackLuma")?;
    let a1_pass =
        passed && frames == 240.0 && flag(&a1, "endsOk") && formula == 45.0 && luma < 20.0;

    let worst = number(&a2, "worstDifference")? * 100.0;
    let (with, without) = (number(&a2, "framesWith")?, number(&a2, "framesWithout")?);
    let (windows, window_frames, main) = (
        number(&a2, "windows")?,
        number(&a2, "windowFrames")?,
        number(&a2, "mainFrames")?,
    );
    let (plain_windows, plain_main) = (
        number(&a2, "plainWindows")?,
        number(&a2, "plainMainFrames")?,
    );
    let counts_ok = windows == 3.0
        && window_frames == 45.0
        && main + window_frames == with
        && plain_windows == 0.0
        && plain_main == without;

    let clicks = numbers(&a3, "clicksDb");
    let loudest = clicks.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let control_click = number(&a3, "controlClickDb")?;
    let dip = number(&a3, "dipDb")?;
    let missing = numbers(&a3, "missingHandleDb");
    let missing_worst = missing.iter().copied().fold(f64::NEG_INFINITY, f64::max);

    Ok(vec![
        Metric {
            id: "S16-A1".into(),
            description: "exportação de 4 vídeos de cor sólida com 3 transições de 15 quadros \
                          (dissolver com alças, dissolver sem alças, preto): quadros da janela a \
                          até 8% da fórmula do item 9a, pontas no quadro ± 1, meio do preto escuro"
                .into(),
            value: formula,
            unit: "quadros na fórmula, de 45".into(),
            target: "45 de 45, as 6 pontas no quadro ± 1, luma do meio do preto < 20".into(),
            pass: a1_pass,
            note: Some(format!(
                "pontas (primeiro e último quadro misturado) {}, esperadas 53..67, 113..127 e \
                 173..187; pior quadro a {:.1}% da fórmula; luma do meio do preto {luma:.1}; \
                 {frames} quadros; log em logs/{log}",
                a1.get("ends").map_or(String::new(), Value::to_string),
                number(&a1, "worstFormula")? * 100.0,
            )),
        },
        Metric {
            id: "S16-A1-controles".into(),
            description: "controles: sem transições não há janela; sem a alça do 1º vídeo, o \
                          lado dele depois do corte é vermelho, e não laranja"
                .into(),
            value: f64::from(
                u8::from(flag(&a1, "controlNoWindow")) + u8::from(flag(&a1, "controlNoHandle")),
            ),
            unit: "de 2".into(),
            target: "2".into(),
            pass: flag(&a1, "controlNoWindow") && flag(&a1, "controlNoHandle"),
            note: None,
        },
        Metric {
            id: "S16-A2".into(),
            description: "fora das janelas, diferença média por pixel da exportação com \
                          transições contra a mesma sem elas (regra do S9-A3), pior quadro"
                .into(),
            value: worst,
            unit: "% de 255".into(),
            target: "<= 1, com o mesmo número de quadros".into(),
            pass: passed && with == without && worst <= 1.0,
            note: Some(format!(
                "{with} quadros com transições, {without} sem; {} quadros comparados; média {:.4}%",
                number(&a2, "compared")?,
                number(&a2, "meanDifference")? * 100.0
            )),
        },
        Metric {
            id: "S16-A2-codificacoes".into(),
            description: "quadros codificados uma vez (os clipes) e duas (as janelas), pela \
                          contagem da exportação"
                .into(),
            value: window_frames,
            unit: "quadros codificados duas vezes".into(),
            target: "45 (3 janelas de 15), e clipes + janelas = todos os quadros".into(),
            pass: counts_ok,
            note: Some(format!(
                "com transições: {windows} janelas, {window_frames} quadros nelas, {main} nos \
                 clipes, {with} no arquivo; sem: {plain_windows} janelas, {plain_main} quadros"
            )),
        },
        Metric {
            id: "S16-A3-cliques".into(),
            description: "resíduo do passa-altas de 8ª ordem em 10 kHz (item 17, emendado) em \
                          cada janela, 20 ms antes e depois incluídos, contra o pico do som"
                .into(),
            value: loudest,
            unit: "dB, pior janela".into(),
            target: format!("<= {MAX_CLICK_DB}"),
            pass: passed && clicks.len() == 3 && loudest <= MAX_CLICK_DB,
            note: Some(format!("T1, T2 e T3: {clicks:.1?} dB")),
        },
        Metric {
            id: "S16-A3-controle".into(),
            description: "controle: um corte seco entre os tons de 1 kHz e 1,7 kHz, pelo mesmo AAC"
                .into(),
            value: control_click,
            unit: "dB".into(),
            target: format!("> {MAX_CLICK_DB}"),
            pass: control_click > MAX_CLICK_DB,
            note: None,
        },
        Metric {
            id: "S16-A3-nivel".into(),
            description: "na dissolução com alças (T1), a janela de 50 ms mais baixa contra a \
                          mediana do som antes dela"
                .into(),
            value: dip,
            unit: "dB abaixo".into(),
            target: "<= 3".into(),
            pass: passed && dip <= 3.0,
            note: Some(format!(
                "mediana antes {:.2} dB, mais baixa na janela {:.2} dB",
                number(&a3, "medianBeforeDb")?,
                number(&a3, "lowestInDissolveDb")?
            )),
        },
        Metric {
            id: "S16-A3-alca".into(),
            description: "na dissolução sem alças (T2), o tom do clipe que entra antes do corte e \
                          o do que sai depois dele, pelo Goertzel, contra o pico do som"
                .into(),
            value: missing_worst,
            unit: "dB, o mais alto".into(),
            target: format!("< {MAX_MISSING_DB}"),
            pass: passed && missing.len() == 2 && missing_worst < MAX_MISSING_DB,
            note: Some(format!(
                "antes e depois do corte: {missing:.1?} dB; o tom que entra, já depois do \
                 corte: {:.1} dB",
                number(&a3, "toneAfterCutDb")?
            )),
        },
    ])
}

/// The words of a transcript of `duration`: a word every half second, as
/// the projects of Sprint 14.
fn words(asset: ae_core::project::AssetId, duration: Micros) -> Vec<ae_core::words::Word> {
    use ae_core::words::{Word, WordId};
    let words = sprint14::WORDS;
    (0..)
        .map(|n: i64| (n, Micros(250_000 + n * 500_000)))
        .take_while(|(_, start)| start.0 + 400_000 < duration.0)
        .map(|(n, start)| Word {
            id: WordId(0),
            asset_id: asset,
            text: words[n as usize % words.len()].into(),
            heard: words[n as usize % words.len()].into(),
            start,
            end: Micros(start.0 + 400_000),
            confidence: 1.0,
            speaker: None,
            is_filler: false,
        })
        .collect()
}

/// The sequence of the clock of S16-A2 (item 16): three clips of 30 s of
/// `source` (`fala-base.mp4` in 1080p30), with subtitles and the voice
/// chain, and, with `transitions`, a dissolve into the second and a black
/// into the third, of 500 ms.
fn clock_project(work: &Path, source: &Path, transitions: bool) -> Result<PathBuf> {
    use ae_core::ops::SourceRange;
    use ae_core::sequence::{Transition, DEFAULT_TRANSITION};
    use ae_store::{fast_hash, Change, NewAsset, ProjectStore, TranscriptInfo, TranscriptRecord};
    let name = if transitions {
        "tempo com transições.autoedit"
    } else {
        "tempo sem transições.autoedit"
    };
    let project = work.join(name);
    if project.exists() {
        fs::remove_file(&project)?;
    }
    let mut store = ProjectStore::create(&project, "Tempo", "accept")?;
    let info = ae_media::probe(Path::new("ffprobe"), source)?;
    let flags = ae_media::classify(&info, source);
    let asset = store.add_asset(NewAsset {
        original_path: &source.to_string_lossy(),
        fast_hash: &fast_hash(source)?,
        probe: &info,
        flags,
    })?;
    store.apply(
        "transcript.set",
        vec![Change::Transcript {
            asset_id: asset.id,
            before: None,
            after: Some(TranscriptRecord {
                info: TranscriptInfo {
                    model: "accept".into(),
                    language: "pt".into(),
                    cache_key: "accept".into(),
                },
                words: words(asset.id, info.duration),
            }),
        }],
    )?;
    let template = ae_subtitles::builtin_template("minimalista")
        .context("the built-in template minimalista is missing")?;
    ae_captions::set_template(&mut store, &asset, template)?;
    ae_audio::set_chain(&mut store, &asset, &ae_audio::VoiceChain::default())?;
    let range =
        |start: i64| SourceRange::new(Micros(start * 1_000_000), Micros((start + 30) * 1_000_000));
    ae_sequence::start(&mut store, std::slice::from_ref(&asset), "sequence.start")?;
    let first = ae_sequence::Sequence::read(&store)?
        .clips
        .first()
        .context("the sequence started without its clip")?
        .id;
    ae_sequence::trim(&mut store, first, range(0))?;
    ae_sequence::insert(&mut store, &asset, range(7), 1)?;
    ae_sequence::insert(&mut store, &asset, range(14), 2)?;
    if transitions {
        let ids: Vec<_> = ae_sequence::Sequence::read(&store)?
            .clips
            .iter()
            .map(|clip| clip.id)
            .collect();
        for (id, kind) in ids
            .into_iter()
            .skip(1)
            .zip([TransitionKind::Dissolve, TransitionKind::Black])
        {
            ae_sequence::set_transition(
                &mut store,
                id,
                Transition {
                    kind,
                    duration: DEFAULT_TRANSITION,
                },
            )?;
        }
    }
    Ok(project)
}

/// Exports `project` as the app does, under `work`: its report and the
/// seconds it took.
fn timed_export(
    project: &Path,
    work: &Path,
    output: &Path,
) -> Result<(ae_batch::SequenceExported, f64)> {
    let store = ae_store::ProjectStore::open(project)?;
    let encoders = ae_media::available_h264_encoders(Path::new("ffmpeg"));
    let models = ae_transcribe::ModelStore::new(work.join("modelos"));
    let catalog = ae_effects::Catalog::load(&work.join("biblioteca"), &work.join("importados"))?;
    let fonts = ae_subtitles::builtin_fonts();
    let env = ae_batch::Environment {
        ffmpeg: Path::new("ffmpeg"),
        ffprobe: Path::new("ffprobe"),
        cache: &work.join("cache"),
        models: &models,
        fonts: &fonts,
        encoders: &encoders,
        use_gpu: false,
        sounds: &catalog,
        luts: &work.join("luts"),
    };
    let started = Instant::now();
    let exported = ae_batch::export_sequence(
        &store,
        output,
        ae_export::ExportSettings::default(),
        &env,
        &ae_tasks::CancelToken::new(),
        |_| {},
    )?;
    Ok((exported, started.elapsed().as_secs_f64()))
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied().unwrap_or(f64::NAN)
}

/// S16-A2, its clock (item 16).
fn clock_metric(root: &Path, work: &Path) -> Result<Metric> {
    let work = work.join("tempo");
    fs::create_dir_all(&work)?;
    let fixture = root.join("tests/fixtures/fala-base.mp4");
    if !fixture.is_file() {
        bail!(
            "{} is missing: run `cargo xtask fixtures` first",
            fixture.display()
        );
    }
    // The fixture in 1080p30, a copy under `target/`.
    let source = work.join("fala-base 1080p30.mp4");
    let status = Command::new("ffmpeg")
        .args(["-hide_banner", "-v", "error", "-nostdin", "-y", "-i"])
        .arg(&fixture)
        .args([
            "-vf",
            "scale=1920:1080:flags=lanczos,fps=30",
            "-c:v",
            "libx264",
        ])
        .args([
            "-preset", "veryfast", "-crf", "18", "-pix_fmt", "yuv420p", "-c:a", "copy",
        ])
        .arg(&source)
        .stdin(Stdio::null())
        .status()
        .context("failed to start ffmpeg")?;
    if !status.success() {
        bail!("ffmpeg could not make the 1080p30 copy of the fixture");
    }
    let plain = clock_project(&work, &source, false)?;
    let with = clock_project(&work, &source, true)?;
    let output = work.join("tempo.mp4");
    // One run of each, not counted: the cache of the voice and of the
    // subtitles is filled for both alike.
    timed_export(&plain, &work, &output)?;
    let (exported, _) = timed_export(&with, &work, &output)?;
    let (mut plain_times, mut with_times) = (Vec::new(), Vec::new());
    for _ in 0..3 {
        plain_times.push(timed_export(&plain, &work, &output)?.1);
        with_times.push(timed_export(&with, &work, &output)?.1);
    }
    let (plain_median, with_median) = (median(plain_times.clone()), median(with_times.clone()));
    let extra = (with_median / plain_median - 1.0) * 100.0;
    Ok(Metric {
        id: "S16-A2-tempo".into(),
        description: "tempo a mais da exportação com transições: três clipes de 30 s da \
                      fala-base.mp4 em 1080p30, com legendas e cadeia de voz, e duas transições \
                      de 500 ms, mediana de 3 rodadas de cada"
            .into(),
        value: extra,
        unit: "%".into(),
        target: "<= 25".into(),
        pass: extra <= 25.0 && exported.windows == 2,
        note: Some(format!(
            "sem transições {plain_times:.2?} s (mediana {plain_median:.2}), com {with_times:.2?} \
             s (mediana {with_median:.2}); uma rodada de cada antes, sem contar; {} janelas, {} \
             quadros nelas, {} nos clipes; a cópia em 1080p30 da fixture fica em target/",
            exported.windows, exported.window_frames, exported.main_frames
        )),
    })
}

/// S16-A4, the frame (item 18): the project of S14-A3 with a dissolve into
/// its second clip and a black into its third. On the first frame after each
/// cut, the middle of its window, the stage of the page with the lossless
/// frame of each source against the export.
pub(crate) fn frame_metrics(root: &Path, work: &Path) -> Result<Vec<Metric>> {
    let work = work.join("quadro");
    fs::create_dir_all(&work)?;
    let (project, _rates) = sprint14::framing_project(root, &work, &|index| match index {
        1 => Some(TransitionKind::Dissolve),
        2 => Some(TransitionKind::Black),
        _ => None,
    })?;
    let (clips, _rate) = sprint14::placed_clips(&project, &work)?;
    let exported = work.join("transições.mp4");
    sprint14::export_project(&project, &work, &exported, None)?;

    let data = crate::sprint00::fresh_app_data(&work.join("app"))?;
    let app_luts = data.join("Roaming").join("ParecerEdit").join("luts");
    fs::create_dir_all(&app_luts)?;
    for entry in fs::read_dir(work.join("luts"))? {
        let entry = entry?;
        fs::copy(entry.path(), app_luts.join(entry.file_name()))?;
    }
    let dump = sprint14::project_probe(
        root,
        &work,
        &project,
        "transicoes",
        true,
        serde_json::json!({ "dump": true }),
        &data,
    )?;
    let folder = work.join("palco");
    fs::create_dir_all(&folder)?;
    fs::write(folder.join("dump.json"), serde_json::to_vec(&dump)?)?;

    let info = ae_media::probe(Path::new("ffprobe"), &exported)?;
    let video = info.video.as_ref().context("the export has no picture")?;
    let (width, height) = (video.width as usize, video.height as usize);
    let size = width * height * 3;
    let store = ae_store::ProjectStore::open(&project)?;
    let assets = store.assets()?;
    let first = sprint14::FRAMING_FIRST;
    let last = first + sprint14::FRAMING_FRAMES - 1;
    // The frame after each cut: the first of the clip coming in.
    let cut_of = |clip: &PlacedClip| -> Result<i64> {
        let output = crate::sprint04::output_frame(&clip.kept, first)
            .context("the first frame of a clip is not kept")?;
        Ok(clip.export_frame + output)
    };
    let source_frame = |clip: usize, frame: i64| -> Result<Vec<u8>> {
        let asset = assets
            .get(clip)
            .with_context(|| format!("no video for clip {clip}"))?;
        let frames = sprint14::decode_read(
            Path::new(&asset.original_path),
            &[frame].into(),
            size,
            sprint14::source_reading(asset),
        )?;
        frames.into_iter().next().context("no frame decoded")
    };
    // The two transitions, and the dissolve again with the stage that waits
    // given the frame the export mixes there, the first of the handle, in
    // place of the last frame of its clip: the diagnostic that parts the
    // still side of item 12 from the rest of the picture.
    let kinds = [
        (1usize, TransitionKind::Dissolve, last),
        (2, TransitionKind::Black, last),
        (1, TransitionKind::Dissolve, last + 1),
    ];
    let mut manifest = Vec::new();
    let mut wanted = std::collections::BTreeSet::new();
    let mut comings = Vec::new();
    let mut leavings = Vec::new();
    // A frame of the first clip alone, out of the window: the columns of
    // its picture, between its bars, for the guard.
    let alone_frame = clips
        .first()
        .context("the project has no clip")?
        .export_frame
        + sprint14::FRAMING_FRAMES / 2;
    wanted.insert(alone_frame);
    for (index, &(clip, kind, leaving)) in kinds.iter().enumerate() {
        let placed = clips
            .get(clip)
            .context("the project has fewer than 3 clips")?;
        wanted.insert(cut_of(placed)?);
        let coming = source_frame(clip, first)?;
        let file = format!("fonte-{index}.rgb");
        fs::write(folder.join(&file), &coming)?;
        comings.push(coming);
        let partner = if kind == TransitionKind::Dissolve {
            let file = format!("fonte-{index}-sai.rgb");
            let frame = source_frame(clip - 1, leaving)?;
            fs::write(folder.join(&file), &frame)?;
            leavings.push(Some(frame));
            Some(file)
        } else {
            leavings.push(None);
            None
        };
        manifest.push(serde_json::json!({
            "clip": clip,
            "sourceUs": ((first as f64 + 0.5) / placed.fps * 1e6).round() as i64,
            "source": file,
            "sourceWidth": width,
            "sourceHeight": height,
            "neighbour": null,
            "partner": partner,
        }));
    }
    fs::write(
        folder.join("manifest.json"),
        serde_json::to_vec(&serde_json::json!({
            "width": width,
            "height": height,
            "samples": manifest,
        }))?,
    )?;
    let log = "accept-playwright-s16-quadro.log";
    let passed = crate::sprint09::playwright(
        root,
        "e2e/sequence-colour.spec.ts",
        log,
        &[("PARECEREDIT_STAGE_DUMP", &folder)],
    )?;
    let results: Value = serde_json::from_str(
        &fs::read_to_string(folder.join("results.json"))
            .with_context(|| format!("the browser test wrote no results: see logs/{log}"))?,
    )?;
    if !passed {
        bail!("the browser test failed: see logs/{log}");
    }
    if let Some(errors) = results.get("errors").and_then(Value::as_array) {
        if !errors.is_empty() {
            bail!("the page failed: {errors:?}");
        }
    }
    let captures: Vec<String> = results
        .get("captures")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    if captures.len() != kinds.len() {
        bail!("{} of {} frames captured", captures.len(), kinds.len());
    }
    let export_frames =
        sprint14::decode_read(&exported, &wanted, size, sprint14::file_reading(&exported)?)?;
    let mut lines = Vec::new();
    let (mut worst, mut control_least, mut handle) = (0.0_f64, f64::INFINITY, f64::NAN);
    let mut worst_black = 0.0_f64;
    for (index, &(clip, kind, leaving)) in kinds.iter().enumerate() {
        let cut = cut_of(&clips[clip])?;
        let position = wanted
            .iter()
            .position(|&frame| frame == cut)
            .context("an export frame was not decoded")?;
        let export = &export_frames[position];
        let shown = sprint14::decode_picture(&folder.join(&captures[index]), size)?;
        let difference = sprint14::region_difference(export, &shown, width, 0..width, 0..height, 0);
        // The control: the frame of the clip coming in alone, unmixed.
        let alone =
            sprint14::region_difference(&comings[index], &shown, width, 0..width, 0..height, 0);
        if leaving != last {
            handle = difference;
            lines.push(format!(
                "diagnóstico, o palco que espera com o 1º quadro da alça, como a exportação: \
                 {difference:.3} %"
            ));
            continue;
        }
        worst = worst.max(difference);
        control_least = control_least.min(alone);
        if kind == TransitionKind::Black {
            worst_black = worst_black.max(difference);
        }
        let opacity = results
            .get("opacities")
            .and_then(|list| list.get(index))
            .map_or(String::new(), Value::to_string);
        lines.push(format!(
            "{} no clipe {clip}, quadro {cut} da exportação: {difference:.3} %; o clipe que \
             entra sozinho: {alone:.3} %; opacidades {opacity}",
            if kind == TransitionKind::Dissolve {
                "dissolver"
            } else {
                "preto"
            }
        ));
    }
    // The guard of item 18 (b): the two captures of the dissolve differ by
    // the still side alone, w_A × |A(N−1) − A(N)| over the picture of A.
    let frame_of = |frame: i64| -> Result<&Vec<u8>> {
        let position = wanted
            .iter()
            .position(|&wanted| wanted == frame)
            .context("an export frame was not decoded")?;
        Ok(&export_frames[position])
    };
    let columns = sprint14::picture_columns(&[frame_of(alone_frame)?.as_slice()], width);
    let (held, at_handle) = (
        sprint14::decode_picture(&folder.join(&captures[0]), size)?,
        sprint14::decode_picture(&folder.join(&captures[2]), size)?,
    );
    let captures_apart =
        sprint14::region_difference(&held, &at_handle, width, 0..width, 0..height, 0);
    let (Some(Some(last_frame)), Some(Some(handle_frame))) = (leavings.first(), leavings.get(2))
    else {
        bail!("the frames of the clip leaving were not decoded");
    };
    let step = sprint14::region_difference(
        last_frame,
        handle_frame,
        width,
        columns.clone(),
        0..height,
        0,
    );
    let weight = 0.5;
    let expected_apart = weight * step * columns.len() as f64 / width as f64;
    let guard_ok = (captures_apart - expected_apart).abs() <= 0.1;
    let note = format!(
        "{}; no dissolver, a prévia mostra o último quadro do clipe que sai, e a exportação o \
         primeiro da alça dele (ADR 0030, item 12); log em logs/{log}",
        lines.join("; ")
    );
    Ok(vec![
        Metric {
            id: "S16-A4-quadro-alca".into(),
            description: "critério (a) da emenda do item 18: o mesmo dissolver com o palco que \
                          espera desenhado com o quadro que a exportação mistura ali (o 1º da \
                          alça), no lugar do último do clipe, contra a exportação"
                .into(),
            value: handle.max(worst_black),
            unit: "% de 255, pior transição".into(),
            target: "<= 1".into(),
            pass: handle.max(worst_black) <= 1.0,
            note: Some(format!("dissolver {handle:.3} %, preto {worst_black:.3} %")),
        },
        Metric {
            id: "S16-A4-quadro-guarda".into(),
            description: "guarda (b) da emenda do item 18: as duas capturas do dissolver diferem \
                          só pelo lado parado, w_A × |A(N−1) − A(N)| nas colunas da imagem do \
                          1º clipe"
                .into(),
            value: captures_apart,
            unit: "% de 255".into(),
            target: format!("{expected_apart:.3} ± 0,1"),
            pass: guard_ok,
            note: Some(format!(
                "w_A = {weight}; |A(N−1) − A(N)| = {step:.3} % nas colunas {}..{} de {width}",
                columns.start, columns.end
            )),
        },
        Metric {
            id: "S16-A4-quadro".into(),
            description: "diferença absoluta média entre o palco da página (regra de captura do \
                          S14-A3) e a exportação no quadro do meio de cada transição (o primeiro \
                          depois do corte): um dissolver e um preto no projeto do S14-A3"
                .into(),
            value: worst,
            unit: "% de 255, pior transição".into(),
            target: "<= 1 (com a ressalva do ADR 0030, item 18: vale o S16-A4-quadro-alca \
                     com a guarda)"
                .into(),
            pass: worst <= 1.0,
            note: Some(note),
        },
        Metric {
            id: "S16-A4-quadro-controle".into(),
            description: "controle: a captura contra o quadro do clipe que entra sozinho, sem a \
                          mistura, menor diferença"
                .into(),
            value: control_least,
            unit: "% de 255".into(),
            target: "> 1".into(),
            pass: control_least > 1.0,
            note: None,
        },
    ])
}

/// The window into a clip, (before, after) frames of the sequence, and the
/// frames the clip keeps, at the rate of the sequence.
struct ClipWindow {
    entry: Option<(i64, i64)>,
    kept: Vec<ae_core::timemap::FrameSpan>,
}

/// Samples of the stage on screen whose layers are of another clip than its
/// picture, or that the screen does not show, out of all of them, by the
/// rule of S16-A4 (ADR 0030, item 12): inside the window of a transition,
/// both stages may be on screen, and the one of the sample must be shown
/// with the layers of its clip; out of the windows, the rule of S14-A2 (the
/// stage of the sample alone on screen).
///
/// A sample is inside a window when the middle of its frame, counted in the
/// output of its clip (the cuts inside the clip closed), is among the first `after` frames
/// of the clip or the last `before` before the next one, with one frame of
/// margin. Returns (wrong, all, inside).
fn window_layer_swaps(
    report: &Value,
    windows: &[ClipWindow],
    sequence_fps: f64,
) -> Result<(usize, usize, usize)> {
    let samples = report
        .get("samples")
        .and_then(Value::as_array)
        .context("the probe reported no samples")?;
    let (mut wrong, mut inside) = (0, 0);
    for sample in samples {
        let clip = sample.get("clip").and_then(Value::as_u64);
        let layers = sample.get("layers").and_then(Value::as_array);
        let element = sample.get("element").and_then(Value::as_u64);
        let opacity = sample.get("opacity").and_then(Value::as_array);
        let time = sample.get("mediaTime").and_then(Value::as_f64);
        let (Some(clip), Some(layers), Some(element), Some(opacity), Some(time)) =
            (clip, layers, element, opacity, time)
        else {
            wrong += 1;
            continue;
        };
        let index = clip as usize;
        let Some(window) = windows.get(index) else {
            wrong += 1;
            continue;
        };
        // The frame of the sequence grid the middle of the frame of the
        // video falls in: the start of a frame of 25 fps can fall a hair
        // before the frame of 30 fps it is kept in.
        let video_fps = report
            .get("clips")
            .and_then(|clips| clips.get(index))
            .and_then(|info| info.get("fps"))
            .and_then(Value::as_f64)
            .unwrap_or(sequence_fps);
        let source = ((time + 0.5 / video_fps) * sequence_fps).floor() as i64;
        let output = crate::sprint04::output_frame(&window.kept, source);
        let frames: i64 = window.kept.iter().map(|span| span.end - span.start).sum();
        let after = window.entry.map(|(_, after)| after);
        let before = windows
            .get(index + 1)
            .and_then(|next| next.entry)
            .map(|(before, _)| before);
        let in_window = output.is_some_and(|output| {
            after.is_some_and(|after| output < after + 1)
                || before.is_some_and(|before| frames - 1 - output < before + 1)
        });
        let of = |index: u64| opacity.get(index as usize).and_then(Value::as_str);
        let shown = of(element).is_some_and(|value| value != "0");
        let alone = shown && of(1 - element.min(1)) == Some("0");
        let own = layers.len() == 4 && layers.iter().all(|layer| layer.as_u64() == Some(clip));
        inside += usize::from(in_window);
        let ok = own && if in_window { shown } else { alone };
        wrong += usize::from(!ok);
    }
    Ok((wrong, samples.len(), inside))
}

/// The window and the kept frames of each clip of `project`, and the rate
/// of the sequence.
fn project_windows(project: &Path, work: &Path) -> Result<(Vec<ClipWindow>, f64)> {
    let store = ae_store::ProjectStore::open(project)?;
    let catalog = ae_effects::Catalog::load(&work.join("biblioteca"), &work.join("importados"))?;
    let preview = ae_batch::sequence_preview(
        &store,
        &catalog,
        &work.join("cache"),
        ae_export::ExportPreset::Original,
    )?;
    let rate = preview.rate.as_rational();
    let fps = rate.num() as f64 / rate.den() as f64;
    Ok((
        preview
            .clips
            .iter()
            .map(|clip| ClipWindow {
                entry: clip.entry.map(|window| (window.before, window.after)),
                kept: clip.kept_frames.clone(),
            })
            .collect(),
        fps,
    ))
}

/// S16-A4, the passages (item 18): the project of S14-A2 with every clip
/// but the first coming in by a dissolve, and then by a black, in the probe
/// of the app.
pub(crate) fn passage_metrics(root: &Path, work: &Path) -> Result<Vec<Metric>> {
    let mut metrics = Vec::new();
    for (kind, name) in [
        (TransitionKind::Dissolve, "dissolver"),
        (TransitionKind::Black, "preto"),
    ] {
        let work = work.join(format!("passagens-{name}"));
        fs::create_dir_all(&work)?;
        let (project, _rates) = sprint14::transition_project(root, &work, kind)?;
        let (windows, sequence_fps) = project_windows(&project, &work)?;
        let data = crate::sprint00::fresh_app_data(&work.join("app"))?;
        let report = sprint14::passage_probe(root, &work, &project, true, &data)?;
        fs::write(
            root.join(format!("logs/accept-s16-passagens-{name}.json")),
            serde_json::to_vec(&report)?,
        )?;
        let finished = report.get("finished").and_then(Value::as_bool) == Some(true);
        let clips = report
            .get("clips")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        let with_window = windows
            .iter()
            .filter(|window| window.entry.is_some())
            .count();
        let passages = crate::sprint13::judge_passages(&report)?;
        let needed = (passages.total as f64 * 0.95).ceil() as usize;
        let jumps = sprint14::judge_jumps(&report)?;
        let jumps_needed = (jumps.total as f64 * 0.95).ceil() as usize;
        let (wrong, samples, inside) = window_layer_swaps(&report, &windows, sequence_fps)?;
        let (guard, failing, _, _) = sprint14::ressalva_guard(&report, None)?;
        let shares = sprint14::sound_shares(&report, 0.0)?;
        let worst_voice = shares.iter().map(|share| share.1).fold(1.0, f64::min);
        metrics.extend([
            Metric {
                id: format!("S16-A4-passagens-{name}"),
                description: format!(
                    "passagens na prévia da sequência com uma transição ({name}, 500 ms) em \
                     cada clipe menos o primeiro, em dia (|atraso| <= 1 quadro, regra do \
                     S13-A1) e no quadro certo, contadas no corte; 51 clipes do projeto do \
                     S14-A2"
                ),
                value: passages.on_time as f64,
                unit: format!("de {}", passages.total),
                target: format!(">= {needed} e 0 quadros errados"),
                pass: finished
                    && clips == 51
                    && with_window == 50
                    && passages.total >= 50
                    && passages.wrong == 0
                    && passages.on_time >= needed,
                note: Some(format!(
                    "atraso de {:.2} a {:.2} quadro; {} errados ({} sem os quadros da regra); \
                     {with_window} janelas; sonda do app (WebView2); relatório em \
                     logs/accept-s16-passagens-{name}.json",
                    passages.earliest, passages.latest, passages.wrong, passages.not_found
                )),
            },
            Metric {
                id: format!("S16-A4-pulos-{name}"),
                description: "pulos dos cortes dentro dos clipes, pela regra do S14-A2".into(),
                value: jumps.on_time as f64,
                unit: format!("de {}", jumps.total),
                target: format!(">= {jumps_needed} e 0 quadros errados"),
                pass: jumps.total >= 50 && jumps.wrong == 0 && jumps.on_time >= jumps_needed,
                note: Some(format!("{} no quadro errado", jumps.wrong)),
            },
            Metric {
                id: format!("S16-A4-camadas-{name}"),
                description: "amostras do palco com as camadas de outro clipe que o da imagem, \
                              ou fora da tela, pela regra do S16-A4 (item 12): nas janelas, os \
                              dois palcos podem estar na tela"
                    .into(),
                value: wrong as f64,
                unit: format!("de {samples} amostras ({inside} nas janelas)"),
                target: "0".into(),
                pass: samples > 0 && wrong == 0,
                note: None,
            },
            Metric {
                id: format!("S16-A4-voz-{name}"),
                description: "voz pela guarda do ADR 0028 (mediana de cada clipe a até 1/30 s e \
                              toda amostra a até 2/30 s)"
                    .into(),
                value: f64::from(u8::from(guard)),
                unit: "passou (1) ou não (0)".into(),
                target: "1".into(),
                pass: guard,
                note: Some(format!(
                    "clipes reprovados: {failing:?}; pior clipe pela regra do S14-A4: {:.1} %",
                    worst_voice * 100.0
                )),
            },
        ]);
    }
    Ok(metrics)
}

/// The count of the "  14 passed (12.3s)" line of Playwright.
pub(crate) fn playwright_passed(text: &str) -> u32 {
    text.lines()
        .map(str::trim)
        .find_map(|line| {
            let mut words = line.split_whitespace();
            let count = words.next()?.parse().ok()?;
            (words.next() == Some("passed")).then_some(count)
        })
        .unwrap_or(0)
}

/// S16-A5, the gestures: the e2e of the timeline of the sequence.
fn e2e_metric(root: &Path) -> Result<Metric> {
    let log = "accept-s16-a5.log";
    let ok = crate::sprint09::playwright(root, "e2e/sequence-timeline.spec.ts", log, &[])?;
    let text = fs::read_to_string(root.join("logs").join(log))?;
    let passed = playwright_passed(&text);
    let named = text.contains("S16-A5");
    Ok(Metric {
        id: "S16-A5".into(),
        description: "criar, trocar o tipo, mudar a duração, apagar e desfazer uma transição na \
                      timeline da sequência, contra as chamadas que cada gesto faz (e2e com IPC \
                      simulado), com os outros testes da timeline"
            .into(),
        value: f64::from(passed),
        unit: "testes".into(),
        target: format!("{TIMELINE_TESTS} de {TIMELINE_TESTS}"),
        pass: ok && named && passed == TIMELINE_TESTS,
        note: Some(format!("e2e/sequence-timeline.spec.ts; log em logs/{log}")),
    })
}

/// S16-A5, the frame rate, its control, and S13-A4 and S15-A1 again from
/// the same run, right after the ceiling of the machine.
fn timeline_metrics(root: &Path, work: &Path) -> Result<Vec<Metric>> {
    let ceiling = crate::sprint11::ceiling(root, "S16-teto-fps")?;
    let timeline = crate::sprint13::fps_metric(root, work)?;
    let report_path = work.join("sequence-timeline-fps.json");
    let text = fs::read_to_string(&report_path)
        .with_context(|| format!("no report at {}", report_path.display()))?;
    let report: Value = serde_json::from_str(&text)?;
    let count = |key: &str| report.get(key).and_then(Value::as_u64).unwrap_or(0);
    let (blocks, pieces) = (count("transitionBlocks"), count("musicPieces"));

    let control_report = work.join("sequence-timeline-fps-controle.json");
    let log = fs::File::create(root.join("logs/accept-s16-timeline-controle.log"))?;
    let control_ok = crate::util::shim("pnpm")
        .args(["-C", "apps/desktop", "exec", "playwright", "test"])
        .arg("e2e/sequence-fps.spec.ts")
        .env("PARECEREDIT_SEQUENCE_TIMELINE_REPORT", &control_report)
        .env("PARECEREDIT_SEQUENCE_TRANSITIONS_UNSIMULATED", "1")
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .status()
        .context("failed to start pnpm")?
        .success();

    let again = |mut metric: Metric, id: &str| {
        metric.description = format!("de novo, ADR 0030: {}", metric.description);
        metric.id = id.into();
        metric
    };
    let a5 = Metric {
        id: "S16-A5-fps".into(),
        description: "quadros por segundo da timeline de sequência com 19 transições: 20 \
                      clipes, 2 h, 3000 cortes, a faixa de música (regra do S13-A4)"
            .into(),
        value: timeline.value,
        unit: "fps".into(),
        target: ">= 58, no máximo 5% dos quadros acima de 25 ms, 19 transições desenhadas".into(),
        pass: timeline.pass && blocks == 19,
        note: Some(format!(
            "{blocks} transições desenhadas na faixa delas; {}",
            timeline.note.clone().unwrap_or_default()
        )),
    };
    let control = Metric {
        id: "S16-A5-fps-controle".into(),
        description: "controle: o mesmo teste com as transições sem simulação precisa reprovar"
            .into(),
        value: f64::from(u8::from(control_ok)),
        unit: "passou (1) ou não (0)".into(),
        target: "0".into(),
        pass: !control_ok,
        note: Some("log em logs/accept-s16-timeline-controle.log".into()),
    };
    let mut s15 = again(timeline.clone(), "S16-S15-A1");
    s15.description = format!("{}, com os 50 trechos da música (S15-A1)", s15.description);
    s15.pass = timeline.pass && pieces == 50;
    s15.note = Some(format!("{pieces} trechos desenhados"));
    Ok(vec![
        ceiling,
        a5,
        control,
        again(timeline, "S16-S13-A4"),
        s15,
    ])
}

/// S14-A4 and the guard of ADR 0028 on the project without transitions,
/// again. S14-A4 is only a diagnostic: the ressalva of ADR 0028 still holds
/// while the guard passes.
fn regression_metrics(root: &Path, work: &Path) -> Result<Vec<Metric>> {
    let metrics = sprint14::passage_regression(root, &work.join("passagens-sem"))?;
    Ok(metrics
        .into_iter()
        .filter(|metric| metric.id.starts_with("S14-A4") || metric.id == "S14-A2")
        .map(|mut metric| {
            metric.description = format!("de novo, ADR 0030: {}", metric.description);
            match metric.id.as_str() {
                "S14-A4" => {
                    metric.target = format!(
                        "{} (só diagnóstico: a ressalva do ADR 0028 vale; não reprova a \
                         Sprint 16)",
                        metric.target
                    );
                    metric.pass = true;
                }
                "S14-A4-ressalva" => {
                    metric.target = "1 (a guarda do ADR 0028 passa)".into();
                    metric.pass = metric.value >= 1.0;
                }
                _ => {}
            }
            metric.id = format!("S16-{}", metric.id);
            metric
        })
        .collect())
}

/// S16-A6 (item 19).
fn interchange_metric(root: &Path) -> Result<Metric> {
    let (lines, passed) = crate::sprint10::run_metric_test(root, "ae-interop", "roundtrip")?;
    let cases: Vec<_> = lines.iter().filter(|line| line.label == "s16a6").collect();
    let good = cases
        .iter()
        .filter(|line| {
            line.number("identical") == Some(1.0)
                && line.number("control") == Some(1.0)
                && line.number("transitions").unwrap_or(0.0) >= 4.0
                && line.number("as_cuts").unwrap_or(0.0) >= 2.0
        })
        .count();
    // The sequence of S13-A3 and the programs of S10-A1, in the same run.
    let earlier = lines
        .iter()
        .filter(|line| line.label == "s13a3" || line.label == "s10a1")
        .collect::<Vec<_>>();
    let earlier_ok = !earlier.is_empty()
        && earlier.iter().all(|line| {
            line.number("identical") == Some(1.0) && line.number("control") == Some(1.0)
        });
    let pass = passed && cases.len() == 3 && good == 3 && earlier_ok;
    Ok(Metric {
        id: "S16-A6".into(),
        description: "transições no FCPXML, na EDL e no XML do Premiere, lidas de volta pelo \
                      validador do S13-A3 e comparadas com as do projeto"
            .into(),
        value: good as f64,
        unit: "taxas idênticas".into(),
        target: "3 de 3 (30, 25 e 30000/1001 fps), com os controles".into(),
        pass,
        note: Some(format!(
            "{}; S13-A3 e S10-A1 na mesma rodada: {earlier_ok}; em cada taxa, as que não \
             cabem nos trechos ou não têm alça no arquivo saem como corte (ADR 0030, item 14)",
            cases
                .iter()
                .map(|line| format!(
                    "{}: {} eventos, {} transições, {} como corte",
                    line.words.join(" "),
                    line.number("events").unwrap_or(0.0),
                    line.number("transitions").unwrap_or(0.0),
                    line.number("as_cuts").unwrap_or(0.0)
                ))
                .collect::<Vec<_>>()
                .join("; ")
        )),
    })
}

/// The metrics a development run measures: all of them, unless
/// `PARECEREDIT_ACCEPT_ONLY` names some (exportacao, tempo, quadro,
/// passagens, timeline, gestos, regressao, intercambio, compat). The
/// acceptance of the sprint always runs without it.
fn wanted(group: &str) -> bool {
    std::env::var("PARECEREDIT_ACCEPT_ONLY").map_or(true, |only| {
        only.split(',').any(|name| name.trim() == group)
    })
}

pub fn measure(root: &Path) -> Result<Vec<Metric>> {
    let work = root.join("target/accept/sprint16");
    if work.exists() {
        fs::remove_dir_all(&work)?;
    }
    fs::create_dir_all(&work)?;
    fs::create_dir_all(root.join("logs"))?;
    let mut metrics = Vec::new();
    if wanted("exportacao") {
        metrics.extend(export_metrics(root)?);
    }
    if wanted("tempo") {
        metrics.push(clock_metric(root, &work)?);
    }
    if wanted("quadro") || wanted("passagens") || wanted("regressao") {
        crate::sprint00::build_app(root)?;
    }
    if wanted("quadro") {
        metrics.extend(frame_metrics(root, &work)?);
    }
    if wanted("passagens") {
        metrics.extend(passage_metrics(root, &work)?);
    }
    if wanted("timeline") {
        metrics.extend(timeline_metrics(root, &work)?);
    }
    if wanted("gestos") {
        metrics.push(e2e_metric(root)?);
    }
    if wanted("regressao") {
        metrics.extend(regression_metrics(root, &work)?);
    }
    if wanted("intercambio") {
        metrics.push(interchange_metric(root)?);
    }
    if wanted("compat") {
        metrics.push(crate::sprint13::compat_with_transition(root)?);
    }
    Ok(metrics)
}
