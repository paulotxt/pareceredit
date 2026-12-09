//! Acceptance measurements of Sprint 2 (docs/SPRINTS.md), made end to end
//! through the `ae` CLI, the built desktop app and the browser tests.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use ae_core::ops::{OpKind, Operation, SourceRange};
use ae_core::project::AssetId;
use ae_core::time::Micros;
use ae_core::timemap::TimeMap;
use ae_cuts::{suggest, CutInput, CutParams, Intensity};
use anyhow::{bail, Context, Result};
use serde::Deserialize;
use serde_json::Value;

use crate::accept::Metric;
use crate::sprint01::{build_cli, long_source, run_ae, FlowStep};

const INTENSITIES: [(Intensity, &str); 3] = [
    (Intensity::Soft, "soft"),
    (Intensity::Balanced, "balanced"),
    (Intensity::Dynamic, "dynamic"),
];
/// Sample rate the exported sound is checked at.
const SAMPLE_RATE: i64 = 48_000;

/// One line of `ae process`.
#[derive(Deserialize)]
struct Processed {
    analyses_computed: Vec<String>,
    cut_ranges: Vec<SourceRange>,
    output_duration_us: i64,
    exported: Option<Exported>,
}

#[derive(Deserialize)]
struct Exported {
    output: PathBuf,
    duration_us: i64,
}

/// What the answer key of the fixtures says about the speech.
struct Known {
    silences: Vec<SourceRange>,
    speech: Vec<SourceRange>,
    breaths: Vec<SourceRange>,
    words: Vec<SourceRange>,
    duration: Micros,
}

fn span(value: &Value) -> Result<SourceRange> {
    let field = |name: &str| {
        value
            .get(name)
            .and_then(Value::as_i64)
            .with_context(|| format!("the manifest lacks `{name}`"))
    };
    Ok(SourceRange::new(
        Micros(field("start_us")?),
        Micros(field("end_us")?),
    ))
}

fn known(fixtures: &Path) -> Result<Known> {
    let text = fs::read_to_string(fixtures.join("manifest.json"))
        .context("tests/fixtures/manifest.json is missing: run `cargo xtask fixtures`")?;
    let manifest: Value = serde_json::from_str(&text)?;
    let list = |pointer: &str| {
        manifest
            .pointer(pointer)
            .and_then(Value::as_array)
            .with_context(|| format!("the manifest lacks `{pointer}`"))
    };
    let silences: Vec<SourceRange> = list("/transcript/silences")?
        .iter()
        .map(span)
        .collect::<Result<_>>()?;
    let breaths = list("/transcript/silences")?
        .iter()
        .filter_map(|silence| silence.get("breath"))
        .map(span)
        .collect::<Result<_>>()?;
    let words = list("/transcript/words")?
        .iter()
        .map(span)
        .collect::<Result<_>>()?;
    let duration = Micros(
        manifest
            .pointer("/files/0/duration_us")
            .and_then(Value::as_i64)
            .context("the manifest lacks the duration of the base fixture")?,
    );
    let mut speech = Vec::new();
    let mut cursor = Micros::ZERO;
    for silence in &silences {
        if silence.start > cursor {
            speech.push(SourceRange::new(cursor, silence.start));
        }
        cursor = silence.end;
    }
    if duration > cursor {
        speech.push(SourceRange::new(cursor, duration));
    }
    Ok(Known {
        silences,
        speech,
        breaths,
        words,
        duration,
    })
}

fn process(
    ae: &Path,
    project: &Path,
    cache: &Path,
    intensity: &str,
    export: Option<&Path>,
) -> Result<Processed> {
    let mut args: Vec<OsString> = vec![
        "process".into(),
        project.into(),
        "--cuts".into(),
        intensity.into(),
        "--cache".into(),
        cache.into(),
    ];
    if let Some(folder) = export {
        args.push("--export".into());
        args.push(folder.into());
    }
    let output = run_ae(ae, &args)?;
    let line = output
        .lines()
        .find(|line| line.starts_with('{'))
        .context("`ae process` printed nothing")?;
    Ok(serde_json::from_str(line)?)
}

fn cut_ranges(operations: &[Operation]) -> Vec<SourceRange> {
    operations
        .iter()
        .filter(|operation| operation.kind == OpKind::Cut)
        .map(|operation| operation.range)
        .collect()
}

