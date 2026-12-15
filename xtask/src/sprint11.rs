//! Acceptance of Sprint 11 (ADR 0023).
//!
//! - S11-A1: the regression. The measurements of Sprints 1 to 10 run again,
//!   one sprint after the other, unchanged, into this sprint's metrics file
//!   only. A metric that fails counts only when it is not in the caveat map
//!   of ADR 0023, item 6, under the condition written there; every [M]
//!   criterion of those sprints in docs/SPRINTS.md must have a metric.
//! - The frame-rate ceiling of an empty page is measured right before the
//!   two timeline measures (item 7), as a diagnostic.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Stdio;

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::accept::Metric;

/// The sprints the regression measures (ADR 0023, item 1).
const SPRINTS: std::ops::RangeInclusive<u32> = 1..=10;
/// The frame rate both timeline measures ask for (S2-A7, S8-A3).
const TIMELINE_FPS: f64 = 58.0;

fn measure_sprint(sprint: u32, root: &Path) -> Result<Vec<Metric>> {
    match sprint {
        1 => crate::sprint01::measure(root),
        2 => crate::sprint02::measure(root),
        3 => crate::sprint03::measure(root),
        4 => crate::sprint04::measure(root),
        5 => crate::sprint05::measure(root),
        6 => crate::sprint06::measure(root),
        7 => crate::sprint07::measure(root),
        8 => crate::sprint08::measure(root),
        9 => crate::sprint09::measure(root),
        10 => crate::sprint10::measure(root),
        _ => anyhow::bail!("sprint {sprint} is not part of the regression"),
    }
}

/// The [M] criteria of Sprints 1 to 10, as `docs/SPRINTS.md` marks them:
/// `**S2-A1 [M]:**`.
fn measured_criteria(sprints: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for line in sprints.lines() {
        let Some(rest) = line.trim_start().strip_prefix("- **") else {
            continue;
        };
        let Some(id) = rest.split_whitespace().next() else {
            continue;
        };
        let marked = rest[id.len()..].trim_start().starts_with("[M]");
        let sprint = id
            .strip_prefix('S')
            .and_then(|tail| tail.split('-').next())
            .and_then(|number| number.parse::<u32>().ok());
        if marked && sprint.is_some_and(|sprint| SPRINTS.contains(&sprint)) {
            found.insert(id.to_owned());
        }
    }
    found
}

/// Whether metric `id` belongs to criterion `criterion` (`S2-A1-soft` and
/// `S2-A1` belong to `S2-A1`; `S2-A10` does not).
fn belongs(id: &str, criterion: &str) -> bool {
    id == criterion
        || id
            .strip_prefix(criterion)
            .is_some_and(|rest| rest.starts_with('-'))
}

fn passed(metrics: &[Metric], id: &str) -> bool {
    metrics.iter().any(|metric| metric.id == id && metric.pass)
}

