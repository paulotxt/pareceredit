//! Sprint 8 acceptance (rules of docs/adr/0019-decisoes-da-sprint-8.md,
//! item 19, fixed before measuring):
//!
//! - S8-A1: the `METRIC` lines of `ae-tracks --test ducking`, run on the
//!   three speech fixtures with and without cuts, `AE_REQUIRE_FIXTURES` set;
//! - S8-A2: the test of the two anchors, on the model and on a real export;
//! - S8-A3: the Playwright measure of the six-track timeline on a simulated
//!   project of two hours;
//! - the gestures on every track, the beat and the render order, counted.

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{bail, Context, Result};
use serde::Deserialize;

use crate::accept::Metric;
use crate::sprint07::tests_metric;

/// The music goes at least this far down under the speech (S8-A1).
const MIN_DROP_DB: f64 = 10.0;
/// What is left above 2 kHz stays below this, from the peak of the sine.
const MAX_CLICK_DB: f64 = -50.0;

#[derive(Debug, Deserialize)]
struct DuckingLine {
    fixture: String,
    cut: bool,
    drop_db: f64,
    click_db: f64,
    control_click_db: f64,
    regions: u32,
}

/// The `METRIC` lines of the ducking test.
fn ducking_lines(stdout: &str) -> Result<Vec<DuckingLine>> {
    stdout
        .lines()
        .filter_map(|line| line.trim().strip_prefix("METRIC "))
        .map(|json| serde_json::from_str(json).context("a METRIC line could not be read"))
        .collect()
}

fn ducking_metrics(root: &Path) -> Result<Vec<Metric>> {
    let output = Command::new("cargo")
        .current_dir(root)
        .args([
            "test",
            "-p",
            "ae-tracks",
            "--test",
            "ducking",
            "--",
            "--nocapture",
        ])
        .env("AE_REQUIRE_FIXTURES", "1")
        .stdin(Stdio::null())
        .output()
        .context("failed to start cargo test")?;
    fs::write(
        root.join("logs/accept-s8-ducking.log"),
        [&output.stdout[..], &output.stderr[..]].concat(),
    )?;
    let lines = ducking_lines(&String::from_utf8_lossy(&output.stdout))?;
    if lines.is_empty() {
        bail!("the ducking test printed no METRIC line: see logs/accept-s8-ducking.log");
    }
    Ok(judge_ducking(&lines, output.status.success()))
}

