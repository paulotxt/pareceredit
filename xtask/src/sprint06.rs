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

pub(crate) fn duration_seconds(path: &Path) -> Result<f64> {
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

/// Size in bytes of every file under `dir`, searched recursively.
fn folder_bytes(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| {
            let path = entry.path();
            if path.is_dir() {
                folder_bytes(&path)
            } else {
                entry.metadata().map_or(0, |metadata| metadata.len())
            }
        })
        .sum()
}

/// End to end through the CLI (S6-T02, rule of ADR 0016 item 18): the
/// editing proxy, then cuts, transcription, subtitles, the voice chain and a
/// validated export with subtitle files. `imported` says the project already
/// holds the media (the 2 h one, after S6-A1), which is then not transcribed
/// again.
/// One file taken end to end.
struct EndToEnd<'a> {
    id: &'a str,
    media: &'a Path,
    dir: &'a Path,
    project: &'a Path,
    cache: &'a Path,
    imported: bool,
}

fn end_to_end(ae: &Path, root: &Path, case: &EndToEnd<'_>) -> Result<Metric> {
    let EndToEnd {
        id,
        media,
        dir,
        project,
        cache,
        imported,
    } = *case;
    fs::create_dir_all(dir)?;
    let job = MeasuredJob::new()?;
    let source_seconds = duration_seconds(media)?;
    let mut checks = Vec::new();
    let mut pass = true;

    let proxy = dir.join("proxy.mp4");
    let (output, proxy_peaks, proxy_seconds) = step(
        &job,
        ae,
        dir,
        "proxy",
        &["proxy".into(), media.into(), proxy.clone().into()],
    )?;
    let plan: serde_json::Value = serde_json::from_str(output.trim())?;
    let height = plan["height"].as_u64().unwrap_or(0);
    let proxy_duration = duration_seconds(&proxy)?;
    let proxy_ok = height > 0 && height <= 720 && (proxy_duration - source_seconds).abs() < 1.0;
    pass &= proxy_ok;
    checks.push(format!(
        "proxy {height} lines, {proxy_duration:.1} of {source_seconds:.1} s in {proxy_seconds:.0} s, job peak {:.0} MiB",
        mib(proxy_peaks.job_committed)
    ));

    if !imported {
        step(
            &job,
            ae,
            dir,
            "import",
            &["import".into(), project.into(), media.into()],
        )?;
    }
    let exports = dir.join("editados");
    let mut args: Vec<OsString> = vec![
        "process".into(),
        project.into(),
        "--cuts".into(),
        "balanced".into(),
    ];
    if !imported {
        args.push("--transcribe".into());
    }
    args.extend([
        "--model".into(),
        MODEL.into(),
        "--models".into(),
        root.join("models").into(),
        "--captions".into(),
        "minimalista".into(),
        "--audio".into(),
        "podcast".into(),
        "--export".into(),
        exports.clone().into(),
        "--cache".into(),
        cache.into(),
    ]);
    let (output, peaks, seconds) = step(&job, ae, dir, "process-export", &args)?;
    let line = output
        .lines()
        .find(|line| line.starts_with('{'))
        .context("`ae process` printed nothing")?;
    let report: serde_json::Value = serde_json::from_str(line)?;
    let exported = &report["exported"];
    let output_us = report["output_duration_us"].as_i64().unwrap_or(0);
    let exported_us = exported["duration_us"].as_i64().unwrap_or(0);
    let blocks = report["caption_blocks"].as_u64().unwrap_or(0);
    let subtitles = exported["subtitle_files"].as_array().map_or(0, Vec::len);
    let output_file = exported["output"].as_str().map(PathBuf::from);
    let file_seconds = match &output_file {
        Some(path) => duration_seconds(path)?,
        None => 0.0,
    };
    let export_ok = exported["validated"].as_bool() == Some(true)
        && output_us > 0
        && (exported_us - output_us).abs() <= 500_000
        && (file_seconds - output_us as f64 / 1e6).abs() <= 0.5
        && blocks > 0
        && subtitles == 3
        && !report["audio"].is_null();
    pass &= export_ok;
    let voice_mib = mib(folder_bytes(&cache.join("voice")));
    checks.push(format!(
        "edit and export {:.1} s of {:.1} s with {} ({blocks} subtitle blocks, {subtitles} subtitle files, voice chain podcast) in {seconds:.0} s, job peak {:.0} MiB; voice cache {voice_mib:.0} MiB ({:.1} MiB per minute of source)",
        output_us as f64 / 1e6,
        source_seconds,
        exported["encoder"].as_str().unwrap_or("?"),
        mib(peaks.job_committed),
        voice_mib / (source_seconds / 60.0),
    ));

    Ok(Metric {
        id: id.into(),
        description: "proxy, cuts, transcription, subtitles, voice chain and a validated export with subtitle files, through the CLI"
            .into(),
        value: if pass { 1.0 } else { 0.0 },
        unit: "pass".into(),
        target: "= 1".into(),
        pass,
        note: Some(format!("rule of ADR 0016 item 18; {}", checks.join("; "))),
    })
}