/// What one intensity did on the clean fixture.
struct Run {
    name: &'static str,
    edges: usize,
    edges_within: usize,
    worst_edge_ms: i64,
    invasion_ms: i64,
    borderline: usize,
    cuts: usize,
    expected_cuts: usize,
    processed: Processed,
}

/// Compares the cuts `ae process` made with those the engine makes from the
/// answer key, as the criteria S2-A1 and S2-A2 ask.
fn compare(known: &Known, intensity: Intensity, name: &'static str, processed: Processed) -> Run {
    let params = CutParams::preset(intensity);
    // A silence whose true length is within 50 ms of the minimum may fall on
    // either side of it with a detection error the criterion allows: whether
    // it is cut is not a mistake either way, so it is left out of both sides.
    let borderline: Vec<SourceRange> = known
        .silences
        .iter()
        .copied()
        .filter(|silence| (silence.duration() - params.min_silence).0.abs() <= 50_000)
        .collect();
    let decided = |cuts: Vec<SourceRange>| -> Vec<SourceRange> {
        cuts.into_iter()
            .filter(|cut| !borderline.iter().any(|silence| silence.overlaps(*cut)))
            .collect()
    };
    let expected = decided(cut_ranges(&suggest(
        &CutInput {
            asset_id: AssetId(1),
            duration: known.duration,
            speech: &known.speech,
            breaths: &known.breaths,
        },
        &params,
        1,
    )));
    let found = decided(processed.cut_ranges.clone());

    // The first and last instants of the file are not edges of speech.
    let inner = |edge: &Micros| edge.0 > 0 && edge.0 < known.duration.0 - 50_000;
    let expected_edges: Vec<Micros> = expected
        .iter()
        .flat_map(|cut| [cut.start, cut.end])
        .filter(inner)
        .collect();
    let errors: Vec<i64> = found
        .iter()
        .flat_map(|cut| [cut.start, cut.end])
        .filter(inner)
        .map(|edge| {
            expected_edges
                .iter()
                .map(|expected| (expected.0 - edge.0).abs())
                .min()
                .unwrap_or(i64::MAX)
                / 1000
        })
        .collect();
    // Every cut, borderline ones included, against every word.
    let invasion_ms = processed
        .cut_ranges
        .iter()
        .flat_map(|cut| {
            known
                .words
                .iter()
                .filter_map(|word| cut.intersection(*word))
        })
        .map(|common| common.duration().0 / 1000)
        .max()
        .unwrap_or(0);
    Run {
        name,
        edges: errors.len(),
        edges_within: errors.iter().filter(|&&error| error <= 50).count(),
        worst_edge_ms: errors.iter().copied().max().unwrap_or(0),
        invasion_ms,
        borderline: borderline.len(),
        cuts: found.len(),
        expected_cuts: expected.len(),
        processed,
    }
}

/// S2-A1 and S2-A2, one pair of metrics per intensity.
fn cut_metrics(runs: &[Run]) -> Vec<Metric> {
    let mut metrics = Vec::new();
    for run in runs {
        let ratio = if run.edges == 0 {
            0.0
        } else {
            run.edges_within as f64 / run.edges as f64
        };
        metrics.push(Metric {
            id: format!("S2-A1-{}", run.name),
            description: "cut edges within 50 ms of where the answer key puts them".into(),
            value: ratio,
            unit: "ratio".into(),
            target: ">= 0.95".into(),
            pass: ratio >= 0.95 && run.edges > 0 && run.cuts == run.expected_cuts,
            note: Some(format!(
                "{} of {} edges, worst {} ms; {} cuts for {} expected; {} silences at the \
                 minimum length left out",
                run.edges_within,
                run.edges,
                run.worst_edge_ms,
                run.cuts,
                run.expected_cuts,
                run.borderline
            )),
        });
        metrics.push(Metric {
            id: format!("S2-A2-{}", run.name),
            description: "longest stretch of a word taken by a cut".into(),
            value: run.invasion_ms as f64,
            unit: "ms".into(),
            target: "<= 30".into(),
            pass: run.invasion_ms <= 30,
            note: Some(format!(
                "{} cuts against the words of the answer key",
                run.processed.cut_ranges.len()
            )),
        });
    }
    metrics
}