fn judge_ducking(lines: &[DuckingLine], ran: bool) -> Vec<Metric> {
    let name = |line: &DuckingLine| {
        format!(
            "{} ({})",
            line.fixture,
            if line.cut { "com cortes" } else { "sem cortes" }
        )
    };
    let least = lines.iter().min_by(|a, b| a.drop_db.total_cmp(&b.drop_db));
    let loudest = lines
        .iter()
        .max_by(|a, b| a.click_db.total_cmp(&b.click_db));
    let quietest_control = lines
        .iter()
        .map(|line| line.control_click_db)
        .fold(f64::INFINITY, f64::min);
    let regions: u32 = lines.iter().map(|line| line.regions).sum();
    let complete = ran && lines.len() == 6;
    vec![
        Metric {
            id: "S8-A1".into(),
            description: "queda da música sob a fala: a janela de 50 ms mais alta durante a \
                          fala, contra a mediana com a música de volta"
                .into(),
            value: least.map_or(0.0, |line| line.drop_db),
            unit: "dB".into(),
            target: format!(">= {MIN_DROP_DB}"),
            pass: complete && lines.iter().all(|line| line.drop_db >= MIN_DROP_DB),
            note: Some(format!(
                "{} medições (3 fixtures, com e sem os cortes do Equilibrado); menor queda em \
                 {}; {regions} regiões de ducking; seno constante codificado pelo caminho da \
                 exportação (FLAC) e lido de volta pelo FFmpeg",
                lines.len(),
                least.map_or_else(String::new, name),
            )),
        },
        Metric {
            id: "S8-A1-cliques".into(),
            description: "pico acima de 2 kHz (Butterworth de 4ª ordem) nas transições do \
                          ducking, relativo ao pico do seno"
                .into(),
            value: loudest.map_or(0.0, |line| line.click_db),
            unit: "dB".into(),
            target: format!("<= {MAX_CLICK_DB}"),
            pass: complete
                && lines.iter().all(|line| line.click_db <= MAX_CLICK_DB)
                // The measure sees a click: the stepped control goes above.
                && quietest_control > MAX_CLICK_DB,
            note: Some(format!(
                "pior em {}; o controle com envelope em degraus e sem fades fica em {:.1} dB \
                 ou mais, acima do limite, o que prova que a medida enxerga um clique",
                loudest.map_or_else(String::new, name),
                quietest_control,
            )),
        },
    ]
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TimelineReport {
    frames: u32,
    fps: f64,
    p95_ms: f64,
    worst_ms: f64,
    slow_frames: u32,
    picture_changed: bool,
    canvas_width: u32,
}

/// Runs one Playwright spec, its output in `log`.
fn playwright(root: &Path, spec: &str, log: &str, env: &[(&str, &Path)]) -> Result<bool> {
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

/// S8-A3: frames per second of the six-track timeline, zoomed and scrolled
/// on every frame, in Edge (the engine of WebView2).
fn timeline_metric(root: &Path, work: &Path) -> Result<Metric> {
    let report = work.join("timeline-tracks.json");
    let passed = playwright(
        root,
        "e2e/timeline-tracks-fps.spec.ts",
        "accept-playwright-tracks.log",
        &[("PARECEREDIT_TRACKS_REPORT", &report)],
    )?;
    let text = fs::read_to_string(&report)
        .context("the browser test wrote no report: see logs/accept-playwright-tracks.log")?;
    let report: TimelineReport = serde_json::from_str(&text)?;
    let slow_allowed = report.frames.div_ceil(20);
    Ok(Metric {
        id: "S8-A3".into(),
        description: "quadros por segundo da timeline de 6 faixas num projeto de 2 h".into(),
        value: report.fps,
        unit: "fps".into(),
        target: ">= 58 (tela de 60 Hz), no máximo 5% dos quadros acima de 25 ms".into(),
        pass: passed
            && report.fps >= 58.0
            && report.slow_frames <= slow_allowed
            && report.picture_changed,
        note: Some(format!(
            "{} quadros; 95% em até {:.1} ms, pior {:.1} ms, {} acima de 25 ms; 3000 cortes, \
             30 músicas com batidas a 120 BPM, 900 regiões de ducking, 120 sobreposições em 2 \
             camadas, 480 efeitos, 2400 blocos de legenda; canvas de {} pixels do dispositivo \
             (janela de 1920x1080 a 150%); zoom e rolagem a cada quadro; Edge com IPC simulado",
            report.frames, report.p95_ms, report.worst_ms, report.slow_frames, report.canvas_width
        )),
    })
}

/// Moving, trimming and deleting on every track, one command per gesture.
fn gestures_metric(root: &Path) -> Result<Metric> {
    let passed = playwright(
        root,
        "e2e/timeline-tracks.spec.ts",
        "accept-playwright-gestures.log",
        &[],
    )?;
    let log = fs::read_to_string(root.join("logs/accept-playwright-gestures.log"))?;
    let count = log
        .lines()
        .find_map(|line| line.trim().strip_suffix(" passed").map(str::to_owned))
        .or_else(|| {
            log.lines().find_map(|line| {
                let line = line.trim();
                line.split_once(" passed (").map(|(n, _)| n.to_owned())
            })
        })
        .and_then(|n| n.trim().parse::<u32>().ok())
        .unwrap_or(0);
    Ok(Metric {
        id: "S8-faixas-gestos".into(),
        description: "mover, aparar e excluir em todas as faixas, um comando por gesto; ímã \
                      da batida"
            .into(),
        value: f64::from(count),
        unit: "testes".into(),
        target: ">= 7, 0 falhas".into(),
        pass: passed && count >= 7,
        note: Some("Playwright e2e/timeline-tracks.spec.ts, Edge com IPC simulado".into()),
    })
}

pub fn measure(root: &Path) -> Result<Vec<Metric>> {
    let work = root.join("target/accept/sprint08");
    if work.exists() {
        fs::remove_dir_all(&work)?;
    }
    fs::create_dir_all(&work)?;
    fs::create_dir_all(root.join("logs"))?;
    let mut metrics = ducking_metrics(root)?;
    metrics.push(tests_metric(
        root,
        "S8-A2",
        "B-roll ancorado na timeline fica no lugar e a legenda segue a fala, no modelo e numa \
         exportação real",
        // One test: the model and a real export of the same project.
        &["-p", "ae-batch", "--test", "anchors"],
        1,
    )?);
    metrics.push(tests_metric(
        root,
        "S8-ordem",
        "sobreposições entre a imagem e as legendas, no tempo de saída, numa exportação real",
        &["-p", "ae-export", "--test", "export", "overlays_"],
        1,
    )?);
    metrics.push(tests_metric(
        root,
        "S8-musica",
        "música e sobreposições no projeto: adicionar, aparar, volume, fades, sem sobreposição \
         de trechos, mixagem no bus",
        &["-p", "ae-tracks", "--test", "music", "--test", "overlay"],
        8,
    )?);
    metrics.push(tests_metric(
        root,
        "S8-musica-lote",
        "o lote exporta a música onde a timeline a põe e para com o nome de um arquivo ausente",
        &["-p", "ae-batch", "--test", "music"],
        4,
    )?);
    metrics.push(tests_metric(
        root,
        "S8-batida",
        "andamento e fase de faixas de clique com ruído (120 e 96 BPM, e sob ruído tão alto \
         quanto os cliques); 60 ruídos de 30 s e 50 ruídos curtos de seed fixa sem batida",
        &["-p", "ae-tracks", "--test", "beats"],
        4,
    )?);
    metrics.push(gestures_metric(root)?);
    metrics.push(timeline_metric(root, &work)?);
    Ok(metrics)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(drop_db: f64, click_db: f64) -> DuckingLine {
        DuckingLine {
            fixture: "f".into(),
            cut: false,
            drop_db,
            click_db,
            control_click_db: -20.0,
            regions: 3,
        }
    }

    #[test]
    fn the_metric_lines_are_read_and_judged() {
        let stdout = "running 1 test\nMETRIC {\"fixture\":\"a\",\"cut\":true,\"drop_db\":14.5,\
                      \"click_db\":-80.0,\"control_click_db\":-30.0,\"regions\":7,\"extra\":1}\n";
        let lines = ducking_lines(stdout).unwrap();
        assert_eq!(lines.len(), 1);
        assert!(lines[0].cut);

        let good: Vec<_> = (0..6).map(|_| line(12.0, -70.0)).collect();
        assert!(judge_ducking(&good, true).iter().all(|m| m.pass));
        // Five fixtures measured out of six is not a pass.
        assert!(judge_ducking(&good[..5], true).iter().all(|m| !m.pass));
        let mut shallow = good;
        shallow[3] = line(9.5, -70.0);
        let judged = judge_ducking(&shallow, true);
        assert!(!judged[0].pass);
        assert!(judged[1].pass);
        assert!((judged[0].value - 9.5).abs() < 1e-9);
    }
}
