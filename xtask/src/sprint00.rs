//! Acceptance measurements of Sprint 0 (docs/SPRINTS.md).

use std::ffi::OsString;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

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
    metrics.extend(subtitles(root)?);
    metrics.extend(real_app(root)?);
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

    // Failures of the steps that depend on the accented path are counted
    // instead of aborting, so S0-A6b reports what really happened.
    let mut path_errors: Vec<String> = Vec::new();
    if let Err(error) = fs::metadata(&media) {
        path_errors.push(format!("open: {error}"));
    }
    let pcm = decode_mono_f32(Path::new("ffmpeg"), &media, 0, ae_transcribe::SAMPLE_RATE)
        .unwrap_or_else(|error| {
            path_errors.push(format!("decode: {error}"));
            Vec::new()
        });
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
    let segments = transcriber
        .transcribe(&pcm, "pt", threads as u16)
        .unwrap_or_else(|error| {
            path_errors.push(format!("transcribe: {error}"));
            Vec::new()
        });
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
            value: path_errors.len() as f64,
            unit: "errors".into(),
            target: "= 0".into(),
            pass: path_errors.is_empty(),
            note: Some(if path_errors.is_empty() {
                // Forward slashes: the note is copied into Markdown tables.
                media.display().to_string().replace('\\', "/")
            } else {
                path_errors.join("; ")
            }),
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

// ---------------------------------------------------------------------------
// P2 / S0-A5: subtitle engine, native versus WebAssembly
// ---------------------------------------------------------------------------

const SUBTITLE_FONT: &str = "assets/fonts/Poppins-Bold.ttf";
const HD: (u32, u32) = (1920, 1080);
/// Word highlighted in the frame compared between the two targets; the Node
/// script uses the same one.
const REFERENCE_WORD: usize = 3;
const WASM_FRAMES: u32 = 200;
const PIXEL_DIFF_LIMIT: f64 = 0.005;
const WASM_FRAME_LIMIT_MS: f64 = 8.0;
const OVERLAY_FRAMES: u32 = 150;

