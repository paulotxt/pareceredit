//! Sprint 9 acceptance (rules of docs/adr/0020-decisoes-da-sprint-9.md,
//! items 22 to 24, fixed before measuring, with the notes written after
//! each measurement):
//!
//! - S9-A1: the `METRIC` lines of `ae-frame --test reframe`, simulated
//!   detections on known paths, ten measurement seeds, with the controls;
//! - S9-A2: the tests of the resolution warnings, on the model, on a real
//!   export, in the batch report and in the "Imagem" tool, and the JSON of
//!   the real CLI on a project with a format and a zoom;
//! - S9-A3: the real preview shader in Edge (`e2e/colour-parity.spec.ts`)
//!   on the frames of real exports, written by an ignored Rust test.

use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{bail, Context, Result};
use serde::Deserialize;
use serde_json::Value;

use crate::accept::Metric;
use crate::sprint01::{build_cli, run_ae};
use crate::sprint07::tests_metric;

/// The true face is inside the window in at least this share of frames.
const IN_FRAME_MIN: f64 = 0.98;
/// RMS of the second difference of the window centre, output px/frame².
const ACCEL_LIMIT: f64 = 1.0;
/// RMS of the first difference where the face stands still, output px/frame.
const TREMOR_LIMIT: f64 = 0.25;
/// Pairs of trajectory and format: five trajectories in three formats, and
/// the vertical source in two.
const PAIRS: usize = 17;
/// Mean absolute difference per sampled frame, in % of 255 (S9-A3).
const COLOUR_LIMIT: f64 = 1.0;

#[derive(Debug, Deserialize)]
struct ReframeLine {
    path: String,
    scenario: String,
    aspect: String,
    in_frame: f64,
    accel_px: f64,
    tremor_px: Option<f64>,
}

/// The `METRIC` lines of the reframe test. With `--nocapture`, libtest
/// writes `test <name> ... ` before the first line a test prints, on the
/// same line, so the line is read from where `METRIC` starts.
fn reframe_lines(stdout: &str) -> Result<Vec<ReframeLine>> {
    stdout
        .lines()
        .filter_map(|line| line.split_once("METRIC ").map(|(_, json)| json.trim()))
        .map(|json| serde_json::from_str(json).context("a METRIC line could not be read"))
        .collect()
}

fn reframe_metrics(root: &Path) -> Result<Vec<Metric>> {
    let output = Command::new("cargo")
        .current_dir(root)
        .args([
            "test",
            "-p",
            "ae-frame",
            "--test",
            "reframe",
            "--",
            "--nocapture",
            // The METRIC lines of two tests must not interleave.
            "--test-threads=1",
        ])
        .stdin(Stdio::null())
        .output()
        .context("failed to start cargo test")?;
    fs::write(
        root.join("logs/accept-s9-reframe.log"),
        [&output.stdout[..], &output.stderr[..]].concat(),
    )?;
    let lines = reframe_lines(&String::from_utf8_lossy(&output.stdout))?;
    if lines.is_empty() {
        bail!("the reframe test printed no METRIC line: see logs/accept-s9-reframe.log");
    }
    Ok(judge_reframe(&lines, output.status.success()))
}