/// S2-A5: after the first run, opening the project again and running the
/// engine twice more computed no analysis.
fn cache_metric(runs: &[Run]) -> Metric {
    let first = runs
        .first()
        .map_or(0, |run| run.processed.analyses_computed.len());
    let later: usize = runs
        .iter()
        .skip(1)
        .map(|run| run.processed.analyses_computed.len())
        .sum();
    let reopenings = runs.len().saturating_sub(1);
    let hits = first * reopenings - later.min(first * reopenings);
    Metric {
        id: "S2-A5".into(),
        description: "analyses found in the cache when the project is opened again".into(),
        value: hits as f64,
        unit: format!("of {}", first * reopenings),
        target: format!("= {}", first * reopenings),
        pass: first == 5 && later == 0 && reopenings > 0,
        note: Some(format!(
            "{first} analyses computed on the first run, {later} on the {reopenings} later ones; \
             that a new version of one algorithm invalidates only its result is covered by \
             the tests of ae-analysis (run.rs)"
        )),
    }
}

fn decode_audio(media: &Path) -> Result<Vec<i16>> {
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(media)
        .args(["-map", "0:a:0", "-ac", "1", "-ar", &SAMPLE_RATE.to_string()])
        .args(["-f", "s16le", "pipe:1"])
        .output()
        .context("failed to run ffmpeg")?;
    if !output.status.success() {
        bail!(
            "audio decode failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(output
        .stdout
        .chunks_exact(2)
        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
        .collect())
}

/// Largest step between neighbouring samples within `reach` samples of each
/// join, as a fraction of full scale.
fn worst_step_near(samples: &[i16], joins: &[i64], reach: i64) -> f64 {
    let mut worst = 0i32;
    for &join in joins {
        let first = usize::try_from((join - reach).max(1)).unwrap_or(1);
        let last = usize::try_from(join + reach)
            .unwrap_or(0)
            .min(samples.len().saturating_sub(1));
        for index in first..=last {
            let step = (i32::from(samples[index]) - i32::from(samples[index - 1])).abs();
            worst = worst.max(step);
        }
    }
    f64::from(worst) / 32_768.0
}

/// A step this large between two samples in what should be a faded silence
/// is a click.
const CLICK_STEP: f64 = 0.02;

/// S2-A6: the export with the most cuts lasts the sum of the kept pieces,
/// and no join clicks.
fn export_metrics(run: &Run) -> Result<Vec<Metric>> {
    let exported = run
        .processed
        .exported
        .as_ref()
        .context("the dynamic run exported nothing")?;
    let probed = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "csv=p=0",
        ])
        .arg(&exported.output)
        .output()
        .context("failed to run ffprobe")?;
    let measured: f64 = String::from_utf8_lossy(&probed.stdout)
        .trim()
        .parse()
        .context("ffprobe gave no duration for the export")?;
    let difference_ms = measured * 1000.0 - run.processed.output_duration_us as f64 / 1000.0;
    // The fixture is 30 fps.
    let frame_ms = 1000.0 / 30.0;

    // The joins: where each kept piece starts in the output, as reported by
    // the time map of the cuts. Frame rounding moves a join by up to a frame.
    let map = TimeMap::from_cuts(Micros(i64::MAX / 4), &run.processed.cut_ranges);
    let joins: Vec<i64> = map
        .pieces()
        .iter()
        .skip(1)
        .map(|piece| piece.output_start.0 * SAMPLE_RATE / 1_000_000)
        .collect();
    let samples = decode_audio(&exported.output)?;
    let worst = worst_step_near(&samples, &joins, SAMPLE_RATE / 20);
    Ok(vec![
        Metric {
            id: "S2-A6-duracao".into(),
            description: "exported length minus the sum of the kept pieces".into(),
            value: difference_ms,
            unit: "ms".into(),
            target: "within +-33.4 (1 frame)".into(),
            pass: difference_ms.abs() <= frame_ms + 0.1
                && (exported.duration_us as f64 / 1000.0 - measured * 1000.0).abs() <= frame_ms,
            note: Some(format!(
                "{} cuts ({}); file of {measured:.3} s, kept pieces add up to {:.3} s",
                run.processed.cut_ranges.len(),
                run.name,
                run.processed.output_duration_us as f64 / 1e6
            )),
        },
        Metric {
            id: "S2-A6-emendas".into(),
            description: "largest step between samples within 50 ms of a join".into(),
            value: worst,
            unit: "of full scale".into(),
            target: format!("<= {CLICK_STEP}"),
            pass: worst <= CLICK_STEP && !joins.is_empty(),
            note: Some(format!(
                "{} joins in {}",
                joins.len(),
                exported.output.display()
            )),
        },
    ])
}

