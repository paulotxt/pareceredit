//! Sprint 15 acceptance (rules of docs/adr/0029-decisoes-da-sprint-15.md,
//! items 12 to 16 and 21, fixed before measuring):
//!
//! - S15-A1: the timeline of the sequence of S13-A4 (20 clips, 2 h) with
//!   the music lane, 50 pieces and 300 regions, by the report of
//!   `sequence-fps.spec.ts`: the rule of S13-A4, the 50 pieces counted on
//!   the canvas, and the same test with the music not simulated as the
//!   control, which must fail.
//! - S15-A2: the `METRIC` line of `ae-batch --test sequence_tracks`, a real
//!   export: the six starts of the music and the overlays of each video on
//!   their frame, the drop of the music of the sequence under the speech
//!   and its clicks, with their controls.
//! - S15-A3: every gesture of the music lane against the call it makes,
//!   `sequence-music-lane.spec.ts`.
//! - S15-A4: the compatibility of S13-A5 with the new tracks in the
//!   project, by the CLI of v2.0.0 built from its tag.
//! - Regressions, no limit changed (item 16): the ceiling of the machine
//!   right before the timeline, S13-A4 (the same run as S15-A1), S13-A5 (the
//!   same run as S15-A4), and S14-A4 with the guard of ADR 0028; S14-A4
//!   only as a diagnostic.

use std::fs;
use std::path::Path;
use std::process::Stdio;

use anyhow::{bail, Context, Result};
use serde_json::Value;

use crate::accept::Metric;

/// The tests of `sequence-music-lane.spec.ts`.
const LANE_TESTS: u32 = 5;
const MIN_DROP_DB: f64 = 10.0;
const MAX_CLICK_DB: f64 = -50.0;

fn timeline_run(root: &Path, report: &Path, log: &str, unsimulated: bool) -> Result<bool> {
    if report.exists() {
        fs::remove_file(report)?;
    }
    let file = fs::File::create(root.join("logs").join(log))?;
    let mut command = crate::util::shim("pnpm");
    command
        .args(["-C", "apps/desktop", "exec", "playwright", "test"])
        .arg("e2e/sequence-fps.spec.ts")
        .env("PARECEREDIT_SEQUENCE_TIMELINE_REPORT", report)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(file.try_clone()?)
        .stderr(file);
    if unsimulated {
        command.env("PARECEREDIT_SEQUENCE_MUSIC_UNSIMULATED", "1");
    }
    Ok(command.status().context("failed to start pnpm")?.success())
}

/// S15-A1, its control, and S13-A4 again from the same run, right after the
/// ceiling of the machine.
fn timeline_metrics(root: &Path, work: &Path) -> Result<Vec<Metric>> {
    let ceiling = crate::sprint11::ceiling(root, "S15-teto-fps")?;
    let timeline = crate::sprint13::fps_metric(root, work)?;
    let report_path = work.join("sequence-timeline-fps.json");
    let text = fs::read_to_string(&report_path)
        .with_context(|| format!("no report at {}", report_path.display()))?;
    let report: Value = serde_json::from_str(&text)?;
    let pieces = report
        .get("musicPieces")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let control_report = work.join("sequence-timeline-fps-controle.json");
    let control_ok = timeline_run(
        root,
        &control_report,
        "accept-s15-timeline-controle.log",
        true,
    )?;
    let mut again = timeline.clone();
    again.id = "S15-S13-A4".into();
    again.description = format!("de novo, ADR 0029, item 16: {}", again.description);
    let a1 = Metric {
        id: "S15-A1".into(),
        description: "quadros por segundo da timeline de sequência com a faixa de música: \
                      20 clipes, 2 h, 3000 cortes, 50 trechos e 300 regiões"
            .into(),
        value: timeline.value,
        unit: "fps".into(),
        target: ">= 58, no máximo 5% dos quadros acima de 25 ms, 50 trechos desenhados".into(),
        pass: timeline.pass && pieces == 50,
        note: Some(format!(
            "{pieces} trechos desenhados na rolagem completa; {}",
            timeline.note.clone().unwrap_or_default()
        )),
    };
    let control = Metric {
        id: "S15-A1-controle".into(),
        description: "controle: o mesmo teste com a música da sequência sem simulação \
                      precisa reprovar"
            .into(),
        value: f64::from(u8::from(control_ok)),
        unit: "passou (1) ou não (0)".into(),
        target: "0".into(),
        pass: !control_ok,
        note: Some("log em logs/accept-s15-timeline-controle.log".into()),
    };
    Ok(vec![ceiling, a1, control, again])
}