fn judge_reframe(lines: &[ReframeLine], ran: bool) -> Vec<Metric> {
    let of = |path: &str| -> Vec<&ReframeLine> {
        lines.iter().filter(|line| line.path == path).collect()
    };
    let planner = of("planner");
    let truth = of("truth");
    let raw = of("raw");
    let name = |line: &ReframeLine| format!("{} {}", line.scenario, line.aspect);
    let complete = ran && planner.len() == PAIRS && truth.len() == PAIRS && raw.len() == PAIRS;

    let least = planner
        .iter()
        .min_by(|a, b| a.in_frame.total_cmp(&b.in_frame));
    let shakiest = planner
        .iter()
        .max_by(|a, b| a.accel_px.total_cmp(&b.accel_px));
    let trembling = planner
        .iter()
        .filter(|line| line.tremor_px.is_some())
        .max_by(|a, b| {
            a.tremor_px
                .unwrap_or(0.0)
                .total_cmp(&b.tremor_px.unwrap_or(0.0))
        });
    // The true path keeps every frame and passes both limits; the raw
    // detections fail both on trajectories 1 to 3 (item 22).
    let truth_ok = truth.iter().all(|line| {
        line.in_frame >= 1.0
            && line.accel_px <= ACCEL_LIMIT
            && line.tremor_px.is_none_or(|t| t <= TREMOR_LIMIT)
    });
    let raw_checked: Vec<&&ReframeLine> = raw
        .iter()
        .filter(|line| {
            matches!(
                line.scenario.as_str(),
                "parada" | "panoramica" | "travessia"
            )
        })
        .collect();
    let raw_ok = !raw_checked.is_empty()
        && raw_checked.iter().all(|line| {
            line.accel_px > ACCEL_LIMIT && line.tremor_px.is_none_or(|t| t > TREMOR_LIMIT)
        });
    let calmest_raw = raw_checked
        .iter()
        .map(|line| line.accel_px)
        .fold(f64::INFINITY, f64::min);
    let controls = format!(
        "controles: a trajetória verdadeira passa em todos os {} pares com 100% dos quadros \
         ({}); a detecção crua falha os dois limites nas trajetórias 1 a 3 ({}; menor \
         aceleração {calmest_raw:.1} px/quadro²)",
        truth.len(),
        if truth_ok { "ok" } else { "FALHOU" },
        if raw_ok { "ok" } else { "FALHOU" },
    );
    let real = "amostras reais: não medido (B8, sem o modelo de rosto)";
    vec![
        Metric {
            id: "S9-A1".into(),
            description: "quadros com o rosto verdadeiro inteiro dentro da janela, pior par \
                          trajetória × formato, somando as 10 seeds de medição"
                .into(),
            value: least.map_or(0.0, |line| line.in_frame * 100.0),
            unit: "%".into(),
            target: format!(">= {}", IN_FRAME_MIN * 100.0),
            pass: complete
                && truth_ok
                && raw_ok
                && planner.iter().all(|line| line.in_frame >= IN_FRAME_MIN),
            note: Some(format!(
                "{} pares; pior em {}; detecções simuladas a 10 por segundo, ruído de 12 px e \
                 5%, 10% perdidas e 2% falsas, seeds 1001 a 1010; {controls}; {real}",
                planner.len(),
                least.map_or_else(String::new, |line| name(line)),
            )),
        },
        Metric {
            id: "S9-A1-aceleracao".into(),
            description: "jitter: raiz da média quadrática da segunda diferença do centro da \
                          janela, em pixels de saída, pior par"
                .into(),
            value: shakiest.map_or(0.0, |line| line.accel_px),
            unit: "px/quadro²".into(),
            target: format!("<= {ACCEL_LIMIT}"),
            pass: complete && raw_ok && planner.iter().all(|line| line.accel_px <= ACCEL_LIMIT),
            note: Some(format!(
                "pior em {}; a detecção crua fica em {calmest_raw:.1} ou mais, o que prova que \
                 a métrica vê o ruído",
                shakiest.map_or_else(String::new, |line| name(line)),
            )),
        },
        Metric {
            id: "S9-A1-tremor".into(),
            description: "jitter parado: raiz da média quadrática da primeira diferença do \
                          centro onde o rosto está parado, pior par"
                .into(),
            value: trembling.and_then(|line| line.tremor_px).unwrap_or(0.0),
            unit: "px/quadro".into(),
            target: format!("<= {TREMOR_LIMIT}"),
            pass: complete
                && raw_ok
                && trembling.is_some()
                && planner
                    .iter()
                    .all(|line| line.tremor_px.is_none_or(|t| t <= TREMOR_LIMIT)),
            note: Some(format!(
                "pior em {} (trajetória parada e patamares da troca de cena)",
                trembling.map_or_else(String::new, |line| name(line)),
            )),
        },
    ]
}

/// Runs one Playwright spec, its output in `log`.
pub(crate) fn playwright(
    root: &Path,
    spec: &str,
    log: &str,
    env: &[(&str, &Path)],
) -> Result<bool> {
    let file = fs::File::create(root.join("logs").join(log))?;
    let mut command = crate::util::shim("pnpm");
    command
        .args(["-C", "apps/desktop", "exec", "playwright", "test"])
        .arg(spec)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(file.try_clone()?)
        .stderr(file);
    for (name, value) in env {
        command.env(name, value);
    }
    Ok(command.status().context("failed to start pnpm")?.success())
}

