//! Acceptance measurements of Sprint 3 (docs/SPRINTS.md): transcription,
//! editing by the text, fillers and takes, made end to end through the `ae`
//! CLI and the built desktop app.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use ae_core::ops::{OpState, Operation, Origin, SourceRange};
use ae_core::time::Micros;
use anyhow::{bail, Context, Result};
use serde::Deserialize;
use serde_json::Value;

use crate::accept::Metric;
use crate::sprint01::{build_cli, run_ae, FlowStep};
use crate::wer::{normalize, word_error_rate};

/// The model the measurements use: the one of the profile of this machine,
/// already in `models/` since Sprint 0 (nothing is downloaded).
const MODEL: &str = "small-q5_1";
const MODEL_FILE: &str = "ggml-small-q5_1.bin";
/// Length of the long speech for S3-A7.
const LONG_SECONDS: u32 = 600;
/// Meta of the specification (section 12) for 10 min on the CPU with `small`.
const LONG_LIMIT_SECONDS: f64 = 600.0;
/// Real samples longer than this are left out: the measurement is about the
/// quality of the words, and long files would only make the run longer.
const REAL_SAMPLE_LIMIT: Micros = Micros::from_secs(300);

/// One word of the answer key.
#[derive(Debug, Clone, Deserialize)]
struct KeyWord {
    text: String,
    start_us: i64,
    end_us: i64,
    kind: String,
}

impl KeyWord {
    fn range(&self) -> SourceRange {
        SourceRange::new(Micros(self.start_us), Micros(self.end_us))
    }
}

#[derive(Debug, Clone, Deserialize)]
struct Span {
    start_us: i64,
    end_us: i64,
}

#[derive(Debug, Clone, Deserialize)]
struct Take {
    abandoned: Span,
    kept: Span,
}

#[derive(Debug, Deserialize)]
struct Transcript {
    text: String,
    words: Vec<KeyWord>,
    takes: Vec<Take>,
}

#[derive(Debug, Deserialize)]
struct Manifest {
    transcript: Transcript,
}

/// One word as `ae process --transcribe` prints it.
#[derive(Debug, Clone, Deserialize)]
struct HeardWord {
    text: String,
    start: i64,
    confidence: f32,
}

/// One line of `ae process --transcribe`.
#[derive(Debug, Deserialize)]
struct Processed {
    words: Vec<HeardWord>,
}

fn transcribe(ae: &Path, project: &Path, cache: &Path, models: &Path) -> Result<(Processed, f64)> {
    let started = Instant::now();
    let output = run_ae(
        ae,
        &[
            OsString::from("process"),
            project.into(),
            "--transcribe".into(),
            "--model".into(),
            MODEL.into(),
            "--models".into(),
            models.into(),
            "--cache".into(),
            cache.into(),
        ],
    )?;
    let seconds = started.elapsed().as_secs_f64();
    let line = output
        .lines()
        .find(|line| line.starts_with('{'))
        .context("`ae process --transcribe` printed nothing")?;
    Ok((serde_json::from_str(line)?, seconds))
}

fn import(ae: &Path, project: &Path, media: &Path) -> Result<()> {
    run_ae(
        ae,
        &[OsString::from("import"), project.into(), media.into()],
    )?;
    Ok(())
}

