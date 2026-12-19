//! Sprint 16 acceptance (rules of docs/adr/0030-decisoes-da-sprint-16.md,
//! items 15 to 19, fixed before measuring):
//!
//! - S16-A6: the `METRIC s16a6` lines of `ae-interop --test roundtrip`: a
//!   sequence with transitions of both kinds in the three formats, read back
//!   by the independent parser of S13-A3, transitions included, at three
//!   rates, with its controls; S13-A3 and S10-A1 in the same run.
//! - S16-A7: the compatibility of S13-A5 with a transition in the project,
//!   by the CLI of v2.0.0 built from its tag.

use std::fs;
use std::path::Path;

use anyhow::Result;

use crate::accept::Metric;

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
/// `PARECEREDIT_ACCEPT_ONLY` names some (intercambio, compat). The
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
    if wanted("intercambio") {
        metrics.push(interchange_metric(root)?);
    }
    if wanted("compat") {
        metrics.push(crate::sprint13::compat_with_transition(root)?);
    }
    Ok(metrics)
}