/// The Vitest tests of one file: how many passed, and whether all did.
pub(crate) fn vitest(root: &Path, file: &str, log: &str) -> Result<(u32, bool)> {
    let output = crate::util::shim("pnpm")
        .args(["-C", "apps/desktop", "exec", "vitest", "run", file])
        .current_dir(root)
        .stdin(Stdio::null())
        .output()
        .context("failed to start pnpm")?;
    let text =
        String::from_utf8_lossy(&[&output.stdout[..], &output.stderr[..]].concat()).into_owned();
    fs::write(root.join("logs").join(log), &text)?;
    Ok((vitest_passed(&text), output.status.success()))
}

/// The count of the "Tests  8 passed (8)" line of Vitest.
fn vitest_passed(text: &str) -> u32 {
    text.lines()
        .map(str::trim)
        .filter(|line| line.starts_with("Tests"))
        .find_map(|line| {
            let words: Vec<&str> = line.split_whitespace().collect();
            words
                .windows(2)
                .find(|pair| pair[1] == "passed")
                .and_then(|pair| pair[0].parse().ok())
        })
        .unwrap_or(0)
}

fn interface_metric(root: &Path) -> Result<Metric> {
    let (passed, ok) = vitest(
        root,
        "src/features/frame/ImagePanel.test.tsx",
        "accept-s9-image-tool.log",
    )?;
    Ok(Metric {
        id: "S9-A2-interface".into(),
        description: "a ferramenta Imagem mostra o aviso do formato e o do zoom, com o fator"
            .into(),
        value: f64::from(passed),
        unit: "testes".into(),
        target: ">= 8, 0 falhas".into(),
        pass: ok && passed >= 8,
        note: Some("Vitest src/features/frame/ImagePanel.test.tsx".into()),
    })
}

/// Three seconds of 1280×720 picture with sound, a project with it, one
/// word at 1.0 s and a zoom of 1.25 on the word: what the batch test
/// builds. The format comes from `--reframe` of the real CLI.
fn zoomed_project(work: &Path) -> Result<std::path::PathBuf> {
    use ae_core::time::Micros;
    use ae_core::words::{Word, WordId};
    use ae_frame::{ZoomCentre, ZoomParams, ZoomStyle};
    use ae_store::{fast_hash, Change, NewAsset, ProjectStore, TranscriptInfo, TranscriptRecord};

    let source = work.join("fonte ação.mp4");
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args(["-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=25"])
        .args(["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"])
        .args(["-t", "3", "-c:v", "mpeg4", "-q:v", "4", "-c:a", "aac"])
        .arg(&source)
        .stdin(Stdio::null())
        .status()
        .context("failed to start ffmpeg")?;
    if !status.success() {
        bail!("ffmpeg could not write the source of the zoom check");
    }
    let info = ae_media::probe(Path::new("ffprobe"), &source)?;
    let flags = ae_media::classify(&info, &source);
    let project = work.join("zoom.autoedit");
    let mut store = ProjectStore::create(&project, "Zoom", "accept")?;
    let asset = store.add_asset(NewAsset {
        original_path: &source.to_string_lossy(),
        fast_hash: &fast_hash(&source)?,
        probe: &info,
        flags,
    })?;
    let word = Word {
        id: WordId(0),
        asset_id: asset.id,
        text: "agora".into(),
        heard: "agora".into(),
        start: Micros(1_000_000),
        end: Micros(1_600_000),
        confidence: 1.0,
        speaker: None,
        is_filler: false,
    };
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
                words: vec![word],
            }),
        }],
    )?;
    let word = store
        .words(asset.id)?
        .first()
        .context("the word was not stored")?
        .id
        .0;
    ae_frame::zoom::add_zoom(
        &mut store,
        &asset,
        word,
        ZoomParams {
            scale: 1.25,
            style: ZoomStyle::Smooth,
            centre: ZoomCentre::Target,
        },
    )?;
    Ok(project)
}

