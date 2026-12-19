//! The transitions of the sequence in its export, measured by the rules of
//! ADR 0030, items 15 to 17 (S16-A1, S16-A2 without its clock, S16-A3):
//!
//! - **S16-A1:** each window, found as the frames that differ from the pure
//!   colours of its clips, starts and ends on its frame ± 1; every frame of
//!   it is within 8% of the formula of item 9a; the middle of the black has
//!   a luma under 20. Controls: without transitions there is no window, and
//!   without the handle of the first video its side stays red, not orange.
//! - **S16-A2:** with and without transitions, the same frames; out of the
//!   windows, a mean difference per pixel of at most 1%; the export counts
//!   the frames it encodes once (the clips) and twice (the windows).
//! - **S16-A3:** the residual of an 8th-order high-pass at 10 kHz (item 17,
//!   amended) under −50 dB from the peak in and around every window; no
//!   50 ms window of the dissolve with handles 3 dB under the median before
//!   it; the tone of the missing handle under −60 dB by Goertzel. Control: a
//!   dry cut between the same tones, through the same AAC, goes above −50 dB.
//!
//! It prints `METRIC s16a1`, `s16a2` and `s16a3` lines that
//! `cargo xtask accept --sprint 16` reads.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use ae_batch::{export_sequence, Environment};
use ae_core::ops::SourceRange;
use ae_core::sequence::{Transition, TransitionKind};
use ae_core::time::Micros;
use ae_effects::Catalog;
use ae_export::{ExportPreset, ExportSettings};
use ae_media::{available_h264_encoders, classify, probe};
use ae_store::{fast_hash, NewAsset, ProjectStore};
use ae_tasks::CancelToken;
use ae_transcribe::ModelStore;

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("transições")
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn require_h264() -> bool {
    if available_h264_encoders(Path::new("ffmpeg")).is_empty() {
        assert!(
            std::env::var_os("AE_REQUIRE_H264").is_none(),
            "no H.264 encoder available, and AE_REQUIRE_H264 asks for a real export"
        );
        eprintln!("skipped: no H.264 encoder available");
        return false;
    }
    true
}

/// A video of solid colours at 30 fps, `(colour, seconds)` one after the
/// other, with a steady tone of `hz`, imported into `store`.
fn import(store: &mut ProjectStore, path: &Path, colours: &[(&str, u32)], hz: u32) {
    let seconds: u32 = colours.iter().map(|(_, seconds)| seconds).sum();
    let mut graph = String::new();
    for (index, (colour, seconds)) in colours.iter().enumerate() {
        graph.push_str(&format!(
            "color=c={colour}:s=320x240:r=30:d={seconds}[c{index}];"
        ));
    }
    for index in 0..colours.len() {
        graph.push_str(&format!("[c{index}]"));
    }
    graph.push_str(&format!(
        "concat=n={}:v=1:a=0,format=yuv420p[v]",
        colours.len()
    ));
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-filter_complex", &graph])
        .args(["-f", "lavfi", "-i"])
        .arg(format!(
            "sine=frequency={hz}:sample_rate=48000:duration={seconds}"
        ))
        .args(["-map", "[v]", "-map", "0:a"])
        .args(["-c:v", "libx264", "-qp", "0", "-c:a", "pcm_s16le"])
        .arg(path)
        .status()
        .unwrap();
    assert!(status.success());
    let info = probe(Path::new("ffprobe"), path).unwrap();
    let flags = classify(&info, path);
    store
        .add_asset(NewAsset {
            original_path: &path.to_string_lossy(),
            fast_hash: &fast_hash(path).unwrap(),
            probe: &info,
            flags,
        })
        .unwrap();
}

fn at(seconds: f64) -> Micros {
    Micros((seconds * 1e6).round() as i64)
}