/// S6-A4: every package the distributed programs use is in THIRD_PARTY.md.
fn licenses_metric(root: &Path) -> Result<Metric> {
    let coverage = crate::licenses::coverage(root)?;
    let share = coverage.listed as f64 / coverage.total.max(1) as f64;
    Ok(Metric {
        id: "S6-A4".into(),
        description: "packages of the app and the CLI (Rust and npm) listed in THIRD_PARTY.md \
                      with their version and license"
            .into(),
        value: share,
        unit: "ratio".into(),
        target: "= 1".into(),
        pass: coverage.total > 0 && coverage.missing.is_empty(),
        note: Some(format!(
            "{} of {} packages; missing: {}",
            coverage.listed,
            coverage.total,
            if coverage.missing.is_empty() {
                "none".to_owned()
            } else {
                coverage.missing.join(", ")
            }
        )),
    })
}

/// One row of the table of docs/v1-pendencias.md.
#[derive(Debug, PartialEq)]
struct Pending {
    id: String,
    kind: String,
    status: String,
}

fn pending_rows(text: &str) -> Vec<Pending> {
    text.lines()
        .skip_while(|line| !line.contains("<!-- pendencias:inicio -->"))
        .take_while(|line| !line.contains("<!-- pendencias:fim -->"))
        .filter(|line| {
            line.starts_with("| ") && !line.starts_with("| ID ") && !line.starts_with("|---")
        })
        .filter_map(|line| {
            let cells: Vec<&str> = line.split('|').map(str::trim).collect();
            // "", id, origin, item, kind, status, reference, ""
            (cells.len() >= 8).then(|| Pending {
                id: cells[1].to_owned(),
                kind: cells[4].to_owned(),
                status: cells[5].to_owned(),
            })
        })
        .collect()
}

/// Ids of the blockers still open in BLOQUEIOS.md.
fn open_blockers(text: &str) -> Vec<String> {
    text.lines()
        .filter(|line| line.starts_with("| B"))
        .filter_map(|line| {
            let cells: Vec<&str> = line.split('|').map(str::trim).collect();
            let status = cells.iter().rev().find(|cell| !cell.is_empty())?;
            status.starts_with("ABERTO").then(|| cells[1].to_owned())
        })
        .collect()
}

/// S6-A5 (rule of ADR 0016 item 22): no technical item open in the v1, and
/// every open blocker of BLOQUEIOS.md classified there as human.
fn blockers_metric(root: &Path) -> Result<Metric> {
    let rows = pending_rows(&fs::read_to_string(root.join("docs/v1-pendencias.md"))?);
    let blockers = open_blockers(&fs::read_to_string(root.join("docs/BLOQUEIOS.md"))?);
    let technical: Vec<&str> = rows
        .iter()
        .filter(|row| row.kind == "técnico" && row.status == "aberto")
        .map(|row| row.id.as_str())
        .collect();
    let unclassified: Vec<&str> = blockers
        .iter()
        .filter(|id| {
            !rows
                .iter()
                .any(|row| &row.id == *id && row.kind == "humano" && row.status == "aberto")
        })
        .map(String::as_str)
        .collect();
    let human: Vec<&str> = rows
        .iter()
        .filter(|row| row.kind == "humano" && row.status == "aberto")
        .map(|row| row.id.as_str())
        .collect();
    Ok(Metric {
        id: "S6-A5".into(),
        description: "technical items left open in the v1 (docs/v1-pendencias.md)".into(),
        value: technical.len() as f64,
        unit: "items".into(),
        target: "= 0".into(),
        pass: !rows.is_empty() && technical.is_empty() && unclassified.is_empty(),
        note: Some(format!(
            "rule of ADR 0016 item 22; {} items classified; technical open: {}; open blockers not \
             classified as human: {}; human open: {}",
            rows.len(),
            if technical.is_empty() {
                "none".to_owned()
            } else {
                technical.join(", ")
            },
            if unclassified.is_empty() {
                "none".to_owned()
            } else {
                unclassified.join(", ")
            },
            human.join(", ")
        )),
    })
}