fn joined(words: &[HeardWord]) -> String {
    words
        .iter()
        .map(|word| word.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Pairs of positions of the same word in `reference` and `hypothesis`, as
/// many as can be paired in order (the longest common subsequence).
pub(crate) fn aligned_pairs(reference: &[String], hypothesis: &[String]) -> Vec<(usize, usize)> {
    let (rows, columns) = (reference.len(), hypothesis.len());
    // common[row][column]: pairs possible in reference[row..] and hypothesis[column..].
    let mut common = vec![vec![0usize; columns + 1]; rows + 1];
    for row in (0..rows).rev() {
        for column in (0..columns).rev() {
            common[row][column] = if reference[row] == hypothesis[column] {
                common[row + 1][column + 1] + 1
            } else {
                common[row + 1][column].max(common[row][column + 1])
            };
        }
    }
    let mut pairs = Vec::new();
    let (mut row, mut column) = (0, 0);
    while row < rows && column < columns {
        if reference[row] == hypothesis[column] {
            pairs.push((row, column));
            row += 1;
            column += 1;
        } else if common[row + 1][column] >= common[row][column + 1] {
            row += 1;
        } else {
            column += 1;
        }
    }
    pairs
}

fn median(values: &mut [i64]) -> Option<i64> {
    values.sort_unstable();
    let middle = values.len() / 2;
    match values.len() {
        0 => None,
        length if length % 2 == 1 => Some(values[middle]),
        _ => Some((values[middle - 1] + values[middle]) / 2),
    }
}

/// S3-A1 and S3-A2 on the TTS fixture.
fn word_metrics(key: &Transcript, heard: &[HeardWord], seconds: f64) -> Vec<Metric> {
    let wer = word_error_rate(&key.text, &joined(heard));
    let reference: Vec<String> = key
        .words
        .iter()
        .map(|word| normalize(&word.text).join(" "))
        .collect();
    let hypothesis: Vec<String> = heard
        .iter()
        .map(|word| normalize(&word.text).join(" "))
        .collect();
    let pairs = aligned_pairs(&reference, &hypothesis);
    let mut errors: Vec<i64> = pairs
        .iter()
        .map(|&(known, found)| (heard[found].start - key.words[known].start_us).abs() / 1000)
        .collect();
    let mut sorted = errors.clone();
    sorted.sort_unstable();
    let p90 = sorted
        .get((sorted.len() * 9 / 10).min(sorted.len().saturating_sub(1)))
        .copied()
        .unwrap_or(0);
    let middle = median(&mut errors);
    vec![
        Metric {
            id: "S3-A1".into(),
            description: "word error rate on the TTS fixture".into(),
            value: wer,
            unit: "ratio".into(),
            target: "<= 0.10".into(),
            pass: wer <= 0.10 && !heard.is_empty(),
            note: Some(format!(
                "{} words heard, {} in the answer key, model {MODEL} on the CPU, {seconds:.1} s \
                 for {:.0} s of speech",
                heard.len(),
                key.words.len(),
                key.words.last().map_or(0, |word| word.end_us) as f64 / 1e6
            )),
        },
        Metric {
            id: "S3-A2".into(),
            description: "median error of the start of a word against the answer key".into(),
            value: middle.map_or(f64::MAX, |value| value as f64),
            unit: "ms".into(),
            target: "<= 80".into(),
            pass: middle.is_some_and(|value| value <= 80)
                && pairs.len() * 10 >= key.words.len() * 9,
            note: Some(format!(
                "{} words matched of {}; 90% within {p90} ms; worst {} ms",
                pairs.len(),
                key.words.len(),
                sorted.last().copied().unwrap_or(0)
            )),
        },
    ]
}

fn module_of(operation: &Operation) -> Option<&str> {
    match &operation.origin {
        Origin::Auto { module, .. } => Some(module.as_str()),
        Origin::Manual => None,
    }
}

/// Share of `inner` that `outer` covers, 0 to 1.
fn coverage(outer: SourceRange, inner: SourceRange) -> f64 {
    let length = inner.duration().0.max(1) as f64;
    outer
        .intersection(inner)
        .map_or(0.0, |common| common.duration().0 as f64 / length)
}

/// S3-A4: the fillers inserted in the fixture against the filler cuts suggested.
fn filler_metric(key: &Transcript, operations: &[Operation]) -> Metric {
    let fillers: Vec<&KeyWord> = key
        .words
        .iter()
        .filter(|word| word.kind == "filler")
        .collect();
    let suggested: Vec<&Operation> = operations
        .iter()
        .filter(|operation| module_of(operation) == Some("fillers"))
        .collect();
    let hits =
        |operation: &Operation, word: &KeyWord| coverage(operation.range, word.range()) >= 0.5;
    let right = suggested
        .iter()
        .filter(|operation| fillers.iter().any(|word| hits(operation, word)))
        .count();
    let found = fillers
        .iter()
        .filter(|word| suggested.iter().any(|operation| hits(operation, word)))
        .count();
    let precision = if suggested.is_empty() {
        0.0
    } else {
        right as f64 / suggested.len() as f64
    };
    let recall = found as f64 / fillers.len().max(1) as f64;
    // A filler cut must not take the words around it.
    let invaded = suggested
        .iter()
        .flat_map(|operation| {
            key.words
                .iter()
                .filter(|word| word.kind == "speech")
                .filter_map(|word| operation.range.intersection(word.range()))
        })
        .map(|common| common.duration().0 / 1000)
        .max()
        .unwrap_or(0);
    let wrong: Vec<String> = suggested
        .iter()
        .filter(|operation| !fillers.iter().any(|word| hits(operation, word)))
        .map(|operation| {
            format!(
                "{:.2}-{:.2} s {}",
                operation.range.start.as_secs_f64(),
                operation.range.end.as_secs_f64(),
                operation
                    .params
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
            )
        })
        .collect();
    Metric {
        id: "S3-A4".into(),
        description: "fillers inserted in the fixture: precision and recall of the suggestions"
            .into(),
        value: precision.min(recall),
        unit: "lower of the two".into(),
        target: "precision >= 0.9 and recall >= 0.7".into(),
        pass: precision >= 0.9 && recall >= 0.7 && invaded <= 30,
        note: Some(format!(
            "precision {precision:.2} ({right} of {} suggestions), recall {recall:.2} ({found} of \
             {} fillers); the cuts take at most {invaded} ms of the words around{}; only {} \
             fillers in the fixture",
            suggested.len(),
            fillers.len(),
            if wrong.is_empty() {
                String::new()
            } else {
                format!("; not fillers: {}", wrong.join(", "))
            },
            fillers.len()
        )),
    }
}

/// S3-A5: the abandoned take is cut and the last one kept.
fn take_metric(key: &Transcript, operations: &[Operation]) -> Metric {
    let suggested: Vec<&Operation> = operations
        .iter()
        .filter(|operation| module_of(operation) == Some("takes"))
        .collect();
    let mut kept_takes = 0;
    let mut notes = Vec::new();
    for take in &key.takes {
        let abandoned: Vec<&KeyWord> = key
            .words
            .iter()
            .filter(|word| {
                word.start_us >= take.abandoned.start_us && word.end_us <= take.abandoned.end_us
            })
            .collect();
        let kept = SourceRange::new(Micros(take.kept.start_us), Micros(take.kept.end_us));
        let good = suggested.iter().find(|operation| {
            abandoned
                .iter()
                .all(|word| coverage(operation.range, word.range()) >= 0.9)
                && operation
                    .range
                    .intersection(kept)
                    .is_none_or(|common| common.duration().0 <= 30_000)
        });
        match good {
            Some(operation) => {
                kept_takes += 1;
                notes.push(format!(
                    "cut {:.2}-{:.2} s over the take of {:.2}-{:.2} s, the take of {:.2} s kept",
                    operation.range.start.as_secs_f64(),
                    operation.range.end.as_secs_f64(),
                    take.abandoned.start_us as f64 / 1e6,
                    take.abandoned.end_us as f64 / 1e6,
                    take.kept.start_us as f64 / 1e6
                ));
            }
            None => notes.push(format!(
                "no suggestion cuts the take of {:.2}-{:.2} s and keeps the next",
                take.abandoned.start_us as f64 / 1e6,
                take.abandoned.end_us as f64 / 1e6
            )),
        }
    }
    let extra = suggested.len().saturating_sub(kept_takes);
    Metric {
        id: "S3-A5".into(),
        description: "repeated takes of the fixture where the last one is kept".into(),
        value: kept_takes as f64,
        unit: format!("of {}", key.takes.len()),
        target: format!("= {}, and no other take suggested", key.takes.len()),
        pass: kept_takes == key.takes.len() && extra == 0,
        note: Some(format!(
            "{}; {extra} other take suggestions",
            notes.join("; ")
        )),
    }
}

/// S3-A7: transcription of 10 minutes of speech, from an empty cache.
fn long_metric(ae: &Path, fixtures: &Path, work: &Path, models: &Path) -> Result<Metric> {
    let long = work.join("fala-dez-minutos.mp4");
    let status = std::process::Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-v",
            "error",
            "-nostdin",
            "-y",
            "-stream_loop",
            "-1",
            "-i",
        ])
        .arg(fixtures.join("fala-base.mp4"))
        .args(["-t", &LONG_SECONDS.to_string(), "-c", "copy"])
        .arg(&long)
        .status()
        .context("failed to start ffmpeg")?;
    if !status.success() {
        bail!("could not make the 10 minute speech file");
    }
    let project = work.join("dez-minutos.autoedit");
    import(ae, &project, &long)?;
    let (processed, seconds) = transcribe(ae, &project, &work.join("cache-dez-minutos"), models)?;
    let minutes = f64::from(LONG_SECONDS) / 60.0;
    Ok(Metric {
        id: "S3-A7".into(),
        description: "transcription of 10 min of speech, analyses included, from an empty cache"
            .into(),
        value: seconds,
        unit: "s".into(),
        target: format!("<= {LONG_LIMIT_SECONDS} (CPU profile, model small)"),
        pass: seconds <= LONG_LIMIT_SECONDS && processed.words.len() > 1000,
        note: Some(format!(
            "{} words, {:.0} per minute; {:.2}x real time on the CPU ({}); \
             the fixture repeated",
            processed.words.len(),
            processed.words.len() as f64 / minutes,
            f64::from(LONG_SECONDS) / seconds,
            processor_name()
        )),
    })
}

