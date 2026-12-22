//! `cargo xtask accept --sprint NN`: measures the acceptance criteria marked
//! [M] in docs/SPRINTS.md and writes docs/sprints/sprint-NN-metricas.json.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{bail, Context, Result};
use serde::Serialize;

use crate::util::repo_root;

/// One measured acceptance criterion.
#[derive(Debug, Clone, Serialize)]
pub struct Metric {
    pub id: String,
    pub description: String,
    pub value: f64,
    pub unit: String,
    pub target: String,
    pub pass: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Serialize)]
struct Report<'a> {
    sprint: u32,
    fixtures_unchanged: bool,
    metrics: &'a [Metric],
}

fn parse_sprint(args: &[String]) -> Result<u32> {
    let position = args.iter().position(|a| a == "--sprint");
    let value = position.and_then(|index| args.get(index + 1));
    match value {
        Some(text) => text
            .parse()
            .with_context(|| format!("invalid sprint number `{text}`")),
        None => bail!("usage: cargo xtask accept --sprint NN"),
    }
}

/// BLAKE3 of every file under the fixtures folder, keyed by relative path.
/// Compared before and after the measurements to prove criterion C3
/// (originals are never modified).
fn hash_tree(dir: &Path) -> Result<BTreeMap<String, String>> {
    let mut hashes = BTreeMap::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(current) = pending.pop() {
        if !current.is_dir() {
            continue;
        }
        for entry in fs::read_dir(&current)? {
            let path = entry?.path();
            if path.is_dir() {
                pending.push(path);
            } else {
                let mut hasher = blake3::Hasher::new();
                hasher.update_reader(fs::File::open(&path)?)?;
                let relative = path
                    .strip_prefix(dir)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .into_owned();
                hashes.insert(relative, hasher.finalize().to_hex().to_string());
            }
        }
    }
    Ok(hashes)
}

fn measure(sprint: u32, root: &Path) -> Result<Vec<Metric>> {
    match sprint {
        0 => crate::sprint00::measure(root),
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
        11 => crate::sprint11::measure(root),
        12 => crate::sprint12::measure(root),
        13 => crate::sprint13::measure(root),
        14 => crate::sprint14::measure(root),
        15 => crate::sprint15::measure(root),
        16 => crate::sprint16::measure(root),
        17 => crate::sprint17::measure(root),
        18 => crate::sprint18::measure(root),
        _ => bail!("sprint {sprint} has no acceptance measurements registered"),
    }
}

pub fn run(args: &[String]) -> Result<()> {
    let sprint = parse_sprint(args)?;
    let root = repo_root();
    let fixtures = root.join("tests/fixtures");

    let before = hash_tree(&fixtures)?;
    let metrics = measure(sprint, &root)?;
    let after = hash_tree(&fixtures)?;
    let fixtures_unchanged = before == after;

    let out_dir = root.join("docs/sprints");
    fs::create_dir_all(&out_dir)?;
    let out_path = out_dir.join(format!("sprint-{sprint:02}-metricas.json"));
    let report = Report {
        sprint,
        fixtures_unchanged,
        metrics: &metrics,
    };
    fs::write(&out_path, serde_json::to_string_pretty(&report)? + "\n")?;

    // Sprint 11 (ADR 0023, item 6): a regression metric that fails under a
    // registered caveat, with its condition met, is shown as such and does
    // not fail the run; S11-A1 lists it.
    let caveat = |metric: &Metric| {
        if sprint == 11 && !metric.pass {
            crate::sprint11::caveat(&metric.id, &metrics)
        } else {
            None
        }
    };
    for metric in &metrics {
        let mark = if metric.pass {
            "ok  "
        } else if caveat(metric).is_some() {
            "RESS"
        } else {
            "FAIL"
        };
        println!(
            "[{mark}] {}: {:.3} {} (target {}) - {}",
            metric.id, metric.value, metric.unit, metric.target, metric.description
        );
    }
    println!("fixtures unchanged: {fixtures_unchanged}");
    println!("metrics written to {}", out_path.display());

    let failed: Vec<&str> = metrics
        .iter()
        .filter(|m| !m.pass && caveat(m).is_none())
        .map(|m| m.id.as_str())
        .collect();
    if !fixtures_unchanged {
        bail!("fixtures changed during accept (criterion C3)");
    }
    if !failed.is_empty() {
        bail!("criteria not met: {}", failed.join(", "));
    }
    Ok(())
}