/// The sequence of S16-A1 (ADR 0030, item 15): four clips of 2 s, with a
/// dissolve with real handles, a dissolve with none and a black. With
/// `handle` false, the first video ends where its clip does: the control
/// of the handle.
fn project(dir: &Path, transitions: bool, handle: bool) -> ProjectStore {
    let mut store =
        ProjectStore::create(&dir.join("projeto.autoedit"), "Transições", "test").unwrap();
    let first: &[(&str, u32)] = if handle {
        &[("red", 2), ("orange", 2)]
    } else {
        &[("red", 2)]
    };
    import(&mut store, &dir.join("vermelho e laranja.mkv"), first, 1000);
    import(&mut store, &dir.join("verde.mkv"), &[("green", 3)], 1700);
    import(&mut store, &dir.join("azul.mkv"), &[("blue", 3)], 2500);
    import(
        &mut store,
        &dir.join("amarelo ação.mkv"),
        &[("yellow", 3)],
        3300,
    );
    ae_sequence::assemble(&mut store).unwrap();
    let clips: Vec<_> = ae_sequence::Sequence::read(&store)
        .unwrap()
        .clips
        .iter()
        .map(|clip| clip.id)
        .collect();
    // The first clip ends where its video turns orange; the second ends with
    // its video and the third starts with its own.
    let ranges = [(0.0, 2.0), (1.0, 3.0), (0.0, 2.0), (1.0, 3.0)];
    for (&id, (start, end)) in clips.iter().zip(ranges) {
        ae_sequence::trim(&mut store, id, SourceRange::new(at(start), at(end))).unwrap();
    }
    if transitions {
        let kinds = [
            TransitionKind::Dissolve,
            TransitionKind::Dissolve,
            TransitionKind::Black,
        ];
        for (&id, kind) in clips.iter().skip(1).zip(kinds) {
            let transition = Transition {
                kind,
                duration: Micros(500_000),
            };
            ae_sequence::set_transition(&mut store, id, transition).unwrap();
        }
    }
    store
}

fn export(dir: &Path, store: &ProjectStore, output: &Path) -> ae_batch::SequenceExported {
    let encoders = available_h264_encoders(Path::new("ffmpeg"));
    let models = ModelStore::new(dir.join("modelos"));
    let sounds = Catalog::load(&dir.join("biblioteca"), &dir.join("importados")).unwrap();
    let env = Environment {
        ffmpeg: Path::new("ffmpeg"),
        ffprobe: Path::new("ffprobe"),
        cache: &dir.join("cache"),
        models: &models,
        fonts: &[],
        encoders: &encoders,
        use_gpu: false,
        sounds: &sounds,
        luts: &dir.join("luts"),
    };
    export_sequence(
        store,
        output,
        ExportSettings {
            preset: ExportPreset::Original,
            ..ExportSettings::default()
        },
        &env,
        &CancelToken::new(),
        |_| {},
    )
    .unwrap()
}

/// The mean colour of a central 32 × 32 crop of every frame of `file`.
fn colours(file: &Path) -> Vec<[f64; 3]> {
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(file)
        .args([
            "-vf",
            "crop=32:32:(iw-32)/2:(ih-32)/2,scale=1:1:flags=area,format=rgb24",
            "-f",
            "rawvideo",
            "-",
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    output
        .stdout
        .chunks_exact(3)
        .map(|pixel| [pixel[0].into(), pixel[1].into(), pixel[2].into()])
        .collect()
}

fn mix(a: [f64; 3], b: [f64; 3], p: f64) -> [f64; 3] {
    [0, 1, 2].map(|channel| a[channel] * (1.0 - p) + b[channel] * p)
}

/// Every channel within 8% of 255 (ADR 0030, item 15).
fn near(found: [f64; 3], expected: [f64; 3]) -> bool {
    (0..3).all(|channel| (found[channel] - expected[channel]).abs() <= 0.08 * 255.0)
}

/// Every channel within `tolerance` of 255.
fn within(found: [f64; 3], expected: [f64; 3], tolerance: f64) -> bool {
    (0..3).all(|channel| (found[channel] - expected[channel]).abs() <= tolerance * 255.0)
}

/// The whole picture of every frame of `file`, RGB.
fn pictures(file: &Path) -> Vec<Vec<u8>> {
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(file)
        .args(["-vf", "format=rgb24", "-f", "rawvideo", "-"])
        .output()
        .unwrap();
    assert!(output.status.success());
    output
        .stdout
        .chunks_exact(320 * 240 * 3)
        .map(<[u8]>::to_vec)
        .collect()
}

const RATE: usize = 48_000;

/// The sound of `file`, one channel at 48 kHz.
fn sound(file: &Path) -> Vec<f64> {
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(file)
        .args(["-vn", "-ac", "1", "-ar", "48000", "-f", "f32le", "-"])
        .output()
        .unwrap();
    assert!(output.status.success());
    output
        .stdout
        .chunks_exact(4)
        .map(|bytes| f64::from(f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])))
        .collect()
}