/// The name of the processor that ran the measurement, from the registry:
/// the time of S3-A7 only means something next to it.
fn processor_name() -> String {
    std::process::Command::new("reg")
        .args([
            "query",
            r"HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0",
            "/v",
            "ProcessorNameString",
        ])
        .output()
        .ok()
        .and_then(|output| {
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .find_map(|line| {
                    line.split_once("REG_SZ")
                        .map(|(_, name)| name.trim().to_owned())
                })
        })
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "processor not identified".into())
}

/// The voice track found by listening: a copy of the fixture of two tracks
/// with the speech moved to the second one.
fn voice_track_metric(ae: &Path, fixtures: &Path, work: &Path) -> Result<Metric> {
    let swapped = work.join("voz na segunda faixa.mp4");
    let status = std::process::Command::new("ffmpeg")
        .args(["-hide_banner", "-v", "error", "-nostdin", "-y", "-i"])
        .arg(fixtures.join("fala-duas-faixas.mp4"))
        .args([
            "-map", "0:v", "-map", "0:a:1", "-map", "0:a:0", "-c", "copy",
        ])
        .arg(&swapped)
        .status()
        .context("failed to start ffmpeg")?;
    if !status.success() {
        bail!("could not make the file with the voice on the second track");
    }
    let project = work.join("faixa de voz.autoedit");
    import(ae, &project, &swapped)?;
    let processed = run_ae(
        ae,
        &[
            OsString::from("process"),
            project.clone().into(),
            "--cuts".into(),
            "balanced".into(),
            "--cache".into(),
            work.join("cache-faixa").into(),
        ],
    )?;
    let listed = run_ae(ae, &[OsString::from("list"), project.into()])?;
    let asset: Value = serde_json::from_str(
        listed
            .lines()
            .find(|line| line.starts_with('{'))
            .context("`ae list` printed nothing")?,
    )?;
    let track = asset.get("voice_track").and_then(Value::as_u64);
    let choice = asset.get("voice_choice").and_then(Value::as_str);
    let cuts = processed
        .lines()
        .find(|line| line.starts_with('{'))
        .and_then(|line| serde_json::from_str::<Value>(line).ok())
        .and_then(|line| line.get("cuts").and_then(Value::as_u64))
        .unwrap_or(0);
    Ok(Metric {
        id: "S3-faixa-voz".into(),
        description: "voice track chosen by the speech found, with the voice on the second track"
            .into(),
        value: track.map_or(-1.0, |track| track as f64 + 1.0),
        unit: "track".into(),
        target: "= 2".into(),
        pass: track == Some(1) && choice == Some("detected") && cuts > 0,
        note: Some(format!(
            "track {} of 2 recorded as {}; {cuts} cuts found in its speech (the other track is a 220 Hz tone)",
            track.map_or(0, |track| track + 1),
            choice.unwrap_or("nothing")
        )),
    })
}

