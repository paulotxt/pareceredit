//! Sprint 5 acceptance: the voice chain reaches each preset's loudness, the
//! noise reduction (rule of docs/adr/0015-decisoes-da-sprint-5.md, item 7),
//! a recipe applied as a batch, and the before/after bypass of the preview.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use ae_analysis::measure_loudness;
use ae_audio::chain::{AudioPreset, DEFAULT_DENOISE_DB, HIGHPASS_FILTER, MAX_TRUE_PEAK_DBTP};
use ae_audio::{prepare_voice, PrepareRequest};
use ae_core::time::Micros;
use ae_media::decode_mono_f32_filtered;
use ae_tasks::CancelToken;
use anyhow::{bail, Context, Result};
use serde::Deserialize;
use serde_json::Value;

use crate::accept::Metric;
use crate::sprint01::{build_cli, run_ae};

const RATE: f64 = 48_000.0;

/// The speech fixtures the batch runs on (base, accented path, noisy).
const SPEECH_FIXTURES: [&str; 3] = [
    "fala-base.mp4",
    "ação e vídeos/fala base.mp4",
    "fala-ruido-snr10.mp4",
];

#[derive(Deserialize)]
struct BatchFile {
    input: PathBuf,
    status: String,
    output: Option<PathBuf>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct BatchReport {
    done: usize,
    failed: usize,
    cancelled: usize,
    files: Vec<BatchFile>,
}

/// Runs `ae batch` and reads the report it prints, whatever its exit code
/// (it fails when a file fails, which S5-A3 wants to happen).
fn batch(ae: &Path, args: &[OsString]) -> Result<(bool, BatchReport, String)> {
    let output = Command::new(ae)
        .arg("batch")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .context("failed to start ae")?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let report: BatchReport = serde_json::from_str(stdout.trim())
        .with_context(|| format!("ae batch printed no report: {stderr}"))?;
    Ok((output.status.success(), report, stderr))
}

fn save_recipe(ae: &Path, recipes: &Path, name: &str, options: &[&str]) -> Result<()> {
    let mut args: Vec<OsString> = vec!["recipes".into(), "save".into(), name.into()];
    args.extend(options.iter().map(OsString::from));
    args.extend(["--recipes".into(), recipes.as_os_str().to_owned()]);
    run_ae(ae, &args)?;
    Ok(())
}

/// S5-A1: every preset, and the social media target, applied by a recipe to
/// the three speech fixtures; each export measured here, apart from the
/// validation the export already made.
fn loudness_metrics(ae: &Path, root: &Path, work: &Path) -> Result<Vec<Metric>> {
    let ffmpeg = Path::new("ffmpeg");
    let recipes = work.join("receitas");
    let cache = work.join("cache");
    let inputs: Vec<PathBuf> = SPEECH_FIXTURES
        .iter()
        .map(|name| root.join("tests/fixtures").join(name))
        .collect();
    let mut runs: Vec<(String, f64)> = AudioPreset::ALL
        .iter()
        .map(|preset| (preset.as_str().to_owned(), preset.spec().target_lufs))
        .collect();
    runs.push(("social_media".into(), ae_audio::chain::SOCIAL_MEDIA_LUFS));

    let mut worst_error = 0.0_f64;
    let mut worst_peak = f64::NEG_INFINITY;
    let mut exports = 0;
    let mut problems = Vec::new();
    let mut lines = Vec::new();
    for (name, target) in &runs {
        let preset = if name == "social_media" {
            "podcast"
        } else {
            name.as_str()
        };
        let target_text = format!("{target}");
        save_recipe(
            ae,
            &recipes,
            name,
            &[
                "--audio",
                preset,
                "--loudness",
                &target_text,
                "--export-preset",
                "quick_test",
            ],
        )?;
        let output = work.join("loudness").join(name);
        let mut args: Vec<OsString> = inputs.iter().map(|path| path.into()).collect();
        args.extend([
            "--recipe".into(),
            name.into(),
            "--recipes".into(),
            recipes.clone().into(),
            "--output".into(),
            output.clone().into(),
            "--cache".into(),
            cache.clone().into(),
        ]);
        let (_, report, stderr) = batch(ae, &args)?;
        if report.done != inputs.len() {
            problems.push(format!(
                "{name}: {} of {} exported ({stderr})",
                report.done,
                inputs.len()
            ));
        }
        let mut errors = Vec::new();
        for file in &report.files {
            let Some(exported) = &file.output else {
                continue;
            };
            let loudness = measure_loudness(ffmpeg, exported, 0, &CancelToken::new())?;
            let Some(mlufs) = loudness.integrated_mlufs else {
                problems.push(format!("{}: no loudness", exported.display()));
                continue;
            };
            let lufs = f64::from(mlufs) / 1000.0;
            let peak = loudness
                .true_peak_mdbtp
                .map_or(f64::NEG_INFINITY, |value| f64::from(value) / 1000.0);
            worst_error = worst_error.max((lufs - target).abs());
            worst_peak = worst_peak.max(peak);
            exports += 1;
            errors.push(format!("{lufs:.2}"));
        }
        lines.push(format!("{name} {target}: {}", errors.join(", ")));
    }
    let expected = runs.len() * inputs.len();
    let note = format!(
        "{exports} of {expected} exports (5 presets and the -14 LUFS social media target, on {}), quick_test preset; integrated LUFS per run: {}{}",
        SPEECH_FIXTURES.join(", "),
        lines.join("; "),
        if problems.is_empty() {
            String::new()
        } else {
            format!("; problems: {}", problems.join("; "))
        }
    );
    let complete = problems.is_empty() && exports == expected;
    Ok(vec![
        Metric {
            id: "S5-A1-lufs".into(),
            description: "largest distance of an export's integrated loudness from its target"
                .into(),
            value: worst_error,
            unit: "LU".into(),
            target: "<= 0.5".into(),
            pass: complete && worst_error <= 0.5,
            note: Some(note.clone()),
        },
        Metric {
            id: "S5-A1-truepeak".into(),
            description: "highest true peak among the same exports".into(),
            value: worst_peak,
            unit: "dBTP".into(),
            target: format!("<= {MAX_TRUE_PEAK_DBTP}"),
            pass: complete && worst_peak <= MAX_TRUE_PEAK_DBTP,
            note: Some(format!("{exports} exports, as above")),
        },
    ])
}

/// The BS.1770 K-weighting at 48 kHz: a high shelf and a high-pass filter.
fn k_weighted(samples: &[f32]) -> Vec<f64> {
    let stages: [([f64; 3], [f64; 3]); 2] = [
        (
            [
                1.535_124_859_586_97,
                -2.691_696_189_406_38,
                1.198_392_810_852_85,
            ],
            [1.0, -1.690_659_293_182_41, 0.732_480_774_215_85],
        ),
        (
            [1.0, -2.0, 1.0],
            [1.0, -1.990_047_454_833_98, 0.990_072_250_366_21],
        ),
    ];
    let mut signal: Vec<f64> = samples.iter().map(|&sample| f64::from(sample)).collect();
    for (b, a) in stages {
        let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
        for value in &mut signal {
            let x = *value;
            let y = b[0] * x + b[1] * x1 + b[2] * x2 - a[1] * y1 - a[2] * y2;
            (x2, x1, y2, y1) = (x1, x, y1, y);
            *value = y;
        }
    }
    signal
}

/// Mean square of `signal` over `ranges` (sample indices), in dB.
fn level_db(signal: &[f64], ranges: &[(usize, usize)]) -> f64 {
    let (mut energy, mut count) = (0.0, 0usize);
    for &(start, end) in ranges {
        let end = end.min(signal.len());
        if start < end {
            energy += signal[start..end]
                .iter()
                .map(|value| value * value)
                .sum::<f64>();
            count += end - start;
        }
    }
    10.0 * (energy / count.max(1) as f64 + 1e-20).log10()
}

/// The words of the answer key, and the pauses between them of at least
/// 400 ms, 150 ms in from each side: in samples at 48 kHz.
#[allow(clippy::type_complexity)]
fn speech_and_pauses(root: &Path) -> Result<(Vec<(usize, usize)>, Vec<(usize, usize)>)> {
    let manifest: Value = serde_json::from_str(&fs::read_to_string(
        root.join("tests/fixtures/manifest.json"),
    )?)?;
    let words = manifest
        .pointer("/transcript/words")
        .and_then(Value::as_array)
        .context("the manifest has no words")?;
    let mut spans: Vec<(i64, i64)> = words
        .iter()
        .filter_map(|word| {
            Some((
                word.get("start_us")?.as_i64()?,
                word.get("end_us")?.as_i64()?,
            ))
        })
        .collect();
    spans.sort_unstable();
    let sample = |us: i64| (us.max(0) as f64 * RATE / 1e6) as usize;
    let margin = 150_000;
    let mut pauses = Vec::new();
    let mut previous = 0;
    for &(start, end) in &spans {
        if start - previous >= 2 * margin + 100_000 {
            pauses.push((sample(previous + margin), sample(start - margin)));
        }
        previous = previous.max(end);
    }
    let speech = spans
        .iter()
        .map(|&(start, end)| (sample(start), sample(end)))
        .collect();
    Ok((speech, pauses))
}

/// What the high-pass filter and DeepFilterNet at the product's default do
/// to `fixture`, against the input of that stage (the voice through the
/// same high-pass): the change of the noise floor between the words and of
/// the loudness of the words, and how many pauses and seconds were measured.
struct StageChange {
    floor_db: f64,
    speech_lu: f64,
    /// K-weighted level of the words at the stage input and output, in dB.
    input_speech_db: f64,
    output_speech_db: f64,
    pauses: usize,
    pause_seconds: f64,
    words: usize,
}

fn stage_change(root: &Path, work: &Path, fixture: &str) -> Result<StageChange> {
    let ffmpeg = Path::new("ffmpeg");
    let input = root.join("tests/fixtures").join(fixture);
    let cancel = CancelToken::new();
    let mut reference = Vec::new();
    decode_mono_f32_filtered(
        ffmpeg,
        &input,
        0,
        48_000,
        HIGHPASS_FILTER,
        &cancel,
        |chunk| {
            reference.extend_from_slice(chunk);
        },
    )?;
    let request = PrepareRequest {
        ffmpeg,
        input: &input,
        audio_stream: 0,
        fast_hash: &format!("accept-s5-a2-{fixture}"),
        cache_root: &work.join("cache-a2"),
        denoise_db: DEFAULT_DENOISE_DB,
        duration: Micros::from_millis(44_341),
        offset: ae_core::time::Micros::ZERO,
    };
    let prepared = prepare_voice(&request, &cancel, |_| {})?;
    let treated = read_wav_f32(&prepared)?;
    if reference.len().abs_diff(treated.len()) > 4_800 {
        bail!(
            "{fixture}: the treated voice has {} samples and the stage input {}",
            treated.len(),
            reference.len()
        );
    }
    let (speech, pauses) = speech_and_pauses(root)?;
    let to_f64 = |samples: &[f32]| {
        samples
            .iter()
            .map(|&value| f64::from(value))
            .collect::<Vec<_>>()
    };
    let input_speech_db = level_db(&k_weighted(&reference), &speech);
    let output_speech_db = level_db(&k_weighted(&treated), &speech);
    Ok(StageChange {
        floor_db: level_db(&to_f64(&treated), &pauses) - level_db(&to_f64(&reference), &pauses),
        speech_lu: output_speech_db - input_speech_db,
        input_speech_db,
        output_speech_db,
        pauses: pauses.len(),
        pause_seconds: pauses
            .iter()
            .map(|(start, end)| (end - start) as f64 / RATE)
            .sum(),
        words: speech.len(),
    })
}

/// S5-A2 with the rule fixed before any parameter was chosen (ADR 0015,
/// item 7), and the measure proposed in item 37: the treated words of the
/// noisy fixture against the clean words it was made from (`fala-base.mp4`
/// plus white noise, sample for sample), so that the noise the model takes
/// out of the words is not counted as a change of the speech.
fn noise_metrics(root: &Path, work: &Path) -> Result<Vec<Metric>> {
    let noisy = stage_change(root, work, "fala-ruido-snr10.mp4")?;
    let clean = stage_change(root, work, "fala-base.mp4")?;
    let rule = "rule of ADR 0015 item 7: after the 80 Hz high-pass and DeepFilterNet at the default limit of 20 dB, against the stage input";
    // The words of the noisy fixture carry the noise too: this much louder.
    let noise_share = noisy.input_speech_db - clean.input_speech_db;
    let against_clean = noisy.output_speech_db - clean.input_speech_db;
    Ok(vec![
        Metric {
            id: "S5-A2-noise".into(),
            description: "change of the noise floor between the words".into(),
            value: noisy.floor_db,
            unit: "dB".into(),
            target: "<= -15".into(),
            pass: noisy.floor_db <= -15.0,
            note: Some(format!(
                "RMS of {} pauses of at least 400 ms, 150 ms in from each side ({:.1} s); {rule}; fala-ruido-snr10.mp4",
                noisy.pauses, noisy.pause_seconds
            )),
        },
        Metric {
            id: "S5-A2-speech".into(),
            description: "change of the loudness of the words, before normalisation, against the noisy stage input".into(),
            value: noisy.speech_lu,
            unit: "LU".into(),
            target: "within +/-1.0".into(),
            pass: noisy.speech_lu.abs() <= 1.0,
            note: Some(format!(
                "K-weighted (BS.1770, no gating) over the {} words; {rule}; fala-ruido-snr10.mp4. The reference holds the noise as well: the words of the noisy input are {noise_share:+.3} LU louder than the clean words they were made from, noise the model takes out (ADR 0015 item 37)",
                noisy.words
            )),
        },
        Metric {
            id: "S5-A2-speech-vs-clean".into(),
            description: "proposed measure: the treated words of the noisy fixture against the clean words they were made from".into(),
            value: against_clean,
            unit: "LU".into(),
            target: "within +/-1.0 (proposed in ADR 0015 item 37)".into(),
            pass: against_clean.abs() <= 1.0,
            note: Some(format!(
                "same stage and words; clean words through the high-pass {:.3} dB, noisy words {:.3} dB, treated noisy words {:.3} dB; on the clean fixture the stage changes the words by {:+.3} LU; fails if the model lowers or damages the speech itself",
                clean.input_speech_db, noisy.input_speech_db, noisy.output_speech_db, clean.speech_lu
            )),
        },
    ])
}

/// The samples of a 32-bit float WAV file as `prepare_voice` writes it.
fn read_wav_f32(path: &Path) -> Result<Vec<f32>> {
    let bytes = fs::read(path)?;
    let data = bytes
        .windows(4)
        .position(|window| window == b"data")
        .context("no data chunk in the prepared voice")?;
    let body = bytes.get(data + 8..).context("empty data chunk")?;
    Ok(body
        .chunks_exact(4)
        .map(|chunk| f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
        .collect())
}

/// S5-A3: a recipe applied as a batch to the three speech fixtures and a
/// copy of the clean one cut short.
fn batch_metric(ae: &Path, root: &Path, work: &Path) -> Result<Metric> {
    let recipes = work.join("receitas");
    save_recipe(
        ae,
        &recipes,
        "Lote de aceite",
        &[
            "--cuts",
            "balanced",
            "--audio",
            "podcast",
            "--export-preset",
            "1080p",
        ],
    )?;
    let damaged = work.join("entrada").join("corrompido.mp4");
    fs::create_dir_all(damaged.parent().context("no parent")?)?;
    let whole = fs::read(root.join("tests/fixtures/fala-base.mp4"))?;
    fs::write(&damaged, &whole[..whole.len() / 4])?;
    let mut args: Vec<OsString> = SPEECH_FIXTURES
        .iter()
        .map(|name| root.join("tests/fixtures").join(name).into())
        .collect();
    args.push(damaged.clone().into());
    let output = work.join("lote");
    args.extend([
        "--recipe".into(),
        "Lote de aceite".into(),
        "--recipes".into(),
        recipes.into(),
        "--output".into(),
        output.clone().into(),
        "--cache".into(),
        work.join("cache").into(),
    ]);
    let (succeeded, report, _) = batch(ae, &args)?;
    let failed_alone = report
        .files
        .iter()
        .filter(|file| file.status == "failed")
        .map(|file| file.input.as_path())
        .collect::<Vec<_>>();
    let exported = report
        .files
        .iter()
        .filter(|file| file.status == "done")
        .filter(|file| file.output.as_ref().is_some_and(|path| path.is_file()))
        .count();
    let message = report
        .files
        .iter()
        .find_map(|file| file.error.clone())
        .unwrap_or_default();
    let pass = !succeeded
        && report.done == 3
        && exported == 3
        && report.failed == 1
        && report.cancelled == 0
        && failed_alone.len() == 1
        && failed_alone[0] == damaged.as_path()
        && output.join("Lote de aceite - relatório.json").is_file();
    Ok(Metric {
        id: "S5-A3".into(),
        description: "files of a batch exported and validated without interaction".into(),
        value: exported as f64,
        unit: "files".into(),
        target: "3 of the 3 fixtures, and the damaged copy failing alone".into(),
        pass,
        note: Some(format!(
            "ae batch with cuts, Podcast and 1080p on {} plus a copy of fala-base.mp4 cut to a quarter; done {}, failed {}, cancelled {}; the failure: \"{message}\"; exit code non-zero as documented",
            SPEECH_FIXTURES.join(", "),
            report.done,
            report.failed,
            report.cancelled
        )),
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BypassReport {
    samples: u32,
    elapsed_s: f64,
    advanced_s: f64,
    largest_step_s: f64,
    backwards: u32,
    largest_drift_s: f64,
    mean_drift_s: f64,
    voice_seeks: u32,
    paused: u32,
    events: Vec<String>,
    heard_before: bool,
    ends_treated: bool,
}

/// S5-A4: the bypass swapped twice while playing, in Edge (the engine of
/// WebView2) on the web build, with the Rust side simulated.
fn bypass_metric(root: &Path, work: &Path) -> Result<Metric> {
    let report = work.join("bypass.json");
    let log = fs::File::create(root.join("logs/accept-playwright.log"))?;
    let status = crate::util::shim("pnpm")
        .args(["-C", "apps/desktop", "exec", "playwright", "test"])
        .arg("e2e/audio-bypass.spec.ts")
        .env("PARECEREDIT_BYPASS_REPORT", &report)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .status()
        .context("failed to start pnpm")?;
    let text = fs::read_to_string(&report).with_context(|| {
        format!("the browser test wrote no report (exit {status}): see logs/accept-playwright.log")
    })?;
    let report: BypassReport = serde_json::from_str(&text)?;
    // A seek of the voice is heard as a gap, so it counts.
    let interruptions =
        report.paused + report.backwards + report.events.len() as u32 + report.voice_seeks;
    Ok(Metric {
        id: "S5-A4".into(),
        description: "interruptions of playback while before and after are swapped twice".into(),
        value: f64::from(interruptions),
        unit: "interruptions".into(),
        target: "0".into(),
        pass: status.success()
            && interruptions == 0
            && report.heard_before
            && report.ends_treated
            && report.largest_step_s < 0.2
            && report.advanced_s > report.elapsed_s * 0.8,
        note: Some(format!(
            "{} frames sampled over {:.2} s: media advanced {:.2} s, largest step {:.0} ms, drift of the voice from the picture {:.0} ms on average and {:.0} ms at most, {} seeks of the voice, events {:?}; Edge with simulated IPC",
            report.samples,
            report.elapsed_s,
            report.advanced_s,
            report.largest_step_s * 1000.0,
            report.mean_drift_s * 1000.0,
            report.largest_drift_s * 1000.0,
            report.voice_seeks,
            report.events
        )),
    })
}

pub fn measure(root: &Path) -> Result<Vec<Metric>> {
    let work = root.join("target/accept/sprint05");
    if work.exists() {
        fs::remove_dir_all(&work)?;
    }
    fs::create_dir_all(&work)?;
    let ae = build_cli(root)?;
    let mut metrics = loudness_metrics(&ae, root, &work)?;
    metrics.extend(noise_metrics(root, &work)?);
    metrics.push(batch_metric(&ae, root, &work)?);
    metrics.push(bypass_metric(root, &work)?);

    // S5-T01: the frames-presented measure of S4-A4 (and the parity of
    // S4-A1) again with an animation that redraws on every frame of its
    // transitions: the pop of social-media (Sprint 4 audit).
    crate::sprint00::build_app(root)?;
    let data = crate::sprint00::fresh_app_data(&work)?;
    let real = crate::sprint00::RealData::snapshot();
    let pop = work.join("pop");
    fs::create_dir_all(&pop)?;
    // Only the measures of playback: the parity control of S4-A1 needs a
    // scene that changes on every sampled frame, which the highlight gives
    // and a pop (still between its transitions) does not.
    for mut metric in crate::sprint04::preview_metrics(&ae, root, &data, &pop, "social-media")? {
        if metric.id == "S4-A4" || metric.id == "S4-previa-sincronia" {
            metric.id = format!("S5-T01-pop-{}", metric.id);
            metrics.push(metric);
        }
    }
    metrics.push(crate::sprint00::data_folder_metric(
        "S5-INV-dados",
        &data,
        &real,
    ));
    Ok(metrics)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn k_weighting_passes_1_khz_and_cuts_the_lows() {
        let tone = |hz: f64| -> Vec<f32> {
            (0..48_000)
                .map(|n| (2.0 * std::f64::consts::PI * hz * f64::from(n) / RATE).sin() as f32)
                .collect()
        };
        let all = [(24_000, 48_000)];
        let plain = |hz| {
            level_db(
                &tone(hz).iter().map(|&v| f64::from(v)).collect::<Vec<_>>(),
                &all,
            )
        };
        let weighted = |hz| level_db(&k_weighted(&tone(hz)), &all);
        // BS.1770: about +0.7 dB at 1 kHz, much lower at 20 Hz.
        assert!((weighted(1000.0) - plain(1000.0) - 0.69).abs() < 0.1);
        assert!(weighted(20.0) - plain(20.0) < -10.0);
    }

    #[test]
    fn a_float_wav_is_read_back() {
        let dir = std::env::temp_dir().join(format!("s5-wav-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("v.wav");
        let mut bytes = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        bytes.extend([0u8; 20]);
        bytes.extend(b"data");
        bytes.extend(8u32.to_le_bytes());
        bytes.extend(0.5f32.to_le_bytes());
        bytes.extend((-1.0f32).to_le_bytes());
        fs::write(&path, bytes).unwrap();
        assert_eq!(read_wav_f32(&path).unwrap(), vec![0.5, -1.0]);
        let _ = fs::remove_dir_all(&dir);
    }
}
