//! Acceptance measurements of Sprint 6 (stability and distribution of v1).
//! The rules were written down before the first measurement: ADR 0016.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use serde::Deserialize;

use crate::accept::Metric;
use crate::memory::MeasuredJob;
use crate::sprint01::build_cli;

/// The model of the CPU time goal of Sprint 3 (ADR 0016, item 3).
const MODEL: &str = "small-q5_1";
const MODEL_FILE: &str = "ggml-small-q5_1.bin";
/// Two hours, in seconds.
const LONG_SECONDS: f64 = 7200.0;
/// 1.5 GB (ADR 0016, item 6).
const MEMORY_LIMIT: u64 = 1536 << 20;

/// `fala-base.mp4` repeated with the concat demuxer until it lasts more than
/// two hours (ADR 0016, item 4), kept between runs.
fn two_hour_file(root: &Path, dir: &Path) -> Result<(PathBuf, f64)> {
    let long = dir.join("fala-duas-horas.mp4");
    if long.is_file() {
        let seconds = duration_seconds(&long)?;
        if seconds >= LONG_SECONDS {
            return Ok((long, seconds));
        }
    }
    let base = root.join("tests/fixtures/fala-base.mp4");
    let piece = duration_seconds(&base)?;
    let copies = (LONG_SECONDS / piece).ceil() as usize + 1;
    let line = format!(
        "file '{}'\n",
        base.to_string_lossy()
            .replace('\\', "/")
            .replace('\'', "'\\''")
    );
    let list = dir.join("duas-horas.txt");
    fs::write(&list, line.repeat(copies))?;
    let partial = dir.join("fala-duas-horas.parcial.mp4");
    let status = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-v",
            "error",
            "-nostdin",
            "-y",
            "-f",
            "concat",
            "-safe",
            "0",
            "-i",
        ])
        .arg(&list)
        .args(["-c", "copy", "-movflags", "+faststart", "-f", "mp4"])
        .arg(&partial)
        .stdin(Stdio::null())
        .status()
        .context("failed to start ffmpeg")?;
    if !status.success() {
        bail!("could not make the two hour speech file");
    }
    fs::rename(&partial, &long)?;
    let seconds = duration_seconds(&long)?;
    if seconds < LONG_SECONDS {
        bail!("the two hour file lasts only {seconds:.0} s");
    }
    Ok((long, seconds))
}

fn duration_seconds(path: &Path) -> Result<f64> {
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .context("failed to run ffprobe")?;
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .with_context(|| format!("no duration for {}", path.display()))
}

#[derive(Deserialize)]
struct Processed {
    words: Vec<serde::de::IgnoredAny>,
    cuts: usize,
    source_duration_us: i64,
}

/// One step of the measured run: `ae <args>` in the job, its output to
/// files in `dir`.
fn step(
    job: &MeasuredJob,
    ae: &Path,
    dir: &Path,
    name: &str,
    args: &[OsString],
) -> Result<(String, crate::memory::Peaks, f64)> {
    let stdout = dir.join(format!("{name}.out.txt"));
    let stderr = dir.join(format!("{name}.err.txt"));
    let started = Instant::now();
    let (status, peaks) = job.run(
        Command::new(ae)
            .args(args)
            .stdin(Stdio::null())
            .stdout(fs::File::create(&stdout)?)
            .stderr(fs::File::create(&stderr)?),
    )?;
    let seconds = started.elapsed().as_secs_f64();
    if !status.success() {
        bail!(
            "`ae {name}` failed: {}",
            fs::read_to_string(&stderr).unwrap_or_default().trim()
        );
    }
    Ok((fs::read_to_string(&stdout)?, peaks, seconds))
}

fn mib(bytes: u64) -> f64 {
    bytes as f64 / f64::from(1u32 << 20)
}