/// S2-A7, first half: every analysis of ten minutes of 1080p, from nothing.
fn analysis_time(ae: &Path, root: &Path, work: &Path) -> Result<Metric> {
    let source = long_source(root)?;
    let project = work.join("dez-minutos.autoedit");
    run_ae(
        ae,
        &[
            OsString::from("import"),
            project.clone().into(),
            source.into(),
        ],
    )?;
    let started = Instant::now();
    let processed = process(ae, &project, &work.join("cache-dez-minutos"), "soft", None)?;
    let seconds = started.elapsed().as_secs_f64();
    Ok(Metric {
        id: "S2-A7-analise".into(),
        description: "initial analysis of 10 min of 1080p30, from an empty cache".into(),
        value: seconds,
        unit: "s".into(),
        target: "<= 60".into(),
        pass: seconds <= 60.0 && processed.analyses_computed.len() == 5,
        note: Some(format!(
            "{} analyses ({}), scenes read from the original; synthetic source (testsrc2 \
             and a sine tone)",
            processed.analyses_computed.len(),
            processed.analyses_computed.join(", ")
        )),
    })
}

/// Steps of the flow probe of the app (`flowProbe.ts`) that belong to this sprint.
const FLOW_STEPS: [&str; 5] = [
    "analysis",
    "suggest cuts",
    "accept, undo and redo",
    "export with cuts",
    "edits survive reopening",
];

/// The sprint in the real app: after the Sprint 1 flow, the window waits for
/// the analyses, suggests and accepts cuts, undoes and redoes, exports with
/// the cuts and reopens the project. What it left on disk is then checked
/// from the outside.
fn app_flow(ae: &Path, root: &Path, data: &Path, fixtures: &Path, work: &Path) -> Result<Metric> {
    let media = fixtures.join("ação e vídeos/fala base.mp4");
    let dir = work.join("sonda ação");
    if dir.exists() {
        fs::remove_dir_all(&dir)?;
    }
    fs::create_dir_all(&dir)?;
    let report = crate::sprint00::run_probe(
        root,
        data,
        &work.join("fluxo-app.json"),
        Some(("PARECEREDIT_PROBE_FLOW", &media)),
    )?;
    let steps: Vec<FlowStep> = serde_json::from_str(&report)?;
    // A failure in an earlier step keeps the steps of this sprint from running.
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

    // From the outside: the operations stored in the project and the export.
    let project = dir.join("segundo projeto.autoedit");
    let listed = run_ae(ae, &[OsString::from("operations"), project.into()])?;
    let operations: Vec<Operation> = listed
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()?;
    let cuts: Vec<SourceRange> = operations
        .iter()
        .filter(|operation| {
            operation.kind == OpKind::Cut && operation.state == ae_core::ops::OpState::Accepted
        })
        .map(|operation| operation.range)
        .collect();
    if cuts.len() < 5 {
        problems.push(format!(
            "{} accepted cuts stored in the project",
            cuts.len()
        ));
    }
    let source_duration = Micros(44_340_958);
    let expected = TimeMap::from_cuts(source_duration, &cuts).output_duration();
    let exported = dir.join("exportado com cortes.mp4");
    match run_ae(ae, &[OsString::from("probe"), exported.into()]) {
        Ok(line) => {
            let probed: Value = serde_json::from_str(line.trim())?;
            let audio = probed
                .pointer("/info/audio")
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            let close = |pointer: &str| {
                probed
                    .pointer(pointer)
                    .and_then(Value::as_i64)
                    .is_some_and(|us| (us - expected.0).abs() <= 34_000)
            };
            if audio != 1 || !close("/info/duration") || !close("/info/video/duration") {
                problems.push(format!(
                    "export with cuts: {audio} audio tracks, durations {:?} and {:?}, expected \
                     {} us",
                    probed.pointer("/info/duration"),
                    probed.pointer("/info/video/duration"),
                    expected.0
                ));
            }
        }
        Err(error) => problems.push(format!("export with cuts: {error:#}")),
    }

    Ok(Metric {
        id: "S2-app-fluxo".into(),
        description: "steps of analyse, cut, undo, redo, export and reopen done by the built app"
            .into(),
        value: done as f64,
        unit: format!("of {}", FLOW_STEPS.len()),
        target: format!("= {}", FLOW_STEPS.len()),
        pass: done == FLOW_STEPS.len() && problems.is_empty(),
        note: Some(if problems.is_empty() {
            format!(
                "{}; from the outside: {} accepted cuts in the project, export of {:.3} s",
                own.iter()
                    .map(|step| format!("{}: {}", step.name, step.detail))
                    .collect::<Vec<_>>()
                    .join("; "),
                cuts.len(),
                expected.0 as f64 / 1e6
            )
        } else {
            problems.join("; ")
        }),
    })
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
}