fn subtitles(root: &Path) -> Result<Vec<Metric>> {
    let work = root.join("target/accept/sprint00");
    fs::create_dir_all(&work)?;
    let font = fs::read(root.join(SUBTITLE_FONT)).context("subtitle font is missing")?;
    let mut engine = ae_subtitles::Engine::new([font]);

    // Native reference frame and native time per frame.
    let mut canvas = ae_subtitles::Canvas::new(HD.0, HD.1);
    engine.render(
        &ae_subtitles::demo::block(&canvas, Some(REFERENCE_WORD)),
        &mut canvas,
    );
    let native = canvas.pixels().to_vec();
    let started = Instant::now();
    for frame in 0..WASM_FRAMES as usize {
        canvas.clear();
        let word = Some(frame % ae_subtitles::demo::WORDS.len());
        engine.render(&ae_subtitles::demo::block(&canvas, word), &mut canvas);
    }
    let native_ms = started.elapsed().as_secs_f64() * 1000.0 / f64::from(WASM_FRAMES);

    // The same frame from the WebAssembly build, run in V8.
    let status = Command::new(env!("CARGO"))
        .args(["build", "--quiet", "--release", "-p", "ae-subtitles"])
        .args(["--target", "wasm32-unknown-unknown"])
        .current_dir(root)
        .status()
        .context("failed to start cargo")?;
    if !status.success() {
        bail!("the wasm build of ae-subtitles failed");
    }
    let wasm_frame = work.join("legenda-wasm.rgba");
    let output = Command::new("node")
        .arg(root.join("xtask/scripts/subtitle-wasm.mjs"))
        .arg(root.join("target/wasm32-unknown-unknown/release/ae_subtitles.wasm"))
        .arg(root.join(SUBTITLE_FONT))
        .args([HD.0.to_string(), HD.1.to_string(), WASM_FRAMES.to_string()])
        .arg(&wasm_frame)
        .output()
        .context("failed to run node")?;
    if !output.status.success() {
        bail!(
            "the wasm run failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let timing: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    let wasm_ms = timing["mean_ms"].as_f64().context("missing mean_ms")?;
    let wasm_p95 = timing["p95_ms"].as_f64().context("missing p95_ms")?;

    let wasm = fs::read(&wasm_frame)?;
    if wasm.len() != native.len() {
        bail!(
            "frame sizes differ: native {} bytes, wasm {} bytes",
            native.len(),
            wasm.len()
        );
    }
    let pixels = native.len() / 4;
    let different = native
        .chunks_exact(4)
        .zip(wasm.chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count();
    // Pixels with ink in either image. The ratio is taken over these and not
    // over the whole frame, which is mostly transparent and would hide a
    // large difference in the text itself.
    let drawn = native
        .chunks_exact(4)
        .zip(wasm.chunks_exact(4))
        .filter(|(a, b)| a[3] > 0 || b[3] > 0)
        .count();
    let diff = if drawn == 0 {
        1.0
    } else {
        different as f64 / drawn as f64
    };

    let mut metrics = vec![
        Metric {
            id: "S0-A5a".into(),
            description: format!(
                "drawn pixels that differ between native and wasm at {}x{}",
                HD.0, HD.1
            ),
            value: diff,
            unit: "ratio".into(),
            target: format!("<= {PIXEL_DIFF_LIMIT}"),
            pass: diff <= PIXEL_DIFF_LIMIT,
            note: Some(format!(
                "{different} of {drawn} drawn pixels differ ({pixels} pixels in the frame)"
            )),
        },
        Metric {
            id: "S0-A5b".into(),
            description: format!(
                "wasm time per {}x{} frame, mean of {WASM_FRAMES}",
                HD.0, HD.1
            ),
            value: wasm_ms,
            unit: "ms".into(),
            target: format!("<= {WASM_FRAME_LIMIT_MS}"),
            pass: wasm_ms <= WASM_FRAME_LIMIT_MS,
            note: Some(format!("p95 {wasm_p95:.2} ms; native {native_ms:.2} ms")),
        },
    ];
    metrics.push(overlay_through_pipe(root, &work, &mut engine)?);
    Ok(metrics)
}

/// Width and height of the first video stream.
fn probe_size(media: &Path) -> Result<(u32, u32)> {
    let output = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0"])
        .args(["-show_entries", "stream=width,height", "-of", "csv=p=0"])
        .arg(media)
        .output()
        .context("failed to run ffprobe")?;
    let text = String::from_utf8_lossy(&output.stdout);
    let (width, height) = text
        .trim()
        .split_once(',')
        .context("unexpected video size")?;
    Ok((width.parse()?, height.parse()?))
}

/// Export strategy test: subtitle frames rendered natively and sent to FFmpeg
/// as raw RGBA through a pipe, composited with `overlay`.
fn overlay_through_pipe(
    root: &Path,
    work: &Path,
    engine: &mut ae_subtitles::Engine,
) -> Result<Metric> {
    let source = root.join("tests/fixtures/fala-base.mp4");
    let (width, height) = probe_size(&source)?;
    let rate = probe_frame_rate(&source)?.as_rational();
    let output = work.join("legenda-sobreposta.mp4");
    let errors = fs::File::create(work.join("legenda-sobreposta.stderr.txt"))?;

    let mut ffmpeg = Command::new("ffmpeg")
        .args(["-hide_banner", "-nostats", "-loglevel", "error", "-y", "-i"])
        .arg(&source)
        .args(["-f", "rawvideo", "-pix_fmt", "rgba"])
        .args(["-video_size", &format!("{width}x{height}")])
        .args([
            "-framerate",
            &format!("{}/{}", rate.num(), rate.den()),
            "-i",
            "pipe:0",
        ])
        .args([
            "-filter_complex",
            "[0:v][1:v]overlay=shortest=1[v]",
            "-map",
            "[v]",
        ])
        .args([
            "-map",
            "0:a:0",
            "-shortest",
            "-c:v",
            "h264_mf",
            "-b:v",
            "4M",
            "-c:a",
            "aac",
        ])
        .arg(&output)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(errors)
        .spawn()
        .context("failed to start ffmpeg")?;
    let mut pipe = ffmpeg.stdin.take().context("ffmpeg stdin is missing")?;

    let mut canvas = ae_subtitles::Canvas::new(width, height);
    let mut reference = Vec::new();
    let started = Instant::now();
    for frame in 0..OVERLAY_FRAMES {
        canvas.clear();
        // One word every five frames, like a karaoke highlight.
        let word = (frame / 5) as usize % ae_subtitles::demo::WORDS.len();
        engine.render(&ae_subtitles::demo::block(&canvas, Some(word)), &mut canvas);
        if frame == 0 {
            reference = canvas.pixels().to_vec();
        }
        pipe.write_all(canvas.pixels())
            .context("ffmpeg closed the subtitle pipe")?;
    }
    drop(pipe);
    let status = ffmpeg.wait()?;
    let elapsed = started.elapsed().as_secs_f64();
    if !status.success() {
        bail!(
            "the overlay export failed: see {}",
            work.join("legenda-sobreposta.stderr.txt").display()
        );
    }

    // The first output frame must show the white text where the overlay had it.
    let frames = count_video_frames(&output)?;
    let decoded = Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(&output)
        .args([
            "-frames:v",
            "1",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "pipe:1",
        ])
        .output()
        .context("failed to run ffmpeg")?;
    let (mut text_pixels, mut bright) = (0u32, 0u32);
    for (overlay, video) in reference
        .chunks_exact(4)
        .zip(decoded.stdout.chunks_exact(3))
    {
        if overlay == [255, 255, 255, 255] {
            text_pixels += 1;
            bright += u32::from(video.iter().all(|&channel| channel >= 200));
        }
    }
    let visible = if text_pixels == 0 {
        0.0
    } else {
        f64::from(bright) / f64::from(text_pixels)
    };
    let fps = f64::from(OVERLAY_FRAMES) / elapsed;

    Ok(Metric {
        id: "S0-P2-overlay".into(),
        description: format!(
            "text pixels visible after a raw RGBA pipe overlay at {width}x{height}"
        ),
        value: visible,
        unit: "ratio".into(),
        target: ">= 0.95".into(),
        pass: visible >= 0.95 && frames == i64::from(OVERLAY_FRAMES),
        note: Some(format!(
            "{frames} frames written (expected {OVERLAY_FRAMES}); {fps:.0} fps including encode"
        )),
    })
}

// ---------------------------------------------------------------------------
// The real app: base layout (S0-A2), data folder and preview jumps (P1 / S0-A4)
// ---------------------------------------------------------------------------

const PROBE_TIMEOUT: Duration = Duration::from_secs(420);
const PROBE_JUMPS: usize = 50;
const PROBE_FRAME_US: f64 = 1_000_000.0 / 30.0;

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProbeJump {
    delay_frames: f64,
    resumed_us: f64,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProbeSegment {
    start_us: f64,
    end_us: f64,
}

/// What the preview probe wrote: the cut lists the player of the app went
/// over, and what it did at each jump.
#[derive(serde::Deserialize)]
pub(crate) struct PreviewReport {
    pub segments: Vec<ProbeSegment>,
    pub jumps: Vec<ProbeJump>,
    /// The list with kept pieces of one and two frames.
    pub short_segments: Vec<ProbeSegment>,
    pub short_jumps: Vec<ProbeJump>,
    /// The list with cuts of about twenty seconds, played only on a media
    /// long enough for it.
    pub long_segments: Vec<ProbeSegment>,
    pub long_jumps: Vec<ProbeJump>,
}

/// How the jumps over one cut list went.
pub(crate) struct Jumps {
    pub total: usize,
    /// Resumed on the right frame, at most one frame early or late.
    pub on_time: usize,
    pub wrong_frame: usize,
    pub earliest: f64,
    pub latest: f64,
}

impl Jumps {
    pub(crate) fn ratio(&self) -> f64 {
        self.on_time as f64 / self.total as f64
    }
}

/// Compares what `requestVideoFrameCallback` saw at each jump with the cut
/// list. After the last frame of a piece, the second frame presented must be
/// the second kept frame that follows it, two frames later: a frame of the
/// cut on screen, or a kept frame skipped, gives a different one.
pub(crate) fn judge_jumps(segments: &[ProbeSegment], jumps: &[ProbeJump]) -> Result<Jumps> {
    if jumps.is_empty() || jumps.len() + 1 != segments.len() {
        bail!(
            "the app reported {} jumps over {} pieces",
            jumps.len(),
            segments.len()
        );
    }
    let frames = |segment: &ProbeSegment| {
        let count = ((segment.end_us - segment.start_us) / PROBE_FRAME_US).round() as usize;
        let start = segment.start_us;
        (0..count).map(move |index| start + index as f64 * PROBE_FRAME_US)
    };
    let mut judged = Jumps {
        total: jumps.len(),
        on_time: 0,
        wrong_frame: 0,
        earliest: f64::MAX,
        latest: f64::MIN,
    };
    for (index, jump) in jumps.iter().enumerate() {
        let expected = segments[index + 1..]
            .iter()
            .flat_map(frames)
            .nth(1)
            .context("the cut list ends with a piece of a single frame")?;
        judged.earliest = judged.earliest.min(jump.delay_frames);
        judged.latest = judged.latest.max(jump.delay_frames);
        let right_frame = (jump.resumed_us - expected).abs() < PROBE_FRAME_US / 2.0;
        judged.wrong_frame += usize::from(!right_frame);
        // Early is as wrong as late: it would cut the last frame short.
        judged.on_time += usize::from(right_frame && jump.delay_frames.abs() <= 1.0);
    }
    Ok(judged)
}

/// Starts the app on `media` in the preview probe: its player goes over the
/// probe cut lists and every jump is measured.
pub(crate) fn preview_probe(
    root: &Path,
    data: &Path,
    report: &Path,
    media: &Path,
) -> Result<PreviewReport> {
    let text = run_probe(root, data, report, Some(("PARECEREDIT_PROBE_MEDIA", media)))?;
    Ok(serde_json::from_str(&text)?)
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct LayoutReport {
    navigation_label: String,
    navigation_items: Vec<String>,
    topbar_label: String,
    heading: String,
    panel_label: String,
    timeline_label: String,
}

/// Builds the desktop app in debug mode, without the installer.
pub(crate) fn build_app(root: &Path) -> Result<()> {
    let log = fs::File::create(root.join("logs/accept-tauri-build.log"))?;
    let status = crate::util::shim("pnpm")
        .args([
            "-C",
            "apps/desktop",
            "tauri",
            "build",
            "--debug",
            "--no-bundle",
            "--features",
            "probes",
        ])
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .status()
        .context("failed to start pnpm")?;
    if !status.success() {
        bail!("the app build failed: see logs/accept-tauri-build.log");
    }
    Ok(())
}

/// Empty folders that stand for `%LOCALAPPDATA%` and `%APPDATA%` during an
/// accept run, under `work`. The app then starts from nothing every time (no
/// cache, no recent projects), the user's own data is left alone, and
/// everything found there afterwards was written by the app.
pub(crate) fn fresh_app_data(work: &Path) -> Result<PathBuf> {
    let data = work.join("appdata");
    if data.exists() {
        fs::remove_dir_all(&data)?;
    }
    fs::create_dir_all(data.join("Local"))?;
    fs::create_dir_all(data.join("Roaming"))?;
    Ok(data)
}

/// The built app, set to keep its data under `data` (see `fresh_app_data`)
/// and with no probe selected.
pub(crate) fn app_command(root: &Path, data: &Path) -> Result<Command> {
    let mut command = Command::new(root.join("target/debug/pareceredit.exe"));
    command
        .env("LOCALAPPDATA", data.join("Local"))
        .env("APPDATA", data.join("Roaming"))
        .env_remove("PARECEREDIT_PROBE_REPORT")
        .env_remove("PARECEREDIT_PROBE_MEDIA")
        .env_remove("PARECEREDIT_PROBE_FLOW")
        .env_remove("PARECEREDIT_PROBE_MODEL")
        .env_remove("PARECEREDIT_PROBE_CAPTIONS")
        .env_remove("PARECEREDIT_PROBE_STRESS")
        .stdin(Stdio::null());
    Ok(command)
}

/// Starts the app in probe mode and returns the report it wrote before
/// closing itself. `input` is the variable that selects the probe and the
/// media file it works on; without it the app runs the layout probe.
pub(crate) fn run_probe(
    root: &Path,
    data: &Path,
    report: &Path,
    input: Option<(&str, &Path)>,
) -> Result<String> {
    let vars: Vec<(&str, &std::ffi::OsStr)> = input
        .iter()
        .map(|&(variable, media)| (variable, media.as_os_str()))
        .collect();
    run_probe_with(root, data, report, &vars)
}

/// [`run_probe`] with any number of probe variables.
pub(crate) fn run_probe_with(
    root: &Path,
    data: &Path,
    report: &Path,
    vars: &[(&str, &std::ffi::OsStr)],
) -> Result<String> {
    if report.exists() {
        fs::remove_file(report)?;
    }
    let mut command = app_command(root, data)?;
    command.env("PARECEREDIT_PROBE_REPORT", report);
    for (variable, value) in vars {
        command.env(variable, value);
    }
    let mut app = command.spawn().context("failed to start the app")?;
    let started = Instant::now();
    while app.try_wait()?.is_none() {
        if started.elapsed() > PROBE_TIMEOUT {
            let _ = app.kill();
            let _ = app.wait();
            bail!(
                "the app did not finish the probe in {} s",
                PROBE_TIMEOUT.as_secs()
            );
        }
        thread::sleep(Duration::from_millis(200));
    }
    fs::read_to_string(report).context("the app closed without writing the probe report")
}

/// Number of files under `dir`.
pub(crate) fn count_files(dir: &Path) -> usize {
    let mut count = 0;
    let mut pending = vec![dir.to_path_buf()];
    while let Some(current) = pending.pop() {
        let Ok(entries) = fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else {
                count += 1;
            }
        }
    }
    count
}

fn real_app(root: &Path) -> Result<Vec<Metric>> {
    let work = root.join("target/accept/sprint00");
    fs::create_dir_all(&work)?;
    build_app(root)?;

    let data = fresh_app_data(&work)?;
    let real = RealData::snapshot();
    let layout = run_probe(root, &data, &work.join("layout.json"), None)?;
    let media = root.join("tests/fixtures/ação e vídeos/fala base.mp4");
    let preview = preview_probe(root, &data, &work.join("previa-pulos.json"), &media)?;

    Ok(vec![
        layout_metric(root, &layout)?,
        data_folder_metric("S0-INV-dados", &data, &real),
        jumps_metric(&preview)?,
    ])
}

/// S0-A2: the built app opened a window and rendered the base layout with the
/// texts of the pt-BR catalogue.
fn layout_metric(root: &Path, report: &str) -> Result<Metric> {
    let layout: LayoutReport = serde_json::from_str(report)?;
    let catalogue = fs::read_to_string(root.join("apps/desktop/src/i18n/locales/pt-BR.json"))?;
    let catalogue: serde_json::Value = serde_json::from_str(&catalogue)?;
    let text = |pointer: &str| catalogue.pointer(pointer).and_then(|value| value.as_str());

    let sections = [
        "home",
        "projects",
        "media",
        "templates",
        "recipes",
        "history",
        "settings",
    ];
    let items: Vec<&str> = sections
        .iter()
        .filter_map(|section| text(&format!("/nav/{section}")))
        .collect();
    let checks = [
        (
            "navigation",
            Some(layout.navigation_label.as_str()) == text("/nav/label"),
        ),
        (
            "sidebar items",
            items.len() == sections.len() && layout.navigation_items == items,
        ),
        (
            "top bar",
            Some(layout.topbar_label.as_str()) == text("/topbar/label"),
        ),
        (
            "heading",
            Some(layout.heading.as_str()) == text("/sections/home/title"),
        ),
        (
            "right panel",
            Some(layout.panel_label.as_str()) == text("/panel/label"),
        ),
        (
            "timeline",
            Some(layout.timeline_label.as_str()) == text("/timeline/label"),
        ),
    ];
    let missing: Vec<&str> = checks
        .iter()
        .filter(|(_, found)| !found)
        .map(|(name, _)| *name)
        .collect();
    let found = checks.len() - missing.len();

    Ok(Metric {
        id: "S0-A2".into(),
        description: "base layout regions found in the window of the built app".into(),
        value: found as f64,
        unit: format!("of {}", checks.len()),
        target: format!("= {}", checks.len()),
        pass: missing.is_empty(),
        note: Some(if missing.is_empty() {
            format!(
                "{} sidebar items, texts match pt-BR.json",
                layout.navigation_items.len()
            )
        } else {
            format!("missing or wrong: {}", missing.join(", "))
        }),
    })
}

/// Folder of the app inside `%LOCALAPPDATA%` and `%APPDATA%`.
const DATA_FOLDER: &str = "ParecerEdit";
/// Folder Tauri would use by default: named after the app identifier.
const IDENTIFIER_FOLDER: &str = "com.pareceredit.app";

/// The user's real `%LOCALAPPDATA%` and `%APPDATA%` as they were before the
/// app ran. The app is pointed elsewhere, but only through the environment:
/// a library that asks Windows for the folders directly would still land here.
pub(crate) struct RealData {
    folders: Vec<(PathBuf, std::collections::BTreeSet<String>)>,
    started: SystemTime,
}

fn top_level_names(dir: &Path) -> std::collections::BTreeSet<String> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect()
}

/// Number of files under `dir` written at or after `since`.
fn files_written_since(dir: &Path, since: SystemTime) -> usize {
    let mut count = 0;
    let mut pending = vec![dir.to_path_buf()];
    while let Some(current) = pending.pop() {
        let Ok(entries) = fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else if entry
                .metadata()
                .and_then(|data| data.modified())
                .is_ok_and(|at| at >= since)
            {
                count += 1;
            }
        }
    }
    count
}

impl RealData {
    pub(crate) fn snapshot() -> Self {
        let folders = ["LOCALAPPDATA", "APPDATA"]
            .iter()
            .filter_map(|name| std::env::var_os(name).map(PathBuf::from))
            .map(|dir| {
                let names = top_level_names(&dir);
                (dir, names)
            })
            .collect();
        Self {
            folders,
            started: SystemTime::now(),
        }
    }

    /// What appeared in the real folders since the snapshot that can be
    /// attributed to the app: files written in its own folders, and entries
    /// that did not exist. Other programs also create entries there, so a
    /// name listed here must be checked by hand before blaming the app.
    fn strays(&self) -> Vec<String> {
        let mut strays = Vec::new();
        for (dir, before) in &self.folders {
            for name in top_level_names(dir) {
                let ours = name == DATA_FOLDER || name == IDENTIFIER_FOLDER;
                let written = if ours {
                    files_written_since(&dir.join(&name), self.started)
                } else {
                    0
                };
                if written > 0 {
                    strays.push(format!("real {name} ({written} files written)"));
                } else if !before.contains(&name) {
                    strays.push(format!("real {name} (new entry)"));
                }
            }
        }
        strays
    }
}

/// Invariant: nothing is written to `%LOCALAPPDATA%` or `%APPDATA%` outside
/// `ParecerEdit`. Tauri's default would put the WebView2 data in a folder
/// named after the app identifier.
///
/// `data` started empty (`fresh_app_data`) and only the app was pointed at
/// it, so any other entry in it is the app's doing. The WebView2 profile
/// must be inside it, and the user's real folders (`real`) must show nothing
/// from the app: that catches a write that ignores the environment.
pub(crate) fn data_folder_metric(id: &str, data: &Path, real: &RealData) -> Metric {
    let mut strays = real.strays();
    for base in ["Local", "Roaming"] {
        let entries = fs::read_dir(data.join(base)).into_iter().flatten();
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name != DATA_FOLDER {
                strays.push(format!("{base}/{name}"));
            }
        }
    }
    let product = data.join("Local").join(DATA_FOLDER);
    let inside = count_files(&product);
    let webview = product.join("webview/EBWebView").is_dir();
    Metric {
        id: id.into(),
        description: "entries the app created in %LOCALAPPDATA% and %APPDATA% outside ParecerEdit"
            .into(),
        value: strays.len() as f64,
        unit: "entries".into(),
        target: "= 0".into(),
        pass: strays.is_empty() && inside > 0 && webview,
        note: Some(if !strays.is_empty() {
            format!("outside ParecerEdit: {}", strays.join(", "))
        } else if !webview {
            "the WebView2 profile is not under ParecerEdit/webview".into()
        } else {
            format!(
                "{inside} files under ParecerEdit, WebView2 profile included; the folders \
                 started empty and the user's real folders were left untouched"
            )
        }),
    }
}

/// S0-A4: the jumps of the player of the app over the cut list of the proof
/// P1, with the media served through `stream://`.
fn jumps_metric(report: &PreviewReport) -> Result<Metric> {
    let jumps = judge_jumps(&report.segments, &report.jumps)?;
    if jumps.total != PROBE_JUMPS {
        bail!(
            "expected {PROBE_JUMPS} jumps, the app reported {}",
            jumps.total
        );
    }
    Ok(Metric {
        id: "S0-A4".into(),
        description: format!(
            "jumps resumed within 1 frame, of {PROBE_JUMPS} (WebView2, stream://)"
        ),
        value: jumps.ratio(),
        unit: "ratio".into(),
        target: ">= 0.95".into(),
        pass: jumps.ratio() >= 0.95,
        note: Some(format!(
            "delay from {:.2} to {:.2} frames; {} jumps resumed on the wrong frame; cuts of 3, \
             7, 11 and 15 frames; player of the app",
            jumps.earliest, jumps.latest, jumps.wrong_frame
        )),
    })
}
