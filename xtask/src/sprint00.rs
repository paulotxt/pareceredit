//! Acceptance measurements of Sprint 0 (docs/SPRINTS.md).

use std::ffi::OsString;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use ae_core::time::FrameRate;
use ae_export::{build_cut_graph, CutGraph, FrameRange, AUDIO_LABEL, VIDEO_LABEL};
use ae_media::{decode_mono_f32, MediaError, RunningFfmpeg};
use ae_tasks::CancelToken;
use ae_transcribe::{Transcriber, TranscriberOptions};
use anyhow::{bail, Context, Result};

use crate::accept::Metric;

const PARENT_DEATH_ATTEMPTS: u32 = 20;
const CANCEL_ATTEMPTS: u32 = 5;

/// Endless real-time encode: stays alive until something kills it.
const LONG_RUN: [&str; 10] = [
    "-re",
    "-f",
    "lavfi",
    "-i",
    "testsrc2=size=320x240:rate=30",
    "-t",
    "600",
    "-f",
    "null",
    "-",
];

pub fn measure(root: &Path) -> Result<Vec<Metric>> {
    let mut metrics = vec![cancel_latency()?, parent_death()?];
    metrics.extend(export_with_cuts(root)?);
    metrics.extend(transcription(root)?);
    Ok(metrics)
}

/// Hidden `xtask __ffmpeg-host` command: plays the role of the app. Starts
/// FFmpeg through `ae-media`, prints its pid and then hangs until killed.
pub fn ffmpeg_host() -> Result<()> {
    let ffmpeg = RunningFfmpeg::spawn(Path::new("ffmpeg"), LONG_RUN)?;
    println!("{}", ffmpeg.id());
    loop {
        thread::sleep(Duration::from_secs(60));
    }
}

fn process_is_alive(pid: u32) -> Result<bool> {
    let output = Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
        .output()
        .context("failed to run tasklist")?;
    Ok(String::from_utf8_lossy(&output.stdout).contains(&format!("\"{pid}\"")))
}

fn wait_until_dead(pid: u32, limit: Duration) -> Result<bool> {
    let started = Instant::now();
    while started.elapsed() < limit {
        if !process_is_alive(pid)? {
            return Ok(true);
        }
        thread::sleep(Duration::from_millis(50));
    }
    Ok(false)
}

/// S0-A7, first half: time from the cancel request until FFmpeg is gone.
fn cancel_latency() -> Result<Metric> {
    let mut worst = Duration::ZERO;
    for _ in 0..CANCEL_ATTEMPTS {
        let ffmpeg = RunningFfmpeg::spawn(Path::new("ffmpeg"), LONG_RUN)?;
        let pid = ffmpeg.id();
        let cancel = CancelToken::new();
        let mut cancelled_at = None;
        let result = ffmpeg.wait(&cancel, |_| {
            if cancelled_at.is_none() {
                cancel.cancel();
                cancelled_at = Some(Instant::now());
            }
        });
        if !matches!(result, Err(MediaError::Cancelled)) {
            bail!("expected a cancelled run, got {result:?}");
        }
        let elapsed = cancelled_at
            .context("ffmpeg never reported progress")?
            .elapsed();
        if process_is_alive(pid)? {
            bail!("ffmpeg {pid} is still alive after the cancelled wait returned");
        }
        worst = worst.max(elapsed);
    }
    Ok(Metric {
        id: "S0-A7a".into(),
        description: format!("worst cancel latency over {CANCEL_ATTEMPTS} runs"),
        value: worst.as_secs_f64(),
        unit: "s".into(),
        target: "<= 1".into(),
        pass: worst <= Duration::from_secs(1),
        note: None,
    })
}