/// S2-A7, second half: frames per second of the timeline while it is zoomed
/// and scrolled on every frame, on a simulated project of two hours.
/// Measured by Playwright in Edge (the engine of WebView2) on the web build.
fn timeline_fps(root: &Path, work: &Path) -> Result<Metric> {
    let report = work.join("timeline-fps.json");
    let log = fs::File::create(root.join("logs/accept-playwright-timeline.log"))?;
    let status = crate::util::shim("pnpm")
        .args(["-C", "apps/desktop", "exec", "playwright", "test"])
        .arg("e2e/timeline-fps.spec.ts")
        .env("PARECEREDIT_TIMELINE_REPORT", &report)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .status()
        .context("failed to start pnpm")?;
    let text = fs::read_to_string(&report).with_context(|| {
        format!(
            "the browser test wrote no report (exit {status}): see \
             logs/accept-playwright-timeline.log"
        )
    })?;
    let report: TimelineReport = serde_json::from_str(&text)?;
    Ok(Metric {
        id: "S2-A7-timeline".into(),
        description: "frames per second of the timeline on a project of 2 h".into(),
        value: report.fps,
        unit: "fps".into(),
        target: ">= 55 (60 Hz display)".into(),
        pass: status.success() && report.fps >= 55.0 && report.picture_changed,
        note: Some(format!(
            "{} frames; 95% within {:.1} ms, worst {:.1} ms, {} over 25 ms; 3000 cuts; zoom \
             and scroll on every frame; Edge with simulated IPC",
            report.frames, report.p95_ms, report.worst_ms, report.slow_frames
        )),
    })
}

pub fn measure(root: &Path) -> Result<Vec<Metric>> {
    let work = root.join("target/accept/sprint02");
    if work.exists() {
        fs::remove_dir_all(&work)?;
    }
    fs::create_dir_all(&work)?;
    fs::create_dir_all(root.join("logs"))?;
    let fixtures = root.join("tests/fixtures");
    let known = known(&fixtures)?;
    let ae = build_cli(root)?;

    // One project with the clean fixture, processed in each intensity with
    // one cache: the first run analyses, the others must find everything.
    let project = work.join("aceite.autoedit");
    let cache = work.join("cache");
    run_ae(
        &ae,
        &[
            OsString::from("import"),
            project.clone().into(),
            fixtures.join("fala-base.mp4").into(),
        ],
    )?;
    let mut runs = Vec::new();
    for (intensity, name) in INTENSITIES {
        let export = (intensity == Intensity::Dynamic).then(|| work.join("exportado"));
        let processed = process(&ae, &project, &cache, name, export.as_deref())?;
        runs.push(compare(&known, intensity, name, processed));
    }

    let mut metrics = cut_metrics(&runs);
    metrics.push(cache_metric(&runs));
    let dynamic = runs.last().context("no intensity was run")?;
    metrics.extend(export_metrics(dynamic)?);
    metrics.push(analysis_time(&ae, root, &work)?);

    crate::sprint00::build_app(root)?;
    let data = crate::sprint00::fresh_app_data(&work)?;
    let real = crate::sprint00::RealData::snapshot();
    metrics.push(app_flow(&ae, root, &data, &fixtures, &work)?);
    metrics.push(crate::sprint00::data_folder_metric(
        "S2-INV-dados",
        &data,
        &real,
    ));
    metrics.push(timeline_fps(root, &work)?);
    Ok(metrics)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_near_a_join_is_found_and_one_far_away_is_not() {
        let mut samples = vec![0i16; 48_000];
        // A full-scale jump 10 ms after the join at half a second.
        samples[24_480] = 20_000;
        assert!(worst_step_near(&samples, &[24_000], 2400) > 0.5);
        assert_eq!(worst_step_near(&samples, &[10_000], 2400), 0.0);
        assert_eq!(worst_step_near(&samples, &[], 2400), 0.0);
        // Joins at the very ends do not read outside the samples.
        assert_eq!(worst_step_near(&samples, &[0, 47_999, 90_000], 2400), 0.0);
    }

    #[test]
    fn steps_of_this_sprint_are_told_from_the_others() {
        assert!(FLOW_STEPS.contains(&"suggest cuts"));
        assert!(!FLOW_STEPS.contains(&"create project"));
    }
}