/// Paths of real recordings to transcribe, one per line, in a file that is
/// not versioned (docs/DECISOES.md, "Vídeos reais").
fn real_samples(root: &Path) -> Vec<PathBuf> {
    fs::read_to_string(root.join("config-local/amostras-reais.txt"))
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(PathBuf::from)
        .collect()
}

/// Informative: the user's own recordings. There is no answer key for them,
/// so no error rate: speed, words per minute and the share of words the
/// model was unsure of.
fn real_metric(ae: &Path, root: &Path, work: &Path, models: &Path) -> Result<Metric> {
    let samples = real_samples(root);
    let mut notes = Vec::new();
    let mut unsure_total = (0usize, 0usize);
    for (index, sample) in samples.iter().enumerate() {
        // The user's file names stay out of the report: they may name people.
        let name = format!("sample {}", index + 1);
        let probed: Value = match run_ae(ae, &[OsString::from("probe"), sample.into()]) {
            Ok(line) => serde_json::from_str(line.trim())?,
            Err(error) => {
                notes.push(format!("{name}: {error:#}"));
                continue;
            }
        };
        let duration = Micros(
            probed
                .pointer("/info/duration")
                .and_then(Value::as_i64)
                .unwrap_or(0),
        );
        if duration > REAL_SAMPLE_LIMIT || duration == Micros::ZERO {
            notes.push(format!(
                "{name}: left out ({:.0} s)",
                duration.as_secs_f64()
            ));
            continue;
        }
        let project = work.join(format!("real-{index}.autoedit"));
        import(ae, &project, sample)?;
        match transcribe(ae, &project, &work.join("cache-reais"), models) {
            Ok((processed, seconds)) => {
                let unsure = processed
                    .words
                    .iter()
                    .filter(|word| word.confidence < 0.6)
                    .count();
                unsure_total.0 += unsure;
                unsure_total.1 += processed.words.len();
                notes.push(format!(
                    "{name}: {:.0} s, {} words ({:.0} per minute), {:.1}x real time, {:.0}% \
                     unsure",
                    duration.as_secs_f64(),
                    processed.words.len(),
                    processed.words.len() as f64 / duration.as_secs_f64() * 60.0,
                    duration.as_secs_f64() / seconds,
                    unsure as f64 * 100.0 / processed.words.len().max(1) as f64
                ));
            }
            Err(error) => notes.push(format!("{name}: {error:#}")),
        }
    }
    let share = unsure_total.0 as f64 / unsure_total.1.max(1) as f64;
    Ok(Metric {
        id: "S3-INFO-reais".into(),
        description: "the user's own recordings: words the model was unsure of".into(),
        value: share,
        unit: "ratio".into(),
        target: "informative: no answer key, so no error rate (docs/adr/0013)".into(),
        pass: true,
        note: Some(if notes.is_empty() {
            "no real recordings listed in config-local/amostras-reais.txt".into()
        } else {
            notes.join("; ")
        }),
    })
}