/// Two 4th-order Butterworth high-passes at 10 kHz in a row, four biquads
/// (the filter of S15-A2 moved above the tones, ADR 0030, item 17): the
/// tone of 3.3 kHz falls about 77 dB. Run from the first sample.
fn high_pass(input: &[f64]) -> Vec<f64> {
    let mut out = input.to_vec();
    let q = [0.541_196_100_146_197, 1.306_562_964_876_376_7];
    for q in q.into_iter().chain(q) {
        let w = 2.0 * std::f64::consts::PI * 10_000.0 / RATE as f64;
        let (sin, cos) = w.sin_cos();
        let alpha = sin / (2.0 * q);
        let a0 = 1.0 + alpha;
        let (b0, b1, b2) = (
            (1.0 + cos) / 2.0 / a0,
            -(1.0 + cos) / a0,
            (1.0 + cos) / 2.0 / a0,
        );
        let (a1, a2) = (-2.0 * cos / a0, (1.0 - alpha) / a0);
        let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
        for value in &mut out {
            let x = *value;
            let y = b0 * x + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
            (x2, x1, y2, y1) = (x1, x, y1, y);
            *value = y;
        }
    }
    out
}

fn sample(seconds: f64) -> usize {
    (seconds * RATE as f64).round() as usize
}

fn db(ratio: f64) -> f64 {
    20.0 * ratio.max(1e-12).log10()
}

/// The amplitude of the tone of `hz` in `samples`, by Goertzel over a Hann
/// window.
fn goertzel(samples: &[f64], hz: f64) -> f64 {
    let n = samples.len() as f64;
    let w = 2.0 * std::f64::consts::PI * hz / RATE as f64;
    let coefficient = 2.0 * w.cos();
    let (mut s1, mut s2) = (0.0, 0.0);
    for (index, value) in samples.iter().enumerate() {
        let hann = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * index as f64 / (n - 1.0)).cos();
        let s0 = value * hann + coefficient * s1 - s2;
        (s2, s1) = (s1, s0);
    }
    let power = s1 * s1 + s2 * s2 - coefficient * s1 * s2;
    // A Hann window keeps half the amplitude: |X| = A·N/4.
    4.0 * power.max(0.0).sqrt() / n
}

fn rms(samples: &[f64]) -> f64 {
    (samples.iter().map(|value| value * value).sum::<f64>() / samples.len() as f64).sqrt()
}

/// A dry cut between the tones of 1 kHz and 1.7 kHz at 1.0003 s, in the
/// middle of a period, through AAC as the export: the control of S16-A3.
fn dry_cut(dir: &Path) -> Vec<f64> {
    let file = dir.join("corte seco.m4a");
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("aevalsrc='0.125*if(lt(t,1.0003),sin(2*PI*1000*t),sin(2*PI*1700*t))':s=48000:d=2")
        .args(["-c:a", "aac", "-b:a", "192k"])
        .arg(&file)
        .status()
        .unwrap();
    assert!(status.success());
    sound(&file)
}

/// The cuts of the sequence, in frames: 4 clips of 60.
const CUTS: [usize; 3] = [60, 120, 180];
/// The window of each transition: 7 frames before the cut, 8 after.
const BEFORE: usize = 7;
const LENGTH: usize = 15;

/// The first frame that is not the pure colour of the clip leaving and the
/// last that is not the pure colour of the clip coming in, within 15 frames
/// of `cut`; `None` when every frame is pure.
fn window_ends(frames: &[[f64; 3]], cut: usize) -> (Option<usize>, Option<usize>) {
    let (leaving, coming) = (frames[cut - 20], frames[cut + 20]);
    let range = cut - 15..cut + 15;
    let pure = |frame: [f64; 3], colour: [f64; 3]| within(frame, colour, 0.02);
    let start = range.clone().find(|&index| !pure(frames[index], leaving));
    let end = range.rev().find(|&index| !pure(frames[index], coming));
    (start, end.filter(|&end| end >= cut))
}