/// S0-A7, second half: kill the host process and check that FFmpeg dies too.
fn parent_death() -> Result<Metric> {
    let host = std::env::current_exe().context("failed to locate the xtask executable")?;
    let mut died = 0u32;
    for attempt in 1..=PARENT_DEATH_ATTEMPTS {
        let mut child = Command::new(&host)
            .arg("__ffmpeg-host")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("failed to start the ffmpeg host")?;
        let stdout = child.stdout.take().context("host stdout is missing")?;
        let mut line = String::new();
        BufReader::new(stdout).read_line(&mut line)?;
        let pid: u32 = match line.trim().parse() {
            Ok(pid) => pid,
            Err(_) => {
                let _ = child.kill();
                bail!("attempt {attempt}: the host did not print the ffmpeg pid (got `{line}`)");
            }
        };
        if !process_is_alive(pid)? {
            let _ = child.kill();
            bail!("attempt {attempt}: ffmpeg {pid} was not running before the kill");
        }

        // TerminateProcess: the host gets no chance to clean up, like a crash.
        child.kill().context("failed to kill the host")?;
        child.wait()?;
        if wait_until_dead(pid, Duration::from_secs(3))? {
            died += 1;
        } else {
            // Do not leave a stray encoder running after a failed attempt.
            let _ = Command::new("taskkill")
                .args(["/F", "/PID", &pid.to_string()])
                .output();
        }
    }
    Ok(Metric {
        id: "S0-A7b".into(),
        description: "ffmpeg died with its killed parent".into(),
        value: f64::from(died),
        unit: format!("of {PARENT_DEATH_ATTEMPTS}"),
        target: format!("= {PARENT_DEATH_ATTEMPTS}"),
        pass: died == PARENT_DEATH_ATTEMPTS,
        note: None,
    })
}

// ---------------------------------------------------------------------------
// P5 / S0-A8: export with 300 cuts
// ---------------------------------------------------------------------------

const CUTS: usize = 300;
const SAMPLE_RATE: u32 = 48_000;
/// 5 ms at 48 kHz.
const FADE_SAMPLES: u32 = 240;
/// Largest step between neighbouring samples accepted at a join, as a
/// fraction of full scale (-40 dBFS).
const JOIN_STEP_LIMIT: f64 = 0.01;

/// Frame rate of the first video stream, as reported by ffprobe.
fn probe_frame_rate(media: &Path) -> Result<FrameRate> {
    let output = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0"])
        .args(["-show_entries", "stream=r_frame_rate", "-of", "csv=p=0"])
        .arg(media)
        .output()
        .context("failed to run ffprobe")?;
    let text = String::from_utf8_lossy(&output.stdout);
    let (num, den) = text
        .trim()
        .split_once('/')
        .context("unexpected r_frame_rate")?;
    Ok(FrameRate::new(num.parse()?, den.parse()?)?)
}

/// Number of video frames actually decodable from `media`.
fn count_video_frames(media: &Path) -> Result<i64> {
    let output = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-count_frames"])
        .args(["-show_entries", "stream=nb_read_frames", "-of", "csv=p=0"])
        .arg(media)
        .output()
        .context("failed to run ffprobe")?;
    let text = String::from_utf8_lossy(&output.stdout);
    text.trim()
        .parse()
        .with_context(|| format!("unexpected frame count `{}`", text.trim()))
}

/// Decodes the first audio stream of `media` to mono 16-bit samples.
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

/// Largest step between neighbouring samples around the joins, as a fraction
/// of full scale.
fn worst_join_step(samples: &[i16], joins: &[i64]) -> f64 {
    let mut worst = 0i32;
    for &join in joins {
        let join = usize::try_from(join).unwrap_or(usize::MAX);
        for index in join.saturating_sub(1)..=join.saturating_add(1) {
            if index == 0 || index >= samples.len() {
                continue;
            }
            let step = (i32::from(samples[index]) - i32::from(samples[index - 1])).abs();
            worst = worst.max(step);
        }
    }
    f64::from(worst) / 32_768.0
}

fn run_ffmpeg(args: Vec<OsString>) -> Result<()> {
    RunningFfmpeg::spawn(Path::new("ffmpeg"), args)?.wait(&CancelToken::new(), |_| {})?;
    Ok(())
}