/// Steps of the flow probe of the app (`flowProbe.ts`) that belong to this sprint.
const FLOW_STEPS: [&str; 6] = [
    "import a model",
    "transcribe",
    "delete words",
    "correct and replace",
    "fillers and takes",
    "export without the words",
];

/// One word as `ae transcript` prints it.
#[derive(Debug, Deserialize)]
struct StoredWord {
    /// What the model heard, before any correction.
    heard: String,
    removed: bool,
}

/// One line of `ae transcript`.
#[derive(Debug, Deserialize)]
struct StoredTranscript {
    words: Vec<StoredWord>,
}

/// The sprint in the real app: a model imported from a file, the fixture
/// transcribed, words deleted by the text, a word corrected and replaced,
/// the fillers and takes suggested, and the result exported. The export is
/// transcribed again from the outside: what is left must read as the text.
fn app_flow(
    ae: &Path,
    root: &Path,
    data: &Path,
    fixtures: &Path,
    work: &Path,
    models: &Path,
) -> Result<Vec<Metric>> {
    let media = fixtures.join("ação e vídeos/fala base.mp4");
    let dir = work.join("sonda ação");
    if dir.exists() {
        fs::remove_dir_all(&dir)?;
    }
    fs::create_dir_all(&dir)?;
    let model = models.join(MODEL_FILE);
    let report = crate::sprint00::run_probe_with(
        root,
        data,
        &work.join("fluxo-app.json"),
        &[
            ("PARECEREDIT_PROBE_FLOW", media.as_os_str()),
            ("PARECEREDIT_PROBE_MODEL", model.as_os_str()),
        ],
    )?;
    let steps: Vec<FlowStep> = serde_json::from_str(&report)?;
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

    // S3-A3: the export, transcribed again, reads as the text that was left,
    // read from the project file once the app is gone.
    let exported = dir.join("exportado do texto.mp4");
    let stored = run_ae(
        ae,
        &[
            OsString::from("transcript"),
            dir.join("segundo projeto.autoedit").into(),
        ],
    )
    .ok()
    .and_then(|listed| {
        listed
            .lines()
            .find(|line| line.starts_with('{'))
            .map(str::to_owned)
    })
    .and_then(|line| serde_json::from_str::<StoredTranscript>(&line).ok());
    let text_metric = match stored.filter(|_| exported.is_file()) {
        Some(stored) => {
            let expected: Vec<&str> = stored
                .words
                .iter()
                .filter(|word| !word.removed)
                .map(|word| word.heard.as_str())
                .collect();
            let project = work.join("reexportado.autoedit");
            import(ae, &project, &exported)?;
            let (processed, _) = transcribe(ae, &project, &work.join("cache-reexportado"), models)?;
            let wer = word_error_rate(&expected.join(" "), &joined(&processed.words));
            Metric {
                id: "S3-A3".into(),
                description: "the export after deleting words, transcribed again, against the \
                              text that was left"
                    .into(),
                value: wer,
                unit: "ratio".into(),
                target: "<= 0.10, and the cuts are the deleted words".into(),
                pass: wer <= 0.10
                    && own
                        .iter()
                        .any(|step| step.name == "delete words" && step.ok),
                note: Some(format!(
                    "{} words heard in the export; {}",
                    processed.words.len(),
                    own.iter()
                        .find(|step| step.name == "delete words")
                        .map_or("the probe did not delete words", |step| step
                            .detail
                            .as_str())
                )),
            }
        }
        None => {
            problems.push(
                "no export without the deleted words, or no transcript in the project".into(),
            );
            Metric {
                id: "S3-A3".into(),
                description: "the export after deleting words, transcribed again".into(),
                value: 1.0,
                unit: "ratio".into(),
                target: "<= 0.10".into(),
                pass: false,
                note: Some("no export to transcribe".into()),
            }
        }
    };

    let flow = Metric {
        id: "S3-app-fluxo".into(),
        description: "steps of model import, transcription and editing by the text done by \
                      the built app"
            .into(),
        value: done as f64,
        unit: format!("of {}", FLOW_STEPS.len()),
        target: format!("= {}", FLOW_STEPS.len()),
        pass: done == FLOW_STEPS.len() && problems.is_empty(),
        note: Some(if problems.is_empty() {
            own.iter()
                .map(|step| format!("{}: {}", step.name, step.detail))
                .collect::<Vec<_>>()
                .join("; ")
        } else {
            problems.join("; ")
        }),
    };
    Ok(vec![flow, text_metric])
}