/// Registry key the installer writes for its uninstaller.
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\ParecerEdit";
pub(crate) const INSTALL_TIMEOUT: Duration = Duration::from_secs(180);

fn run_logged(mut command: Command, log: &Path, what: &str) -> Result<()> {
    let file = fs::File::create(log)?;
    let status = command
        .stdin(Stdio::null())
        .stdout(file.try_clone()?)
        .stderr(file)
        .status()
        .with_context(|| format!("failed to start {what}"))?;
    if !status.success() {
        bail!("{what} failed: see {}", log.display());
    }
    Ok(())
}

/// Key where the installer keeps the install folder and its language.
pub(crate) const PRODUCT_KEY: &str = r"HKCU\Software\pareceredit\ParecerEdit";

pub(crate) fn key_exists(key: &str) -> Result<bool> {
    Ok(Command::new("reg")
        .args(["query", key])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .context("failed to start reg")?
        .success())
}

/// Whether the uninstaller of ParecerEdit is registered, for this user or
/// for the machine.
pub(crate) fn installed() -> Result<bool> {
    for hive in ["HKCU", "HKLM"] {
        if key_exists(&format!(r"{hive}\{UNINSTALL_KEY}"))? {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(crate) fn wait_until(
    timeout: Duration,
    mut done: impl FnMut() -> Result<bool>,
) -> Result<bool> {
    let started = Instant::now();
    while started.elapsed() < timeout {
        if done()? {
            return Ok(true);
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    done()
}

/// Builds the installer as it is distributed: release, default features (no
/// probes), the CLI beside the app (`tauri.installer.conf.json`).
pub(crate) fn build_installer(root: &Path) -> Result<PathBuf> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut cli = Command::new(cargo);
    cli.args(["build", "--release", "-p", "ae-cli"])
        .current_dir(root);
    run_logged(
        cli,
        &root.join("logs/accept-installer-cli.log"),
        "the release CLI build",
    )?;
    let mut tauri = crate::util::shim("pnpm");
    tauri
        .args([
            "-C",
            "apps/desktop",
            "tauri",
            "build",
            "--config",
            "src-tauri/tauri.installer.conf.json",
        ])
        .current_dir(root);
    run_logged(
        tauri,
        &root.join("logs/accept-installer.log"),
        "the installer build",
    )?;
    // The folder keeps the installers of earlier versions: take the one of
    // this version, which the build above just wrote.
    let setup = root
        .join("target/release/bundle/nsis")
        .join(installer_name(env!("CARGO_PKG_VERSION")));
    if !setup.is_file() {
        bail!("the installer build did not write {}", setup.display());
    }
    Ok(setup)
}

/// The file name Tauri gives the NSIS installer of `version`.
fn installer_name(version: &str) -> String {
    format!("ParecerEdit_{version}_x64-setup.exe")
}

/// S6-A3: the installer installs (silently, for this user, into `target/`),
/// the installed app opens, the installed CLI imports and exports a copy of
/// a fixture, and the uninstaller takes it away again (ADR 0016 item 15).
fn installer_metric(root: &Path, work: &Path) -> Result<Metric> {
    if installed()? {
        bail!("ParecerEdit is installed on this machine: the test would replace that installation");
    }
    let setup = build_installer(root)?;
    let setup_mib = mib(fs::metadata(&setup)?.len());
    let dir = work.join("instalado");
    let target = dir.join("ParecerEdit");
    fs::create_dir_all(&dir)?;
    // `/D=` must come last and unquoted (NSIS).
    let status = Command::new(&setup)
        .args(["/S", "/NS"])
        .arg(format!(
            "/D={}",
            target.display().to_string().replace('/', "\\")
        ))
        .stdin(Stdio::null())
        .status()
        .context("failed to start the installer")?;
    let mut checks = Vec::new();
    let mut pass = status.success();
    checks.push(format!("installer exit {:?}", status.code()));
    let app = target.join("pareceredit.exe");
    let ae = target.join("ae.exe");
    let uninstaller = target.join("uninstall.exe");
    let files = [&app, &ae, &uninstaller].iter().all(|path| path.is_file());
    pass &= files && installed()?;
    checks.push(format!("app, CLI and uninstaller installed: {files}"));

    let result = (|| -> Result<(bool, String)> {
        // The installed app opens: it writes its first log lines.
        let data = crate::sprint00::fresh_app_data(&dir)?;
        let mut child = Command::new(&app)
            .env("LOCALAPPDATA", data.join("Local"))
            .env("APPDATA", data.join("Roaming"))
            .stdin(Stdio::null())
            .spawn()
            .context("failed to start the installed app")?;
        let logs = data.join("Local/ParecerEdit/logs");
        let opened = wait_until(Duration::from_secs(60), || {
            let Ok(entries) = fs::read_dir(&logs) else {
                return Ok(false);
            };
            Ok(entries.filter_map(Result::ok).any(|entry| {
                fs::read_to_string(entry.path())
                    .map(|text| text.contains("FFmpeg"))
                    .unwrap_or(false)
            }))
        })?;
        let alive = child.try_wait()?.is_none();
        child.kill().ok();
        child.wait()?;
        let mut ok = opened && alive;
        let mut note = format!("app opened and kept running: {}", opened && alive);

        // The installed CLI imports and exports a copy of a fixture.
        let media = dir.join("trabalho");
        fs::create_dir_all(&media)?;
        let input = media.join("fala-base.mp4");
        fs::copy(root.join("tests/fixtures/fala-base.mp4"), &input)?;
        let run = |args: &[OsString]| -> Result<String> {
            let output = Command::new(&ae)
                .args(args)
                .env("LOCALAPPDATA", data.join("Local"))
                .env("APPDATA", data.join("Roaming"))
                .stdin(Stdio::null())
                .output()
                .context("failed to start the installed CLI")?;
            if !output.status.success() {
                bail!(
                    "`ae {:?}` failed: {}",
                    args.first(),
                    String::from_utf8_lossy(&output.stderr).trim()
                );
            }
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        };
        let version = run(&["version".into()])?;
        let project = media.join("instalado.autoedit");
        run(&["import".into(), project.clone().into(), input.into()])?;
        let exports = media.join("editados");
        run(&[
            "process".into(),
            project.into(),
            "--cuts".into(),
            "balanced".into(),
            "--export".into(),
            exports.clone().into(),
            "--export-preset".into(),
            "quick_test".into(),
        ])?;
        let exported = fs::read_dir(&exports)?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .find(|path| path.extension().is_some_and(|ext| ext == "mp4"));
        let seconds = match &exported {
            Some(path) => duration_seconds(path)?,
            None => 0.0,
        };
        ok &= seconds > 1.0;
        // The installed CLI must be the version just built.
        ok &= version.lines().next().map(str::trim)
            == Some(format!("ae {}", env!("CARGO_PKG_VERSION")).as_str());
        note.push_str(&format!(
            "; installed CLI imported and exported {seconds:.1} s; {}",
            version.lines().collect::<Vec<_>>().join(", ")
        ));
        Ok((ok, note))
    })();
    match &result {
        Ok((ok, note)) => {
            pass &= ok;
            checks.push(note.clone());
        }
        Err(error) => {
            pass = false;
            checks.push(format!("error: {error:#}"));
        }
    }

    // Away again, through its own uninstaller only.
    let status = Command::new(&uninstaller)
        .arg("/S")
        .stdin(Stdio::null())
        .status()
        .context("failed to start the uninstaller")?;
    let removed = wait_until(INSTALL_TIMEOUT, || {
        Ok(!installed()? && !app.exists() && !key_exists(PRODUCT_KEY)?)
    })?;
    pass &= status.success() && removed;
    checks.push(format!("uninstalled: {removed}"));

    Ok(Metric {
        id: "S6-A3".into(),
        description: "the installer installs, the installed app opens, and the installed CLI imports and exports a fixture"
            .into(),
        value: if pass { 1.0 } else { 0.0 },
        unit: "pass".into(),
        target: "= 1".into(),
        pass,
        note: Some(format!(
            "rule of ADR 0016 item 15; {} ({setup_mib:.1} MiB); {}",
            setup.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default(),
            checks.join("; ")
        )),
    })
}

/// `cargo xtask installer [--check]`.
pub fn installer(root: &Path, check: bool) -> Result<()> {
    if !check {
        let setup = build_installer(root)?;
        println!("installer: {}", setup.display());
        return Ok(());
    }
    let work = root.join("target/accept/sprint06-installer");
    if work.exists() {
        fs::remove_dir_all(&work)?;
    }
    fs::create_dir_all(&work)?;
    let metric = installer_metric(root, &work)?;
    println!(
        "[{}] {}: {}",
        if metric.pass { "ok  " } else { "FAIL" },
        metric.id,
        metric.note.as_deref().unwrap_or_default()
    );
    if !metric.pass {
        bail!("the installer check failed");
    }
    Ok(())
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
    metrics.push(installer_metric(root, &work)?);
    metrics.push(licenses_metric(root)?);
    metrics.push(blockers_metric(root)?);
    let ae = build_cli(root)?;
    let four_k = work.join("ponta-4k");
    metrics.push(end_to_end(
        &ae,
        root,
        &EndToEnd {
            id: "S6-E2E-4k",
            media: &root.join("tests/fixtures/fala-4k.mp4"),
            dir: &four_k,
            project: &four_k.join("quatro-k.autoedit"),
            cache: &four_k.join("cache"),
            imported: false,
        },
    )?);
    metrics.push(memory_metric(&ae, root, &work)?);
    // The 2 h file again, in the project and cache S6-A1 left.
    let memory = work.join("memoria");
    metrics.push(end_to_end(
        &ae,
        root,
        &EndToEnd {
            id: "S6-E2E-2h",
            media: &root.join("target/accept/sprint06-cache/fala-duas-horas.mp4"),
            dir: &work.join("ponta-2h"),
            project: &memory.join("duas-horas.autoedit"),
            cache: &memory.join("cache"),
            imported: true,
        },
    )?);
    Ok(metrics)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_installer_of_this_version_is_named_after_the_product() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let conf: serde_json::Value = serde_json::from_str(&fs::read_to_string(
            root.join("apps/desktop/src-tauri/tauri.conf.json"),
        )?)?;
        let product = conf["productName"].as_str().context("no productName")?;
        assert_eq!(
            installer_name("1.0.0"),
            format!("{product}_1.0.0_x64-setup.exe")
        );
        Ok(())
    }

    #[test]
    fn the_pending_table_and_the_open_blockers_are_read() {
        let table = "x\n<!-- pendencias:inicio -->\n| ID | Origem | Pendência | Tipo | Situação | Referência |\n|---|---|---|---|---|---|\n| B1 | F0 | a | humano | aberto | r |\n| P1 | S1 | b | técnico | resolvido | r |\n<!-- pendencias:fim -->\n| P9 | S | c | técnico | aberto | r |\n";
        let rows = pending_rows(table);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].kind, "técnico");
        assert_eq!(rows[1].status, "resolvido");
        let blockers = "| ID | Data |\n|---|---|\n| B1 | d | s | o | t | f | i | ABERTO |\n| B4 | d | s | o | t | f | i | RESOLVIDO (autorizado) |\n";
        assert_eq!(open_blockers(blockers), ["B1"]);
    }

    #[test]
    fn the_v1_has_no_technical_item_open_in_the_table_format() {
        // The real files parse: every row has its six cells.
        let root = crate::util::repo_root();
        let text = fs::read_to_string(root.join("docs/v1-pendencias.md")).unwrap();
        let rows = pending_rows(&text);
        assert!(rows.len() > 40, "{}", rows.len());
        assert!(rows
            .iter()
            .all(|row| ["humano", "técnico"].contains(&row.kind.as_str())
                && ["aberto", "resolvido", "limite aceito"].contains(&row.status.as_str())));
        let blockers = open_blockers(&fs::read_to_string(root.join("docs/BLOQUEIOS.md")).unwrap());
        assert!(blockers.contains(&"B5".to_owned()), "{blockers:?}");
    }

    /// The 4K case alone, which the full measure runs before the long ones:
    /// `cargo test -p xtask -- --ignored four_k_end_to_end`.
    #[test]
    #[ignore = "builds the CLI and runs the whole pipeline on a 4K file"]
    fn four_k_end_to_end() {
        let root = crate::util::repo_root();
        let ae = build_cli(&root).unwrap();
        let dir = root.join("target/accept/sprint06-4k");
        let _ = fs::remove_dir_all(&dir);
        let metric = end_to_end(
            &ae,
            &root,
            &EndToEnd {
                id: "S6-E2E-4k",
                media: &root.join("tests/fixtures/fala-4k.mp4"),
                dir: &dir,
                project: &dir.join("quatro-k.autoedit"),
                cache: &dir.join("cache"),
                imported: false,
            },
        )
        .unwrap();
        println!("{:?}", metric.note);
        assert!(metric.pass);
    }
}