/// S6-A1: import, analyse and transcribe two hours, measured by the rule of
/// ADR 0016 items 1 to 6.
fn memory_metric(ae: &Path, root: &Path, work: &Path) -> Result<Metric> {
    let cached = root.join("target/accept/sprint06-cache");
    fs::create_dir_all(&cached)?;
    let (long, seconds) = two_hour_file(root, &cached)?;
    let models = root.join("models");
    let model_bytes = fs::metadata(models.join(MODEL_FILE))
        .with_context(|| format!("{MODEL_FILE} is not in models/"))?
        .len();
    let dir = work.join("memoria");
    fs::create_dir_all(&dir)?;
    let project = dir.join("duas-horas.autoedit");

    let job = MeasuredJob::new()?;
    let (_, import_peaks, import_seconds) = step(
        &job,
        ae,
        &dir,
        "import",
        &["import".into(), project.clone().into(), long.clone().into()],
    )?;
    let (output, peaks, process_seconds) = step(
        &job,
        ae,
        &dir,
        "process",
        &[
            "process".into(),
            project.into(),
            "--cuts".into(),
            "balanced".into(),
            "--transcribe".into(),
            "--model".into(),
            MODEL.into(),
            "--models".into(),
            models.into(),
            "--cache".into(),
            dir.join("cache").into(),
        ],
    )?;
    // Kept before anything else can fail: the run takes about 25 minutes.
    fs::write(
        dir.join("picos.txt"),
        format!("import {import_peaks:?}\nprocess {peaks:?}\n"),
    )?;
    let line = output
        .lines()
        .find(|line| line.starts_with('{'))
        .context("`ae process` printed nothing")?;
    let processed: Processed = serde_json::from_str(line)?;
    let value = peaks.job_committed.saturating_sub(model_bytes);
    let covered = processed.source_duration_us as f64 / 1e6;
    Ok(Metric {
        id: "S6-A1".into(),
        description: "peak committed memory of importing, analysing and transcribing 2 h, \
                      the CLI and every process it started, without the model"
            .into(),
        value: mib(value),
        unit: "MiB".into(),
        target: format!("<= {} (1.5 GB)", MEMORY_LIMIT >> 20),
        pass: value <= MEMORY_LIMIT && processed.words.len() > 10_000 && covered >= LONG_SECONDS,
        note: Some(format!(
            "rule of ADR 0016 items 1 to 6; {seconds:.0} s of fala-base.mp4 repeated; \
             job peak {:.0} MiB less the model {:.0} MiB; largest single process {:.0} MiB; \
             working set peak of ae: import {:.0} MiB, process {:.0} MiB; \
             import {import_seconds:.0} s, analyses and transcription {process_seconds:.0} s \
             on the CPU, model {MODEL}; {} words, {} cuts",
            mib(peaks.job_committed),
            mib(model_bytes),
            mib(peaks.process_committed),
            mib(import_peaks.command_working_set),
            mib(peaks.command_working_set),
            processed.words.len(),
            processed.cuts,
        )),
    })
}

/// Kills of the app the criterion asks for (S6-A2).
const KILLS: usize = 20;
/// Seed of the whole run: the seed of each launch and each kill instant come
/// from it, so a failing kill can be run again (ADR 0016, item 8).
const CRASH_SEED: u64 = 0x5EED_0006;
/// How long a launch may take to start editing: the first one analyses.
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(240);

/// splitmix64: small, and the same everywhere.
struct Seeded(u64);

impl Seeded {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        value ^ (value >> 31)
    }
}

/// A line of the journal of the crash probe (`stressProbe.ts`).
#[derive(Debug, Deserialize)]
struct JournalLine {
    kind: String,
    launch: u32,
    #[serde(default)]
    step: Option<u32>,
    #[serde(default)]
    revision: Option<u64>,
    #[serde(default)]
    fingerprint: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

/// The lines of the journal that can be read. A line cut by the kill is
/// left out: it was being written after its command returned, so the
/// command before it is still the last one confirmed on the disk.
fn journal_lines(path: &Path) -> Vec<JournalLine> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct StressConfig<'a> {
    media_path: &'a str,
    project_path: &'a str,
    seed: u32,
    launch: u32,
}