/// The warnings of S9-A2 in the JSON the real CLI prints: the format 1:1 of
/// 1280×720 (`--reframe 1:1`) in 1080p enlarges 1.5×, and the zoom of 1.25
/// takes it to 1.875×. `--lut` must leave the LUT in the project too
/// (ADR 0020, item 21).
fn cli_metric(root: &Path, work: &Path) -> Result<Metric> {
    let ae = build_cli(root)?;
    let folder = work.join("cli");
    fs::create_dir_all(&folder)?;
    let project = zoomed_project(&folder)?;
    // A 2-point table that inverts the colour.
    let cube = folder.join("inverte ação.cube");
    let mut text = String::from("TITLE \"Inverte\"\nLUT_3D_SIZE 2\n");
    for b in [1.0, 0.0] {
        for g in [1.0, 0.0] {
            for r in [1.0, 0.0] {
                text.push_str(&format!("{r} {g} {b}\n"));
            }
        }
    }
    fs::write(&cube, text)?;
    let args: Vec<OsString> = vec![
        "process".into(),
        project.clone().into(),
        "--reframe".into(),
        "1:1".into(),
        "--lut".into(),
        cube.into(),
        "--luts".into(),
        folder.join("luts").into(),
        "--audio".into(),
        "podcast".into(),
        "--export".into(),
        folder.join("saida").into(),
        "--export-preset".into(),
        "1080p".into(),
        "--cache".into(),
        folder.join("cache").into(),
    ];
    let stdout = run_ae(&ae, &args)?;
    fs::write(root.join("logs/accept-s9-cli.log"), &stdout)?;
    let line: Value = stdout
        .lines()
        .find_map(|line| serde_json::from_str(line).ok())
        .context("the CLI printed no JSON line: see logs/accept-s9-cli.log")?;
    let upscale = line
        .pointer("/exported/upscale")
        .context("the CLI JSON has no exported.upscale")?;
    let format = upscale.get("format").and_then(Value::as_f64);
    let zooms = upscale
        .get("zooms")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let zoom = zooms
        .first()
        .and_then(|zoom| zoom.get("factor"))
        .and_then(Value::as_f64);
    let near = |found: Option<f64>, wanted: f64| found.is_some_and(|f| (f - wanted).abs() < 1e-6);
    let store = ae_store::ProjectStore::open(&project)?;
    let operations = store.operations(None)?;
    let lut = ae_frame::colour::read_colour(&operations)?
        .and_then(|colour| colour.lut.map(|lut| (lut.title, colour.intensity)));
    let lut_ok = lut
        .as_ref()
        .is_some_and(|(title, intensity)| title == "Inverte" && *intensity == 100.0);
    Ok(Metric {
        id: "S9-A2-cli".into(),
        description: "o aviso do formato e o do zoom no JSON da CLI real (`ae process \
                      --reframe 1:1 --lut`), num projeto 1280x720 com zoom de 1,25 exportado \
                      em 1080p"
            .into(),
        value: zoom.unwrap_or(0.0),
        unit: "x".into(),
        target: "formato 1,5x e zoom 1,875x".into(),
        pass: near(format, 1.5) && zooms.len() == 1 && near(zoom, 1.875) && lut_ok,
        note: Some(format!(
            "exported.upscale = {upscale}; formato pelo --reframe 1:1; LUT do --lut no \
             projeto: {lut:?}; a palavra e o zoom são gravados pelo ae-store e pelo ae-frame, \
             como o teste do lote faz"
        )),
    })
}

