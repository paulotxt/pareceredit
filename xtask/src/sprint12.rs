//! Sprint 12 acceptance (rules of docs/adr/0024-decisoes-da-sprint-12.md,
//! item 18 to 21, fixed before measuring):
//!
//! - S12-A1: the Vitest file of the edited time: the fast conversions
//!   against the reference functions on 500 seeded random projects, the
//!   round trip at every clip edge and a control with an error of 1 ms;
//! - S12-A2: the Playwright file of the editor timeline: split, ripple
//!   delete, both trims, undo and the menu, on a simulated Rust side, with
//!   the seams checked after every edit and undo, and the split and the
//!   join undone and redone on their own history;
//! - S12-A3 [M]: frames per second of the timeline in the edited mode, two
//!   hours with 3000 accepted cuts, zoomed and scrolled on every frame (the
//!   rule of S2-A7), right after the ceiling of an empty page (ADR 0023,
//!   item 7);
//! - the data invariant on the app (INV-dados).

use std::fs;
use std::path::Path;
use std::process::Stdio;

use anyhow::{Context, Result};

use crate::accept::Metric;
use crate::sprint02::TimelineReport;

/// The count of the "4 passed" line of Playwright's line reporter.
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

fn time_metric(root: &Path) -> Result<Metric> {
    let (passed, ok) = crate::sprint09::vitest(
        root,
        "src/features/timeline/editedTime.test.ts",
        "accept-s12-edited-time.log",
    )?;
    Ok(Metric {
        id: "S12-A1".into(),
        description: "ida e volta entre fonte e tempo editado: conversão rápida igual à de \
                      referência em 500 projetos aleatórios, exata em toda borda de clipe, com \
                      controle de 1 ms"
            .into(),
        value: f64::from(passed),
        unit: "testes".into(),
        target: ">= 12, 0 falhas".into(),
        pass: ok && passed >= 12,
        note: Some("logs/accept-s12-edited-time.log".into()),
    })
}

fn editor_metric(root: &Path) -> Result<Metric> {
    let log_path = root.join("logs/accept-s12-editor.log");
    let output = crate::util::shim("pnpm")
        .args(["-C", "apps/desktop", "exec", "playwright", "test"])
        .args(["e2e/timeline-editor.spec.ts", "--reporter=line"])
        .current_dir(root)
        .stdin(Stdio::null())
        .output()
        .context("failed to start pnpm")?;
    let text =
        String::from_utf8_lossy(&[&output.stdout[..], &output.stderr[..]].concat()).into_owned();
    fs::write(&log_path, &text)?;
    let passed = playwright_passed(&text);
    Ok(Metric {
        id: "S12-A2".into(),
        description: "dividir, apagar com ripple, aparar as duas bordas, desfazer e o menu \
                      mandam os comandos esperados, e as emendas aparecem no lugar novo depois \
                      de cada edição e de cada desfazer; a divisão e a junção se desfazem e se \
                      refazem sem o backend (e2e com IPC simulado)"
            .into(),
        value: f64::from(passed),
        unit: "testes".into(),
        target: "= 5, 0 falhas".into(),
        pass: output.status.success() && passed == 5,
        note: Some("logs/accept-s12-editor.log".into()),
    })
}

/// S12-A3: the edited mode of `timeline-fps.spec.ts`, by its own report.
fn fps_metric(root: &Path, work: &Path) -> Result<Metric> {
    let report = work.join("edited-timeline-fps.json");
    let log = fs::File::create(root.join("logs/accept-s12-timeline-fps.log"))?;
    let status = crate::util::shim("pnpm")
        .args(["-C", "apps/desktop", "exec", "playwright", "test"])
        .args(["e2e/timeline-fps.spec.ts", "-g", "edited timeline"])
        .env("PARECEREDIT_EDITED_TIMELINE_REPORT", &report)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .status()
        .context("failed to start pnpm")?;
    let text = fs::read_to_string(&report).with_context(|| {
        format!(
            "the browser test wrote no report (exit {status}): see \
             logs/accept-s12-timeline-fps.log"
        )
    })?;
    let report: TimelineReport = serde_json::from_str(&text)?;
    let slow_allowed = report.frames.div_ceil(20);
    Ok(Metric {
        id: "S12-A3".into(),
        description: "quadros por segundo da timeline no modo Editado, 2 h com 3000 cortes \
                      aceitos fechados"
            .into(),
        value: report.fps,
        unit: "fps".into(),
        target: ">= 58, no máximo 5% dos quadros acima de 25 ms".into(),
        pass: status.success()
            && report.fps >= 58.0
            && report.picture_changed
            && report.slow_frames <= slow_allowed,
        note: Some(format!(
            "{} quadros; 95% em até {:.1} ms, pior {:.1} ms, {} acima de 25 ms; 3000 clipes \
             com emenda, 240 miniaturas, canvas de {} pixels do dispositivo (janela de \
             1920x1080 a 150%); zoom e rolagem a cada quadro; Edge com IPC simulado",
            report.frames, report.p95_ms, report.worst_ms, report.slow_frames, report.canvas_width
        )),
    })
}

pub fn measure(root: &Path) -> Result<Vec<Metric>> {
    let work = root.join("target/accept/sprint12");
    if work.exists() {
        fs::remove_dir_all(&work)?;
    }
    fs::create_dir_all(&work)?;
    fs::create_dir_all(root.join("logs"))?;
    let mut metrics = vec![time_metric(root)?, editor_metric(root)?];
    // The ceiling of the machine right before the timeline (ADR 0024, item 20).
    metrics.push(crate::sprint11::ceiling(root, "S12-teto-fps")?);
    metrics.push(fps_metric(root, &work)?);
    // The app, started on an empty data folder, writes only there.
    crate::sprint00::build_app(root)?;
    let data = crate::sprint00::fresh_app_data(&work)?;
    let real = crate::sprint00::RealData::snapshot();
    crate::sprint00::run_probe(root, &data, &work.join("layout.json"), None)?;
    metrics.push(crate::sprint00::data_folder_metric(
        "S12-INV-dados",
        &data,
        &real,
    ));
    Ok(metrics)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_count_of_playwright_is_read() {
        let text = "Running 4 tests using 1 worker\n  4 passed (16.7s)\n";
        assert_eq!(playwright_passed(text), 4);
        assert_eq!(playwright_passed("  2 failed\n  2 passed (16.7s)"), 2);
        assert_eq!(playwright_passed("no tests"), 0);
    }
}