/// S6-A2: the app killed while it edits, 20 times, and the project checked
/// on each reopening (rule of ADR 0016, items 7 to 9).
fn crash_metric(root: &Path, work: &Path, data: &Path) -> Result<Metric> {
    // The folder has an accent and a space on purpose (CLAUDE.md section 6).
    let dir = work.join("queda ação");
    fs::create_dir_all(&dir)?;
    let journal = dir.join("diário.jsonl");
    let config_file = dir.join("sonda.json");
    let project = dir.join("projeto da queda.autoedit");
    let media = root.join("tests/fixtures/ação e vídeos/fala base.mp4");
    let media_text = media.to_string_lossy().into_owned();
    let project_text = project.to_string_lossy().into_owned();
    let mut seeded = Seeded(CRASH_SEED);
    let mut kills = Vec::new();
    let mut integrity = Vec::new();
    for launch in 0..=KILLS as u32 {
        let seed = seeded.next() as u32;
        let delay = Duration::from_millis(300 + seeded.next() % 2700);
        fs::write(
            &config_file,
            serde_json::to_string(&StressConfig {
                media_path: &media_text,
                project_path: &project_text,
                seed,
                launch,
            })?,
        )?;
        let job = MeasuredJob::new()?;
        let mut command = crate::sprint00::app_command(root, data)?;
        command
            .env("PARECEREDIT_PROBE_REPORT", &journal)
            .env("PARECEREDIT_PROBE_STRESS", &config_file);
        let mut app = job.spawn(&mut command)?;
        // Edits start after the checks of the reopening: wait for the first
        // step of this launch, then for the instant drawn for it.
        let started = Instant::now();
        loop {
            let lines = journal_lines(&journal);
            let mine = lines.iter().filter(|line| line.launch == launch);
            if let Some(error) = mine.clone().find_map(|line| line.error.clone()) {
                let _ = app.kill();
                bail!("launch {launch} (seed {seed}): {error}");
            }
            if mine.clone().any(|line| line.step.is_some()) {
                break;
            }
            if let Some(status) = app.try_wait()? {
                bail!("launch {launch} (seed {seed}): the app closed by itself ({status})");
            }
            if started.elapsed() > LAUNCH_TIMEOUT {
                let _ = app.kill();
                bail!(
                    "launch {launch} (seed {seed}): no edit after {} s",
                    LAUNCH_TIMEOUT.as_secs()
                );
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        std::thread::sleep(delay);
        // TerminateProcess: no chance to close anything, as in a crash.
        app.kill().context("failed to kill the app")?;
        app.wait()?;
        // The webview processes go with the job.
        drop(job);
        let store = ae_store::ProjectStore::open(&project).with_context(|| {
            format!("launch {launch}: the project does not open after the kill")
        })?;
        integrity.push(store.integrity_check()?);
        drop(store);
        kills.push((launch, seed, delay));
    }

    // Each kill against the next launch: the state it found is the last one
    // the killed launch confirmed, or one command later (the command in
    // flight when the app died).
    let lines = journal_lines(&journal);
    let mut kept = 0;
    let mut details = Vec::new();
    for &(launch, seed, delay) in kills.iter().take(KILLS) {
        let last = lines
            .iter()
            .rev()
            .find(|line| line.launch == launch && line.revision.is_some())
            .with_context(|| format!("launch {launch} confirmed nothing"))?;
        let opened = lines
            .iter()
            .find(|line| line.launch == launch + 1 && line.kind == "open")
            .with_context(|| format!("launch {} did not open the project", launch + 1))?;
        let (confirmed, found) = (last.revision.unwrap_or(0), opened.revision.unwrap_or(0));
        let checks = integrity[launch as usize] == "ok";
        let same = found == confirmed && opened.fingerprint == last.fingerprint;
        let in_flight = found == confirmed + 1;
        let commands = lines
            .iter()
            .filter(|line| line.launch == launch && line.step.is_some())
            .count();
        if checks && (same || in_flight) {
            kept += 1;
        }
        details.push(format!(
            "kill {} (seed {seed}, {} ms into the edits, {commands} commands): confirmed revision \
             {confirmed}, reopened {found}{}, integrity {}",
            launch + 1,
            delay.as_millis(),
            if same {
                " with the same operations"
            } else if in_flight {
                " (the command in flight)"
            } else {
                " LOST"
            },
            integrity[launch as usize]
        ));
    }
    let undo_checks = lines
        .iter()
        .filter(|line| line.kind == "redo" && line.step.is_none())
        .count();
    Ok(Metric {
        id: "S6-A2".into(),
        description: "reopenings with the project whole and every confirmed command, after the \
                      app was killed while editing"
            .into(),
        value: kept as f64,
        unit: format!("of {KILLS}"),
        target: format!("= {KILLS}"),
        pass: kept == KILLS,
        note: Some(format!(
            "rule of ADR 0016 items 7 to 9, seed {CRASH_SEED:#x}; undo and redo checked on {undo_checks} \
             reopenings; {}",
            details.join("; ")
        )),
    })
}

pub fn measure(root: &Path) -> Result<Vec<Metric>> {
    let work = root.join("target/accept/sprint06");
    if work.exists() {
        fs::remove_dir_all(&work)?;
    }
    fs::create_dir_all(&work)?;
    crate::sprint00::build_app(root)?;
    let data = crate::sprint00::fresh_app_data(&work)?;
    let real = crate::sprint00::RealData::snapshot();
    let mut metrics = vec![crash_metric(root, &work, &data)?];
    metrics.push(crate::sprint00::data_folder_metric(
        "S6-INV-dados",
        &data,
        &real,
    ));
    let ae = build_cli(root)?;
    metrics.push(memory_metric(&ae, root, &work)?);
    Ok(metrics)
}