/// S15-A2 and its controls, by the `METRIC` line of the export test.
fn export_metrics(root: &Path) -> Result<Vec<Metric>> {
    let output = std::process::Command::new("cargo")
        .current_dir(root)
        .args([
            "test",
            "-p",
            "ae-batch",
            "--test",
            "sequence_tracks",
            "--",
            "--nocapture",
        ])
        .env("AE_REQUIRE_H264", "1")
        .env("AE_REQUIRE_FIXTURES", "1")
        .stdin(Stdio::null())
        .output()
        .context("failed to start cargo test")?;
    let text =
        String::from_utf8_lossy(&[&output.stdout[..], &output.stderr[..]].concat()).into_owned();
    fs::write(root.join("logs/accept-s15-a2.log"), &text)?;
    let Some(line) = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("METRIC "))
    else {
        bail!("the export test printed no METRIC line: see logs/accept-s15-a2.log");
    };
    let metric: Value = serde_json::from_str(line)?;
    let number = |key: &str| {
        metric
            .get(key)
            .and_then(Value::as_f64)
            .with_context(|| format!("the METRIC line has no {key}"))
    };
    let flag = |key: &str| metric.get(key).and_then(Value::as_bool) == Some(true);
    let starts = metric
        .get("starts")
        .and_then(Value::as_array)
        .context("the METRIC line has no starts")?;
    let on_frame = starts
        .iter()
        .filter(|start| {
            let expected = start.get("expected").and_then(Value::as_i64);
            let measured = start.get("measured").and_then(Value::as_i64);
            matches!((expected, measured), (Some(e), Some(m)) if (e - m).abs() <= 1)
        })
        .count();
    let starts_note = starts
        .iter()
        .map(|start| {
            format!(
                "{} do vídeo {}: esperado {}, medido {}",
                if start.get("kind").and_then(Value::as_str) == Some("music") {
                    "música"
                } else {
                    "sobreposição"
                },
                start.get("asset").and_then(Value::as_i64).unwrap_or(0),
                start.get("expected").and_then(Value::as_i64).unwrap_or(-1),
                start
                    .get("measured")
                    .and_then(Value::as_i64)
                    .map_or("nenhum".into(), |frame| frame.to_string()),
            )
        })
        .collect::<Vec<_>>()
        .join("; ");
    let drop = number("dropDb")?;
    let click = number("clickDb")?;
    let control_click = number("controlClickDb")?;
    let control_drop = number("controlDropDb")?;
    Ok(vec![
        Metric {
            id: "S15-A2-começos".into(),
            description: "música e sobreposição de cada vídeo de 3 clipes exportados: começo \
                          no quadro esperado, pela soma dos clipes antes"
                .into(),
            value: on_frame as f64,
            unit: "começos".into(),
            target: "6 de 6, a até 1 quadro".into(),
            pass: on_frame == 6 && starts.len() == 6 && flag("within"),
            note: Some(format!("{starts_note} (quadros da sequência a 30 fps)")),
        },
        Metric {
            id: "S15-A2-controle-começos".into(),
            description: "controle: o começo esperado deslocado 3 quadros precisa reprovar".into(),
            value: f64::from(u8::from(flag("shiftedWithin"))),
            unit: "passou (1) ou não (0)".into(),
            target: "0".into(),
            pass: !flag("shiftedWithin") && metric.get("shiftedWithin").is_some(),
            note: None,
        },
        Metric {
            id: "S15-A2-queda".into(),
            description: "música da sequência (9 kHz) sob a fala de um clipe: a pior janela de \
                          50 ms contra o nível sem fala, no arquivo exportado"
                .into(),
            value: drop,
            unit: "dB".into(),
            target: format!(">= {MIN_DROP_DB}"),
            pass: drop >= MIN_DROP_DB,
            note: Some(format!(
                "{} janelas de fala, {} região(ões); sem fala {:.1} dB, pior janela {:.1} dB",
                number("speechWindows")?,
                number("regions")?,
                number("nominalDb")?,
                number("worstSpeechDb")?
            )),
        },
        Metric {
            id: "S15-A2-controle-queda".into(),
            description: "controle: a mesma sequência com o ducking desligado não cai 10 dB".into(),
            value: control_drop,
            unit: "dB".into(),
            target: format!("< {MIN_DROP_DB}"),
            pass: control_drop < MIN_DROP_DB,
            note: None,
        },
        Metric {
            id: "S15-A2-cliques".into(),
            description: "barramento da música da sequência (220 Hz, MusicBed com as regiões \
                          da sequência, por FLAC): resíduo acima de 2 kHz contra o pico do tom"
                .into(),
            value: click,
            unit: "dB".into(),
            target: format!("<= {MAX_CLICK_DB}"),
            pass: click <= MAX_CLICK_DB,
            note: None,
        },
        Metric {
            id: "S15-A2-controle-cliques".into(),
            description: "controle: o mesmo tom com o envelope em degraus precisa passar de \
                          -50 dB"
                .into(),
            value: control_click,
            unit: "dB".into(),
            target: format!("> {MAX_CLICK_DB}"),
            pass: control_click > MAX_CLICK_DB,
            note: None,
        },
    ])
}