/// The `results.json` of the colour measurement.
pub(crate) fn colour_results(
    root: &Path,
    work: &Path,
) -> Result<(serde_json::Map<String, Value>, bool)> {
    let dump = work.join("cor");
    let output = Command::new("cargo")
        .current_dir(root)
        .args([
            "test",
            "-p",
            "ae-export",
            "--test",
            "colour",
            "--",
            "--ignored",
            "--exact",
            "dump_frames_for_the_preview_shader",
        ])
        .env("PARECEREDIT_COLOUR_DUMP", &dump)
        .env("AE_REQUIRE_H264", "1")
        .stdin(Stdio::null())
        .output()
        .context("failed to start cargo test")?;
    fs::write(
        root.join("logs/accept-s9-colour-dump.log"),
        [&output.stdout[..], &output.stderr[..]].concat(),
    )?;
    if !output.status.success() {
        bail!("the colour frames could not be written: see logs/accept-s9-colour-dump.log");
    }
    let passed = playwright(
        root,
        "e2e/colour-parity.spec.ts",
        "accept-playwright-colour.log",
        &[("PARECEREDIT_COLOUR_DUMP", &dump)],
    )?;
    // The dump removed the folder first: a results.json here is this run's.
    let text = fs::read_to_string(dump.join("results.json"))
        .context("the browser test wrote no results: see logs/accept-playwright-colour.log")?;
    let Value::Object(results) = serde_json::from_str(&text)? else {
        bail!("results.json is not an object");
    };
    Ok((results, passed))
}

const FIXTURES: [(&str, &str); 3] = [
    ("speech", "fala base"),
    ("picture", "imagem colorida"),
    ("hlg", "HLG"),
];
const ADJUSTMENTS: [&str; 3] = ["a", "b", "c"];

pub(crate) fn judge_colour(results: &serde_json::Map<String, Value>, passed: bool) -> Vec<Metric> {
    let get = |name: &str| results.get(name).and_then(Value::as_f64);
    let lossless_ok = ADJUSTMENTS.iter().all(|a| {
        get(&format!("s9a3_lossless_{a}_pct")).is_some_and(|v| v <= COLOUR_LIMIT)
            && get(&format!("s9a3_lossless_{a}_max")).is_some_and(|v| v <= 1.0)
    });
    let nearest = get("s9a3_control_nearest_max");
    let shifted = get("s9a3_control_shifted_max");
    let interpolation_seen = nearest.is_some_and(|v| v > 1.0) && shifted.is_some_and(|v| v > 1.0);
    let mut metrics = Vec::new();
    for (fixture, label) in FIXTURES {
        let mut worst = 0.0_f64;
        let mut complete = true;
        let mut colour_seen = true;
        let mut parts = Vec::new();
        for adjustment in ADJUSTMENTS {
            let plain = get(&format!("s9a3_preview_{fixture}_{adjustment}_worst_pct"));
            let p99 = get(&format!("s9a3_preview_{fixture}_{adjustment}_worst_p99"));
            let neutral = get(&format!(
                "s9a3_preview_neutral_{fixture}_{adjustment}_worst_pct"
            ));
            let control = get(&format!("s9a3_control_{fixture}_{adjustment}_least_pct"));
            match plain {
                Some(value) => worst = worst.max(value),
                None => complete = false,
            }
            colour_seen &= control.is_some_and(|v| v > COLOUR_LIMIT);
            parts.push(format!(
                "({adjustment}) {:.2}% (p99 {:.0}; pela tabela neutra {:.2}%; controle B×E \
                 {:.2}%)",
                plain.unwrap_or(f64::NAN),
                p99.unwrap_or(f64::NAN),
                neutral.unwrap_or(f64::NAN),
                control.unwrap_or(f64::NAN),
            ));
        }
        let decoder = get(&format!("s9a3_webview_decoder_{fixture}_worst_pct"));
        metrics.push(Metric {
            id: format!("S9-A3-{fixture}"),
            description: format!(
                "{label}: o shader real da prévia sobre a exportação sem cor contra a \
                 exportação com a cor, pior de 5 quadros e de 3 ajustes, média da diferença \
                 absoluta"
            ),
            value: worst,
            unit: "%".into(),
            target: format!("<= {COLOUR_LIMIT} em cada quadro"),
            pass: passed && complete && colour_seen && worst <= COLOUR_LIMIT,
            note: Some(format!(
                "{}; diagnóstico, fora do critério: decodificador do Edge contra o FFmpeg, sem \
                 cor, {:.2}% (ADR 0020, item 24, nota da S9-T07)",
                parts.join("; "),
                decoder.unwrap_or(f64::NAN),
            )),
        });
    }
    let worst_lossless = ADJUSTMENTS
        .iter()
        .filter_map(|a| get(&format!("s9a3_lossless_{a}_pct")))
        .fold(0.0, f64::max);
    metrics.push(Metric {
        id: "S9-A3-paridade".into(),
        description: "o shader real contra o lut3d do FFmpeg na mesma imagem, sem codificação, \
                      pior dos 3 ajustes"
            .into(),
        value: worst_lossless,
        unit: "%".into(),
        target: format!(
            "<= {COLOUR_LIMIT}, no máximo 1 nível por pixel; vizinho mais próximo e tabela \
             deslocada acima de 1 nível"
        ),
        pass: passed && lossless_ok && interpolation_seen,
        note: Some(format!(
            "maior desvio de um pixel: {}; controles: vizinho mais próximo {} níveis ({:.2}%), \
             tabela deslocada em uma célula {} níveis ({:.2}%). O controle por pixel foi \
             escrito depois da medição, porque os controles pela média não passaram de 1% \
             (ADR 0020, item 24, nota da S9-T07)",
            ADJUSTMENTS
                .iter()
                .map(|a| format!(
                    "({a}) {:.0}",
                    get(&format!("s9a3_lossless_{a}_max")).unwrap_or(f64::NAN)
                ))
                .collect::<Vec<_>>()
                .join(", "),
            nearest.unwrap_or(f64::NAN),
            get("s9a3_control_nearest_pct").unwrap_or(f64::NAN),
            shifted.unwrap_or(f64::NAN),
            get("s9a3_control_shifted_pct").unwrap_or(f64::NAN),
        )),
    });
    metrics
}