/// The caveat of ADR 0023, item 6, that covers the failed metric `id`, when
/// its condition holds in this same run. `None`: the failure counts.
pub fn caveat(id: &str, metrics: &[Metric]) -> Option<&'static str> {
    let ceiling_below = |probe: &str| {
        metrics
            .iter()
            .find(|metric| metric.id == probe)
            .is_some_and(|metric| metric.value < TIMELINE_FPS)
    };
    match id {
        "S5-A2-speech" if passed(metrics, "S5-A2-speech-vs-clean") => {
            Some("ADR 0015, item 37 (S5-A2-speech-vs-clean passou)")
        }
        "S9-A3-picture"
            if ["S9-A3-speech", "S9-A3-hlg", "S9-A3-paridade"]
                .iter()
                .all(|other| passed(metrics, other)) =>
        {
            Some("ADR 0020, item 24, nota da S9-T07 (fala, HLG e paridade passaram)")
        }
        "S2-A7-timeline" if ceiling_below("S11-teto-fps-s2") => {
            Some("B7 e B9: a página vazia ficou abaixo de 58 fps na mesma rodada")
        }
        "S8-A3" if ceiling_below("S11-teto-fps-s8") => {
            Some("B7 e B9: a página vazia ficou abaixo de 58 fps na mesma rodada")
        }
        _ => None,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CeilingReport {
    frames: u32,
    fps: f64,
    slow_frames: u32,
}

/// ADR 0023, item 7: the frame rate of an empty page in the same Edge, with
/// the timing loop of the timeline tests. Diagnostic: always passes when it
/// was measured.
fn ceiling(root: &Path, id: &str) -> Result<Metric> {
    let work = root.join("target/accept/sprint11");
    fs::create_dir_all(&work)?;
    let report = work.join(format!("{id}.json"));
    if report.exists() {
        fs::remove_file(&report)?;
    }
    let log_path = root.join(format!("logs/accept-s11-{id}.log"));
    let log = fs::File::create(&log_path)?;
    let status = crate::util::shim("pnpm")
        .args(["-C", "apps/desktop", "exec", "playwright", "test"])
        .arg("e2e/fps-ceiling.spec.ts")
        .env("PARECEREDIT_CEILING_REPORT", &report)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .status()
        .context("failed to start pnpm")?;
    let text = fs::read_to_string(&report).with_context(|| {
        format!(
            "the ceiling probe wrote no report (exit {status}): see {}",
            log_path.display()
        )
    })?;
    let report: CeilingReport = serde_json::from_str(&text)?;
    Ok(Metric {
        id: id.into(),
        description: "quadros por segundo de uma página vazia no mesmo Edge (teto da máquina)"
            .into(),
        value: report.fps,
        unit: "fps".into(),
        target: "diagnóstico, sem limite".into(),
        pass: status.success(),
        note: Some(format!(
            "{} quadros, {} acima de 25 ms; janela de 1920x1080 a 150%",
            report.frames, report.slow_frames
        )),
    })
}

fn failed_measure(sprint: u32, error: &anyhow::Error) -> Metric {
    Metric {
        id: format!("S{sprint}-medicao"),
        description: format!("a medição da Sprint {sprint} terminou"),
        value: 0.0,
        unit: "".into(),
        target: "sem erro".into(),
        pass: false,
        note: Some(format!("{error:#}")),
    }
}

/// S11-A1 over the metrics of the regression (ADR 0023, items 4 to 6).
fn regression_metric(root: &Path, metrics: &[Metric]) -> Result<Metric> {
    let sprints = fs::read_to_string(root.join("docs/SPRINTS.md"))?;
    let criteria = measured_criteria(&sprints);
    let uncovered: Vec<&String> = criteria
        .iter()
        .filter(|criterion| !metrics.iter().any(|metric| belongs(&metric.id, criterion)))
        .collect();
    let mut counted = Vec::new();
    let mut caveated = Vec::new();
    for metric in metrics.iter().filter(|metric| !metric.pass) {
        match caveat(&metric.id, metrics) {
            Some(reason) => caveated.push(format!("{} ({reason})", metric.id)),
            None => counted.push(metric.id.clone()),
        }
    }
    let regression = metrics
        .iter()
        .filter(|metric| !metric.id.starts_with("S11-"))
        .count();
    Ok(Metric {
        id: "S11-A1".into(),
        description: "métricas das Sprints 1 a 10 que reprovaram sem ressalva do ADR 0023, \
                      e critérios [M] sem métrica"
            .into(),
        value: (counted.len() + uncovered.len()) as f64,
        unit: "problemas".into(),
        target: "= 0".into(),
        pass: counted.is_empty() && uncovered.is_empty() && !criteria.is_empty(),
        note: Some(format!(
            "{regression} métricas de {} critérios [M]; reprovadas sem ressalva: {}; com \
             ressalva: {}; critérios sem métrica: {}",
            criteria.len(),
            list(&counted),
            list(&caveated),
            list(&uncovered)
        )),
    })
}

fn list<T: AsRef<str>>(items: &[T]) -> String {
    if items.is_empty() {
        "nenhuma".into()
    } else {
        items
            .iter()
            .map(AsRef::as_ref)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

pub fn measure(root: &Path) -> Result<Vec<Metric>> {
    let mut metrics = Vec::new();
    for sprint in SPRINTS {
        // The ceiling right before each timeline measure (item 7).
        if sprint == 2 || sprint == 8 {
            let id = format!("S11-teto-fps-s{sprint}");
            metrics.push(ceiling(root, &id).unwrap_or_else(|error| Metric {
                id,
                description: "teto de quadros não medido".into(),
                value: f64::NAN,
                unit: "fps".into(),
                target: "diagnóstico, sem limite".into(),
                pass: false,
                note: Some(format!("{error:#}")),
            }));
        }
        eprintln!("regression: Sprint {sprint}");
        match measure_sprint(sprint, root) {
            Ok(found) => metrics.extend(found),
            Err(error) => metrics.push(failed_measure(sprint, &error)),
        }
        // Item "Consequências": the work folder of a measured sprint goes,
        // to keep the disk; caches (`cache`, `sprint06-cache`) stay.
        let work = root.join(format!("target/accept/sprint{sprint:02}"));
        if work.exists() {
            fs::remove_dir_all(&work)
                .with_context(|| format!("cannot remove {}", work.display()))?;
        }
    }
    let summary = regression_metric(root, &metrics)?;
    metrics.push(summary);
    Ok(metrics)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metric(id: &str, value: f64, pass: bool) -> Metric {
        Metric {
            id: id.into(),
            description: String::new(),
            value,
            unit: String::new(),
            target: String::new(),
            pass,
            note: None,
        }
    }

    #[test]
    fn the_measured_criteria_are_read_from_the_sprint_plan() {
        let plan = "- **S1-A1 [M]:** todas.\n- **S1-A6:** não.\n  - **S2-A10 [M]:** sim.\n\
                    - **S0-A4 [M] (P1):** fora.\n- **S11-A1:** fora.\n";
        let found: Vec<String> = measured_criteria(plan).into_iter().collect();
        assert_eq!(found, ["S1-A1", "S2-A10"]);
        assert!(belongs("S2-A1-soft", "S2-A1"));
        assert!(belongs("S2-A1", "S2-A1"));
        assert!(!belongs("S2-A10", "S2-A1"));
    }

    #[test]
    fn a_caveat_holds_only_under_its_condition() {
        let mut metrics = vec![
            metric("S5-A2-speech", -1.0, false),
            metric("S5-A2-speech-vs-clean", -0.2, true),
            metric("S2-A7-timeline", 56.0, false),
            metric("S11-teto-fps-s2", 59.0, true),
        ];
        assert!(caveat("S5-A2-speech", &metrics).is_some());
        // The ceiling was fine: a slow timeline is the product's.
        assert!(caveat("S2-A7-timeline", &metrics).is_none());
        metrics[3].value = 55.0;
        assert!(caveat("S2-A7-timeline", &metrics).is_some());
        metrics[1].pass = false;
        assert!(caveat("S5-A2-speech", &metrics).is_none());
        assert!(caveat("S4-A1", &metrics).is_none());
    }
}
