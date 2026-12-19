//! The transitions of the sequence in its export (ADR 0030, items 5 to 9,
//! and the rule of S16-A1): each window starts and ends on its frame, mixes
//! the handles of both clips by the formula of item 9a, and leaves every
//! other frame where it was.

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
/// dissolve with real handles, a dissolve with none and a black.
fn project(dir: &Path, transitions: bool) -> ProjectStore {
    let mut store =
        ProjectStore::create(&dir.join("projeto.autoedit"), "Transições", "test").unwrap();
    import(
        &mut store,
        &dir.join("vermelho e laranja.mkv"),
        &[("red", 2), ("orange", 2)],
        1000,
    );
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

/// RMS level in dB, near `hz` only, of `[start, end)` seconds of `file`.
fn tone_db(file: &Path, hz: u32, start: f64, end: f64) -> f64 {
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-nostats"])
        .args(["-ss", &start.to_string(), "-t", &(end - start).to_string()])
        .arg("-i")
        .arg(file)
        .args([
            "-af",
            &format!(
                "bandpass=f={hz}:width_type=q:w=40,bandpass=f={hz}:width_type=q:w=40,\
                 astats=measure_overall=RMS_level:measure_perchannel=none"
            ),
            "-f",
            "null",
            "-",
        ])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stderr);
    text.lines()
        .filter_map(|line| line.split("RMS level dB:").nth(1))
        .filter_map(|value| value.trim().parse::<f64>().ok())
        .next_back()
        .unwrap()
}

#[test]
fn each_window_mixes_the_handles_of_both_clips_on_its_frames() {
    if !require_h264() {
        return;
    }
    let dir = scratch("as janelas");
    let store = project(&dir, true);
    let output = dir.join("com transições.mp4");
    let exported = export(&dir, &store, &output);
    assert_eq!(exported.windows, 3);
    assert_eq!(exported.window_frames, 45);
    let frames = colours(&output);
    // The same frames as without transitions: 4 clips of 60.
    assert_eq!(frames.len(), 240);
    let (red, green, blue, yellow) = (frames[20], frames[100], frames[160], frames[230]);
    // The orange of the handle of the first clip, as its pure frames would
    // be shown: from the same video without the export.
    let orange = colours(&dir.join("vermelho e laranja.mkv"))[90];
    // 15 frames each, 7 before the cut and 8 after.
    let (before, length) = (7usize, 15usize);
    for k in 0..length {
        let p = (k as f64 + 0.5) / length as f64;
        // T1: red before the cut, then the orange of its handle; green in.
        let a = if k < before { red } else { orange };
        let frame = frames[60 - before + k];
        assert!(near(frame, mix(a, green, p)), "T1 frame {k}: {frame:?}");
        // T2: no handle on either side, the frame held: green and blue.
        let frame = frames[120 - before + k];
        assert!(near(frame, mix(green, blue, p)), "T2 frame {k}: {frame:?}");
        // T3: yellow comes out of black after the cut.
        let frame = frames[180 - before + k];
        let expected = if k < before {
            mix(blue, [0.0; 3], (k as f64 + 0.5) / before as f64)
        } else {
            mix(
                [0.0; 3],
                yellow,
                ((k - before) as f64 + 0.5) / (length - before) as f64,
            )
        };
        assert!(near(frame, expected), "T3 frame {k}: {frame:?}");
    }
    // The frames out of the windows are the pure colours of their clips.
    for (frame, colour) in [
        (52, red),
        (68, green),
        (112, green),
        (128, blue),
        (172, blue),
        (188, yellow),
    ] {
        assert!(
            near(frames[frame], colour),
            "frame {frame}: {:?}",
            frames[frame]
        );
    }
    // T2 has no handle: the missing side is silence, so the tone of the
    // clip coming in is not heard before the cut (4 s), nor the one of the
    // clip leaving after it.
    let (cut, half) = (4.0, 0.2);
    let coming_before = tone_db(&output, 2500, cut - half, cut - 0.02);
    let coming_after = tone_db(&output, 2500, cut + 0.3, cut + 0.6);
    assert!(
        coming_before < coming_after - 40.0,
        "{coming_before} dB before, {coming_after} after"
    );
    let leaving_after = tone_db(&output, 1700, cut + 0.02, cut + half);
    let leaving_before = tone_db(&output, 1700, cut - 0.6, cut - 0.3);
    assert!(
        leaving_after < leaving_before - 40.0,
        "{leaving_after} dB after, {leaving_before} before"
    );
    // The middle of the black is black.
    let middle = frames[180];
    let luma = 0.2126 * middle[0] + 0.7152 * middle[1] + 0.0722 * middle[2];
    assert!(luma < 20.0, "the middle of the black has a luma of {luma}");
}

#[test]
fn without_transitions_there_is_no_window() {
    if !require_h264() {
        return;
    }
    let dir = scratch("sem transições");
    let store = project(&dir, false);
    let output = dir.join("sem transições.mp4");
    let exported = export(&dir, &store, &output);
    assert_eq!(exported.windows, 0);
    let frames = colours(&output);
    assert_eq!(frames.len(), 240);
    // The cut is dry: red up to frame 59, green from 60.
    let (red, green) = (frames[20], frames[100]);
    assert!(near(frames[59], red) && near(frames[60], green));
}