pub fn measure(root: &Path) -> Result<Vec<Metric>> {
    let work = root.join("target/accept/sprint09");
    if work.exists() {
        fs::remove_dir_all(&work)?;
    }
    fs::create_dir_all(&work)?;
    fs::create_dir_all(root.join("logs"))?;
    let mut metrics = reframe_metrics(root)?;
    metrics.push(tests_metric(
        root,
        "S9-A2",
        "avisos de resolução na conta da janela final: 4K e HD para 9:16, HD sem formato, \
         escala fora da faixa recusada",
        &[
            "-p",
            "ae-frame",
            "--lib",
            "--",
            "the_resolution_warnings_of_s9_a2",
            "scales_out_of_range_are_refused_not_clamped",
        ],
        2,
    )?);
    metrics.push(tests_metric(
        root,
        "S9-A2-exportacao",
        "os avisos no resultado de uma exportação real, com a imagem do recorte conferida",
        &[
            "-p",
            "ae-export",
            "--test",
            "reframe",
            "--",
            "a_zoom_closes_in_on_the_reframing_window_and_warns",
            "a_vertical_window_of_hd_warns_about_the_format",
        ],
        2,
    )?);
    metrics.push(tests_metric(
        root,
        "S9-A2-lote",
        "o formato, o zoom e a cor do projeto chegam ao arquivo e ao relatório do lote",
        &["-p", "ae-batch", "--test", "framing"],
        3,
    )?);
    metrics.push(interface_metric(root)?);
    metrics.push(cli_metric(root, &work)?);
    metrics.push(tests_metric(
        root,
        "S9-A3-conta",
        "guardas da conta da cor, fora do critério do S9-A3: leitura de .cube, grade de 65 \
         pontos, lut3d contra o lookup em Rust sem perdas e pela exportação pela tabela neutra",
        &[
            "-p",
            "ae-export",
            "--test",
            "colour",
            "-p",
            "ae-frame",
            "--test",
            "colour",
        ],
        3,
    )?);
    let (results, passed) = colour_results(root, &work)?;
    metrics.extend(judge_colour(&results, passed));
    Ok(metrics)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(path: &str, scenario: &str, in_frame: f64, accel: f64, tremor: Option<f64>) -> String {
        let tremor = tremor.map_or("null".to_owned(), |t| t.to_string());
        format!(
            "METRIC {{\"path\":\"{path}\",\"scenario\":\"{scenario}\",\"aspect\":\"9:16\",\
             \"frames\":18000,\"in_frame\":{in_frame},\"accel_px\":{accel},\
             \"tremor_px\":{tremor}}}"
        )
    }

    fn all(planner_in_frame: f64) -> String {
        let mut text = String::from("running 3 tests\ntest s9_a1_controls ... ");
        for index in 0..PAIRS {
            let scenario = ["parada", "panoramica", "travessia", "oclusao"][index % 4];
            let tremor = (scenario == "parada").then_some(0.1);
            text.push_str(&line("planner", scenario, planner_in_frame, 0.3, tremor));
            text.push('\n');
            text.push_str(&line("truth", scenario, 1.0, 0.2, tremor.map(|_| 0.0)));
            text.push('\n');
            text.push_str(&line("raw", scenario, 0.9, 40.0, tremor.map(|_| 9.0)));
            text.push('\n');
        }
        text
    }

    #[test]
    fn the_reframe_lines_are_read_and_judged() {
        let lines = reframe_lines(&all(0.995)).unwrap();
        assert_eq!(lines.len(), PAIRS * 3);
        assert!(judge_reframe(&lines, true).iter().all(|m| m.pass));
        // A failed test run is not a pass.
        assert!(judge_reframe(&lines, false).iter().all(|m| !m.pass));
        // One pair below 98% fails the frame criterion only.
        let low = reframe_lines(&all(0.97)).unwrap();
        let judged = judge_reframe(&low, true);
        assert!(!judged[0].pass);
        assert!(judged[1].pass && judged[2].pass);
        assert!((judged[0].value - 97.0).abs() < 1e-9);
        // Missing pairs are not a pass.
        assert!(judge_reframe(&lines[..PAIRS * 3 - 1], true)
            .iter()
            .all(|m| !m.pass));
    }

    #[test]
    fn the_test_count_of_vitest_is_read() {
        let text = " Test Files  1 passed (1)\n      Tests  8 passed (8)\n";
        assert_eq!(vitest_passed(text), 8);
        assert_eq!(vitest_passed("Tests  1 failed | 7 passed (8)"), 7);
        assert_eq!(vitest_passed("nothing"), 0);
    }

    fn results(picture_b: f64) -> serde_json::Map<String, Value> {
        let mut map = serde_json::Map::new();
        let mut put = |name: String, value: f64| {
            map.insert(name, serde_json::json!(value));
        };
        for a in ADJUSTMENTS {
            put(format!("s9a3_lossless_{a}_pct"), 0.1);
            put(format!("s9a3_lossless_{a}_max"), 1.0);
            for (fixture, _) in FIXTURES {
                let worst = if fixture == "picture" && a == "b" {
                    picture_b
                } else {
                    0.5
                };
                put(format!("s9a3_preview_{fixture}_{a}_worst_pct"), worst);
                put(format!("s9a3_preview_{fixture}_{a}_worst_p99"), 20.0);
                put(format!("s9a3_preview_neutral_{fixture}_{a}_worst_pct"), 0.4);
                put(format!("s9a3_control_{fixture}_{a}_least_pct"), 3.0);
            }
        }
        put("s9a3_control_nearest_max".into(), 3.0);
        put("s9a3_control_shifted_max".into(), 4.0);
        map
    }

    #[test]
    fn the_colour_results_are_judged_per_fixture() {
        let good = judge_colour(&results(0.9), true);
        assert_eq!(good.len(), 4);
        assert!(good.iter().all(|m| m.pass));
        let bad = judge_colour(&results(1.22), true);
        let picture = bad.iter().find(|m| m.id == "S9-A3-picture").unwrap();
        assert!(!picture.pass);
        assert!((picture.value - 1.22).abs() < 1e-9);
        assert!(bad
            .iter()
            .filter(|m| m.id != "S9-A3-picture")
            .all(|m| m.pass));
        // A control that does not see the colour fails the fixture.
        let mut blind = results(0.9);
        blind.insert(
            "s9a3_control_hlg_c_least_pct".into(),
            serde_json::json!(0.5),
        );
        assert!(!judge_colour(&blind, true)[2].pass);
        // Without the per-pixel controls, the parity fails.
        let mut flat = results(0.9);
        flat.insert("s9a3_control_shifted_max".into(), serde_json::json!(1.0));
        assert!(!judge_colour(&flat, true)[3].pass);
        // A failed browser run is not a pass.
        assert!(judge_colour(&results(0.9), false).iter().all(|m| !m.pass));
    }
}