#[test]
fn the_transitions_in_the_export() {
    if !require_h264() {
        return;
    }
    let with_dir = scratch("com transições");
    let without_dir = scratch("sem transições");
    let no_handle_dir = scratch("sem alça");
    let with_file = with_dir.join("com transições.mp4");
    let without_file = without_dir.join("sem transições.mp4");
    let no_handle_file = no_handle_dir.join("sem alça.mp4");
    let exported = export(&with_dir, &project(&with_dir, true, true), &with_file);
    let plain = export(
        &without_dir,
        &project(&without_dir, false, true),
        &without_file,
    );
    export(
        &no_handle_dir,
        &project(&no_handle_dir, true, false),
        &no_handle_file,
    );

    // ---- S16-A1
    let frames = colours(&with_file);
    let (red, green, blue, yellow) = (frames[20], frames[100], frames[160], frames[230]);
    // The orange of the handle of the first clip, from its video.
    let orange = colours(&with_dir.join("vermelho e laranja.mkv"))[90];
    let expected = |transition: usize, k: usize| -> [f64; 3] {
        let p = (k as f64 + 0.5) / LENGTH as f64;
        match transition {
            // T1: red before the cut, then the orange of its handle; green in.
            0 => mix(if k < BEFORE { red } else { orange }, green, p),
            // T2: no handle on either side, the frame held.
            1 => mix(green, blue, p),
            // T3: blue goes dark up to the cut, yellow comes out of it.
            _ if k < BEFORE => mix(blue, [0.0; 3], (k as f64 + 0.5) / BEFORE as f64),
            _ => mix(
                [0.0; 3],
                yellow,
                ((k - BEFORE) as f64 + 0.5) / (LENGTH - BEFORE) as f64,
            ),
        }
    };
    let mut ends = Vec::new();
    let mut formula_ok = 0;
    let mut worst_formula = 0.0_f64;
    for (transition, &cut) in CUTS.iter().enumerate() {
        let (start, end) = window_ends(&frames, cut);
        ends.push((start, end));
        for k in 0..LENGTH {
            let frame = frames[cut - BEFORE + k];
            let want = expected(transition, k);
            let off = (0..3)
                .map(|channel| (frame[channel] - want[channel]).abs() / 255.0)
                .fold(0.0, f64::max);
            worst_formula = worst_formula.max(off);
            if near(frame, want) {
                formula_ok += 1;
            }
        }
    }
    let ends_ok = CUTS.iter().zip(&ends).all(|(&cut, &(start, end))| {
        start.is_some_and(|start| start.abs_diff(cut - BEFORE) <= 1)
            && end.is_some_and(|end| end.abs_diff(cut + LENGTH - BEFORE - 1) <= 1)
    });
    let middle = frames[180];
    let luma = 0.2126 * middle[0] + 0.7152 * middle[1] + 0.0722 * middle[2];
    // Control: without transitions, no frame around a cut is mixed.
    let plain_frames = colours(&without_file);
    let no_window = CUTS
        .iter()
        .all(|&cut| window_ends(&plain_frames, cut) == (Some(cut), None));
    // Control: without the handle, the side of the first clip after the cut
    // is its last red frame held, not orange.
    let held = colours(&no_handle_file);
    let handle_seen = (BEFORE..LENGTH).all(|k| {
        let p = (k as f64 + 0.5) / LENGTH as f64;
        let frame = held[60 - BEFORE + k];
        near(frame, mix(red, green, p))
    }) && (BEFORE..LENGTH)
        .filter(|&k| {
            let p = (k as f64 + 0.5) / LENGTH as f64;
            near(held[60 - BEFORE + k], mix(orange, green, p))
        })
        .count()
        < LENGTH - BEFORE;
    let a1 = serde_json::json!({
        "frames": frames.len(),
        "ends": ends,
        "endsOk": ends_ok,
        "formulaFrames": formula_ok,
        "worstFormula": worst_formula,
        "blackLuma": luma,
        "controlNoWindow": no_window,
        "controlNoHandle": handle_seen,
    });
    println!("METRIC s16a1 {a1}");

    // ---- S16-A2 (the clock is measured by the accept)
    let with_pictures = pictures(&with_file);
    let without_pictures = pictures(&without_file);
    let in_window = |index: usize| {
        CUTS.iter()
            .any(|&cut| (cut - BEFORE..cut - BEFORE + LENGTH).contains(&index))
    };
    let differences: Vec<f64> = with_pictures
        .iter()
        .zip(&without_pictures)
        .enumerate()
        .filter(|(index, _)| !in_window(*index))
        .map(|(_, (a, b))| {
            let sum: u64 = a
                .iter()
                .zip(b)
                .map(|(x, y)| u64::from(x.abs_diff(*y)))
                .sum();
            sum as f64 / a.len() as f64 / 255.0
        })
        .collect();
    let worst = differences.iter().copied().fold(0.0, f64::max);
    let a2 = serde_json::json!({
        "framesWith": with_pictures.len(),
        "framesWithout": without_pictures.len(),
        "compared": differences.len(),
        "worstDifference": worst,
        "meanDifference": differences.iter().sum::<f64>() / differences.len() as f64,
        "windows": exported.windows,
        "windowFrames": exported.window_frames,
        "mainFrames": exported.main_frames,
        "plainMainFrames": plain.main_frames,
        "plainWindows": plain.windows,
    });
    println!("METRIC s16a2 {a2}");

    // ---- S16-A3
    let audio = sound(&with_file);
    let peak = audio[sample(0.5)..sample(1.5)]
        .iter()
        .fold(0.0_f64, |most, value| most.max(value.abs()));
    let residual = high_pass(&audio);
    let span = |cut: usize| {
        let start = (cut - BEFORE) as f64 / 30.0;
        let end = (cut - BEFORE + LENGTH) as f64 / 30.0;
        (start, end)
    };
    let clicks: Vec<f64> = CUTS
        .iter()
        .map(|&cut| {
            let (start, end) = span(cut);
            let top = residual[sample(start - 0.02)..sample(end + 0.02)]
                .iter()
                .fold(0.0_f64, |most, value| most.max(value.abs()));
            db(top / peak)
        })
        .collect();
    let control_audio = dry_cut(&with_dir);
    let control_peak = control_audio[sample(0.3)..sample(0.9)]
        .iter()
        .fold(0.0_f64, |most, value| most.max(value.abs()));
    let control_residual = high_pass(&control_audio);
    let control_click = db(control_residual[sample(0.98)..sample(1.02)]
        .iter()
        .fold(0.0_f64, |most, value| most.max(value.abs()))
        / control_peak);
    // The level through the dissolve with handles: 50 ms windows, a step of
    // 25 ms, against the median of those before it.
    let windows_db = |from: f64, to: f64| -> Vec<f64> {
        let mut levels = Vec::new();
        let mut at = from;
        while at + 0.05 <= to + 1e-9 {
            levels.push(db(rms(&audio[sample(at)..sample(at + 0.05)])));
            at += 0.025;
        }
        levels
    };
    let (t1_start, t1_end) = span(60);
    let mut before_levels = windows_db(1.0, 1.7);
    before_levels.sort_by(f64::total_cmp);
    let median = before_levels[before_levels.len() / 2];
    let lowest = windows_db(t1_start, t1_end)
        .into_iter()
        .fold(f64::INFINITY, f64::min);
    // The missing handles of T2.
    let (t2_start, t2_end) = span(120);
    let cut = 4.0;
    let coming_before = db(goertzel(&audio[sample(t2_start)..sample(cut - 0.02)], 2500.0) / peak);
    let leaving_after = db(goertzel(&audio[sample(cut + 0.02)..sample(t2_end)], 1700.0) / peak);
    let coming_after = db(goertzel(&audio[sample(cut + 0.4)..sample(cut + 0.8)], 2500.0) / peak);
    let a3 = serde_json::json!({
        "peak": peak,
        "clicksDb": clicks,
        "controlClickDb": control_click,
        "medianBeforeDb": median,
        "lowestInDissolveDb": lowest,
        "dipDb": median - lowest,
        "missingHandleDb": [coming_before, leaving_after],
        "toneAfterCutDb": coming_after,
    });
    println!("METRIC s16a3 {a3}");

    assert_eq!(frames.len(), 240, "{a1}");
    assert!(ends_ok && formula_ok == 45 && luma < 20.0, "{a1}");
    assert!(no_window && handle_seen, "{a1}");
    assert_eq!(with_pictures.len(), without_pictures.len(), "{a2}");
    assert!(worst <= 0.01, "{a2}");
    assert_eq!((exported.windows, exported.window_frames), (3, 45), "{a2}");
    assert_eq!(exported.main_frames + exported.window_frames, 240, "{a2}");
    assert_eq!((plain.windows, plain.main_frames), (0, 240), "{a2}");
    assert!(clicks.iter().all(|&click| click <= -50.0), "{a3}");
    assert!(control_click > -50.0, "{a3}");
    assert!(median - lowest <= 3.0, "{a3}");
    assert!(coming_before < -60.0 && leaving_after < -60.0, "{a3}");
}