pub fn measure(root: &Path) -> Result<Vec<Metric>> {
    let work = root.join("target/accept/sprint03");
    if work.exists() {
        fs::remove_dir_all(&work)?;
    }
    fs::create_dir_all(&work)?;
    let fixtures = root.join("tests/fixtures");
    let manifest: Manifest = serde_json::from_str(
        &fs::read_to_string(fixtures.join("manifest.json"))
            .context("tests/fixtures/manifest.json is missing: run `cargo xtask fixtures`")?,
    )?;
    let key = manifest.transcript;
    let models = root.join("models");
    if !models.join(MODEL_FILE).is_file() {
        bail!(
            "{} is missing: see crates/ae-transcribe/models.json",
            models.join(MODEL_FILE).display()
        );
    }
    let ae = build_cli(root)?;

    // The clean fixture, transcribed by the CLI.
    let project = work.join("aceite.autoedit");
    import(&ae, &project, &fixtures.join("fala-base.mp4"))?;
    let (processed, seconds) = transcribe(&ae, &project, &work.join("cache"), &models)?;
    let mut metrics = word_metrics(&key, &processed.words, seconds);
    let listed = run_ae(&ae, &[OsString::from("operations"), project.into()])?;
    let operations: Vec<Operation> = listed
        .lines()
        .filter(|line| line.starts_with('{'))
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()?;
    let suggestions: Vec<Operation> = operations
        .into_iter()
        .filter(|operation| operation.state == OpState::Suggested)
        .collect();
    metrics.push(filler_metric(&key, &suggestions));
    metrics.push(take_metric(&key, &suggestions));
    metrics.push(voice_track_metric(&ae, &fixtures, &work)?);
    metrics.push(long_metric(&ae, &fixtures, &work, &models)?);
    metrics.push(real_metric(&ae, root, &work, &models)?);

    crate::sprint00::build_app(root)?;
    let data = crate::sprint00::fresh_app_data(&work)?;
    let real = crate::sprint00::RealData::snapshot();
    metrics.extend(app_flow(&ae, root, &data, &fixtures, &work, &models)?);
    metrics.push(crate::sprint00::data_folder_metric(
        "S3-INV-dados",
        &data,
        &real,
    ));
    Ok(metrics)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn equal_words_are_paired_along_the_alignment() {
        let reference = words("olá pessoal sejam bem-vindos ao canal");
        // One word missing, one changed, one added.
        let hypothesis = words("olá sejam bem vindos ao canal hoje");
        assert_eq!(
            aligned_pairs(&reference, &hypothesis),
            [(0, 0), (2, 1), (4, 4), (5, 5)]
        );
        assert!(aligned_pairs(&reference, &[]).is_empty());
        assert_eq!(aligned_pairs(&reference, &reference).len(), reference.len());
    }

    #[test]
    fn the_median_of_an_even_count_is_the_mean_of_the_middle_two() {
        assert_eq!(median(&mut [30, 10, 20]), Some(20));
        assert_eq!(median(&mut [40, 10, 20, 30]), Some(25));
        assert_eq!(median(&mut []), None);
    }

    #[test]
    fn steps_of_this_sprint_are_told_from_the_others() {
        assert!(FLOW_STEPS.contains(&"transcribe"));
        assert!(!FLOW_STEPS.contains(&"suggest cuts"));
    }

    fn key_word(text: &str, start: i64, end: i64, kind: &str) -> KeyWord {
        KeyWord {
            text: text.into(),
            start_us: start * 1000,
            end_us: end * 1000,
            kind: kind.into(),
        }
    }

    fn cut(start: i64, end: i64, module: &str) -> Operation {
        Operation {
            id: ae_core::ops::OpId(1),
            kind: ae_core::ops::OpKind::Cut,
            anchor: ae_core::ops::Anchor::Source {
                asset_id: ae_core::project::AssetId(1),
                at: Micros(start * 1000),
            },
            range: SourceRange::new(Micros(start * 1000), Micros(end * 1000)),
            params: Value::Null,
            origin: Origin::Auto {
                run_id: 1,
                module: module.into(),
            },
            state: OpState::Suggested,
            pinned: false,
            confidence: None,
            revision: 1,
        }
    }

    #[test]
    fn fillers_are_scored_by_what_they_cover() {
        let key = Transcript {
            text: String::new(),
            words: vec![
                key_word("silencioso", 15_000, 16_200, "speech"),
                key_word("é", 16_500, 16_700, "filler"),
                key_word("A", 17_000, 17_100, "speech"),
                key_word("tipo", 28_700, 29_300, "filler"),
            ],
            takes: Vec::new(),
        };
        let found = filler_metric(
            &key,
            &[
                cut(16_480, 16_990, "fillers"),
                cut(28_700, 29_500, "fillers"),
            ],
        );
        assert!(found.pass, "{:?}", found.note);
        // A suggestion over a word that is not a filler costs precision.
        let wrong = filler_metric(
            &key,
            &[
                cut(16_480, 16_990, "fillers"),
                cut(28_700, 29_500, "fillers"),
                cut(15_000, 16_200, "fillers"),
            ],
        );
        assert!(!wrong.pass);
        // Cuts of other modules do not count.
        let none = filler_metric(&key, &[cut(16_480, 16_990, "cuts")]);
        assert_eq!(none.value, 0.0);
    }
}