fn os(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

/// Renders `graph` over `source` with the system H.264 encoder and AAC.
fn render(source: &Path, graph: &CutGraph, graph_file: &Path, output: &Path) -> Result<()> {
    fs::write(graph_file, &graph.filter)?;
    let mut args = os(&["-y", "-i"]);
    args.push(source.into());
    args.push("-/filter_complex".into());
    args.push(graph_file.into());
    args.extend(os(&[
        "-map",
        &format!("[{VIDEO_LABEL}]"),
        "-map",
        &format!("[{AUDIO_LABEL}]"),
    ]));
    args.extend(os(&[
        "-c:v", "h264_mf", "-b:v", "4M", "-c:a", "aac", "-b:a", "160k",
    ]));
    args.push(output.into());
    run_ffmpeg(args)
}

/// S0-A8: exports the base fixture with 300 cuts and checks length and joins.
fn export_with_cuts(root: &Path) -> Result<Vec<Metric>> {
    let source = root.join("tests/fixtures/fala-base.mp4");
    if !source.is_file() {
        bail!(
            "{} is missing: run `cargo xtask fixtures` first",
            source.display()
        );
    }
    let work = root.join("target/accept/sprint00");
    fs::create_dir_all(&work)?;

    let rate = probe_frame_rate(&source)?;
    let mut keep = Vec::with_capacity(CUTS);
    let mut frame = 0i64;
    for index in 0..CUTS {
        // Keeps 2 to 4 frames, then drops one.
        let length = 2 + (index % 3) as i64;
        keep.push(FrameRange {
            start: frame,
            end: frame + length,
        });
        frame += length + 1;
    }
    let source_frames = count_video_frames(&source)?;
    if frame > source_frames {
        bail!("the fixture has {source_frames} frames, the cut list needs {frame}");
    }

    let graph = build_cut_graph(&keep, rate, SAMPLE_RATE, FADE_SAMPLES)?;
    let output = work.join("cortes-300.mp4");
    render(&source, &graph, &work.join("cortes-300.ffgraph"), &output)?;
    let frames = count_video_frames(&output)?;
    let samples = decode_audio(&output)?;
    let step = worst_join_step(&samples, &graph.joins);

    // Control: the same cuts without fades, to show the measurement can fail.
    let hard = build_cut_graph(&keep, rate, SAMPLE_RATE, 0)?;
    let hard_output = work.join("cortes-300-sem-fade.mp4");
    render(
        &source,
        &hard,
        &work.join("cortes-300-sem-fade.ffgraph"),
        &hard_output,
    )?;
    let hard_step = worst_join_step(&decode_audio(&hard_output)?, &hard.joins);

    let fps = rate.as_rational();
    let samples_per_frame = f64::from(SAMPLE_RATE) * fps.den() as f64 / fps.num() as f64;
    let frame_error = (frames - graph.total_frames).abs();
    let audio_error = (samples.len() as f64 - graph.total_samples as f64).abs() / samples_per_frame;

    Ok(vec![
        Metric {
            id: "S0-A8a".into(),
            description: format!(
                "video length error with {CUTS} cuts ({frames} frames, expected {})",
                graph.total_frames
            ),
            value: frame_error as f64,
            unit: "frames".into(),
            target: "<= 1".into(),
            pass: frame_error <= 1,
            note: None,
        },
        Metric {
            id: "S0-A8b".into(),
            description: format!(
                "audio length error ({} samples, expected {})",
                samples.len(),
                graph.total_samples
            ),
            value: audio_error,
            unit: "frames".into(),
            target: "<= 1".into(),
            pass: audio_error <= 1.0,
            note: None,
        },
        Metric {
            id: "S0-A8c".into(),
            description: format!("worst sample step at the {} joins", graph.joins.len()),
            value: step,
            unit: "of full scale".into(),
            target: format!("<= {JOIN_STEP_LIMIT}"),
            pass: step <= JOIN_STEP_LIMIT,
            note: Some(format!("same cuts without fades: {hard_step:.4}")),
        },
    ])
}

// ---------------------------------------------------------------------------
// P3 / S0-A6: transcription
// ---------------------------------------------------------------------------

const MODEL_FILE: &str = "ggml-small-q5_1.bin";
const WER_LIMIT: f64 = 0.10;

/// Reference transcript written by `cargo xtask fixtures`.
fn reference_transcript(root: &Path) -> Result<String> {
    let manifest = fs::read_to_string(root.join("tests/fixtures/manifest.json"))
        .context("tests/fixtures/manifest.json is missing: run `cargo xtask fixtures` first")?;
    let manifest: serde_json::Value = serde_json::from_str(&manifest)?;
    manifest["transcript"]["text"]
        .as_str()
        .map(str::to_owned)
        .context("the fixture manifest has no transcript text")
}

/// S0-A6: transcribes the fixture stored in a folder with accents and spaces.
fn transcription(root: &Path) -> Result<Vec<Metric>> {
    let model_path = root.join("models").join(MODEL_FILE);
    let model = fs::read(&model_path).with_context(|| {
        format!(
            "{} is missing: see crates/ae-transcribe/models.json",
            model_path.display()
        )
    })?;
    let media = root.join("tests/fixtures/ação e vídeos/fala base.mp4");
    let reference = reference_transcript(root)?;

    // Every step that touches the accented path either succeeds or fails the
    // whole measurement, so reaching the end means zero path errors.
    let pcm = decode_mono_f32(Path::new("ffmpeg"), &media, 0, ae_transcribe::SAMPLE_RATE)?;
    let audio_seconds = pcm.len() as f64 / f64::from(ae_transcribe::SAMPLE_RATE);

    let options = TranscriberOptions {
        use_gpu: cfg!(feature = "vulkan"),
        dtw: Some(whisper_preset()),
    };
    let transcriber = Transcriber::from_model_bytes(&model, options)?;
    let threads = thread::available_parallelism()
        .map_or(4, |count| count.get() / 2)
        .max(1);
    let started = Instant::now();
    let segments = transcriber.transcribe(&pcm, "pt", threads as u16)?;
    let elapsed = started.elapsed().as_secs_f64();

    let hypothesis: Vec<&str> = segments
        .iter()
        .map(|segment| segment.text.as_str())
        .collect();
    let hypothesis = hypothesis.join(" ");
    let wer = crate::wer::word_error_rate(&reference, &hypothesis);
    let dtw_tokens: usize = segments.iter().map(|segment| segment.dtw_tokens).sum();
    let backend = if cfg!(feature = "vulkan") {
        "vulkan"
    } else {
        "cpu"
    };

    let work = root.join("target/accept/sprint00");
    fs::create_dir_all(&work)?;
    fs::write(work.join("transcricao.txt"), format!("{hypothesis}\n"))?;

    Ok(vec![
        Metric {
            id: "S0-A6a".into(),
            description: format!("WER on the TTS fixture ({MODEL_FILE}, {backend})"),
            value: wer,
            unit: "ratio".into(),
            target: format!("<= {WER_LIMIT}"),
            pass: wer <= WER_LIMIT,
            note: Some(format!("{} segments, {dtw_tokens} tokens with DTW time", segments.len())),
        },
        Metric {
            id: "S0-A6b".into(),
            description: "errors with the accented path (decode and transcribe)".into(),
            value: 0.0,
            unit: "errors".into(),
            target: "= 0".into(),
            pass: true,
            note: Some(media.display().to_string()),
        },
        Metric {
            id: "S0-P3-speed".into(),
            description: format!(
                "transcription speed ({audio_seconds:.1} s of audio in {elapsed:.1} s, {threads} threads)"
            ),
            value: audio_seconds / elapsed,
            unit: "x real time".into(),
            target: "informative".into(),
            pass: true,
            note: None,
        },
    ])
}

fn whisper_preset() -> ae_transcribe::DtwModelPreset {
    ae_transcribe::DtwModelPreset::Small
}