/// The count of the "  5 passed (12.3s)" line of Playwright.
fn playwright_passed(text: &str) -> u32 {
    text.lines()
        .map(str::trim)
        .find_map(|line| {
            let mut words = line.split_whitespace();
            let count = words.next()?.parse().ok()?;
            (words.next() == Some("passed")).then_some(count)
        })
        .unwrap_or(0)
}

/// S15-A3: every gesture of the lane, by its e2e.
fn lane_metric(root: &Path) -> Result<Metric> {
    let log = "accept-s15-a3.log";
    let ok = crate::sprint09::playwright(root, "e2e/sequence-music-lane.spec.ts", log, &[])?;
    let passed = playwright_passed(&fs::read_to_string(root.join("logs").join(log))?);
    Ok(Metric {
        id: "S15-A3".into(),
        description: "gestos da faixa de música da sequência contra a chamada que cada um \
                      faz: corpo e bordas, fades, região, apagar, desfazer, refazer e soltar"
            .into(),
        value: f64::from(passed),
        unit: "testes".into(),
        target: format!("{LANE_TESTS} de {LANE_TESTS}"),
        pass: ok && passed == LANE_TESTS,
        note: Some(format!(
            "e2e/sequence-music-lane.spec.ts; log em logs/{log}"
        )),
    })
}

/// S15-A4 and S13-A5 again, from the same run of the compatibility.
fn compat_metrics(root: &Path) -> Result<Vec<Metric>> {
    let compat = crate::sprint13::compat_metric(root)?;
    let mut a4 = compat.clone();
    a4.id = "S15-A4".into();
    a4.description = format!(
        "{}, com as faixas novas (ADR 0029, item 15): música da sequência com fades, ajuste \
         de região e música e sobreposição de um vídeo num clipe",
        compat.description
    );
    let mut again = compat;
    again.id = "S15-S13-A5".into();
    again.description = format!("de novo, ADR 0029, item 16: {}", again.description);
    Ok(vec![a4, again])
}

/// S14-A4 and the guard of ADR 0028, again (item 16). S14-A4 is only a
/// diagnostic: the ressalva of ADR 0028 still holds while the guard passes.
fn passage_metrics(root: &Path, work: &Path) -> Result<Vec<Metric>> {
    let metrics = crate::sprint14::passage_regression(root, &work.join("passagens"))?;
    Ok(metrics
        .into_iter()
        .filter(|metric| metric.id.starts_with("S14-A4"))
        .map(|mut metric| {
            metric.description = format!("de novo, ADR 0029, item 16: {}", metric.description);
            match metric.id.as_str() {
                "S14-A4" => {
                    metric.target = format!(
                        "{} (só diagnóstico: a ressalva do ADR 0028 vale; não reprova a \
                         Sprint 15)",
                        metric.target
                    );
                    metric.pass = true;
                }
                "S14-A4-ressalva" => {
                    // The guard, with its own limit unchanged: it must pass.
                    metric.target = "1 (a guarda do ADR 0028 passa)".into();
                    metric.pass = metric.value >= 1.0;
                }
                _ => {}
            }
            metric.id = format!("S15-{}", metric.id);
            metric
        })
        .collect())
}

/// The metrics a development run measures: all of them, unless
/// `PARECEREDIT_ACCEPT_ONLY` names some (timeline, exportacao, faixa,
/// compat, passagens). The acceptance of the sprint always runs without it.
fn wanted(group: &str) -> bool {
    std::env::var("PARECEREDIT_ACCEPT_ONLY").map_or(true, |only| {
        only.split(',').any(|name| name.trim() == group)
    })
}

pub fn measure(root: &Path) -> Result<Vec<Metric>> {
    let work = root.join("target/accept/sprint15");
    if work.exists() {
        fs::remove_dir_all(&work)?;
    }
    fs::create_dir_all(&work)?;
    fs::create_dir_all(root.join("logs"))?;
    let mut metrics = Vec::new();
    if wanted("exportacao") {
        metrics.extend(export_metrics(root)?);
    }
    if wanted("faixa") {
        metrics.push(lane_metric(root)?);
    }
    if wanted("timeline") {
        metrics.extend(timeline_metrics(root, &work)?);
    }
    if wanted("compat") {
        metrics.extend(compat_metrics(root)?);
    }
    if wanted("passagens") {
        metrics.extend(passage_metrics(root, &work)?);
    }
    Ok(metrics)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_passed_line_of_playwright_is_counted() {
        assert_eq!(
            playwright_passed("Running 5 tests\n\n  5 passed (21.4s)\n"),
            5
        );
        assert_eq!(playwright_passed("  1 failed\n  4 passed (9s)\n"), 4);
        assert_eq!(playwright_passed("nothing"), 0);
    }
}
