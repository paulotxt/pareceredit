//! The beat of a piece of music (ADR 0019, item 17), found on click tracks
//! made by FFmpeg, with noise under them, in a folder with accents.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use ae_tracks::beats::detect;

/// `seconds` of clicks `period` apart from `first`, over pink noise 20 dB
/// lower, as AAC.
fn clicks(name: &str, first: f64, period: f64, seconds: u32) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("batidas ação");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let click = format!(
        "aevalsrc=exprs='0.8*sin(2*PI*1500*t)*exp(-60*mod(t-{first}+{period}*1000,{period}))':s=44100:d={seconds}"
    );
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", &click])
        .args(["-f", "lavfi", "-i"])
        .arg(format!("anoisesrc=c=pink:a=0.08:r=44100:d={seconds}"))
        .args([
            "-filter_complex",
            "[0:a][1:a]amix=inputs=2:normalize=0",
            "-c:a",
            "aac",
        ])
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success());
    path
}

fn check(path: &Path, first: f64, period: f64, seconds: f64) {
    let grid = detect(Path::new("ffmpeg"), path)
        .unwrap()
        .expect("a steady beat");
    let bpm = 60.0 / period;
    assert!(
        (f64::from(grid.bpm) - bpm).abs() < 0.5,
        "{} BPM found, {bpm} made",
        grid.bpm
    );
    // Every beat of the file within 30 ms of a click.
    let beats = grid.beats_in(0, (seconds * 1e6) as i64);
    assert!(
        beats.len() as f64 >= seconds / period - 2.0,
        "{} beats",
        beats.len()
    );
    let worst = beats
        .iter()
        .map(|&at| {
            let t = at as f64 / 1e6 - first;
            let off = t - (t / period).round() * period;
            off.abs()
        })
        .fold(0.0f64, f64::max);
    eprintln!(
        "{bpm} BPM: found {} BPM, worst beat {:.1} ms off",
        grid.bpm,
        worst * 1000.0
    );
    assert!(worst < 0.03, "a beat {:.1} ms off", worst * 1000.0);
}

#[test]
fn finds_the_tempo_and_the_phase_of_a_steady_beat() {
    check(&clicks("cliques 120.m4a", 0.25, 0.5, 40), 0.25, 0.5, 40.0);
    check(&clicks("cliques 96.m4a", 0.4, 0.625, 40), 0.4, 0.625, 40.0);
}

#[test]
fn noise_alone_has_no_beat() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("batidas ação");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("ruído.m4a");
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("anoisesrc=c=pink:a=0.3:r=44100:d=30")
        .args(["-c:a", "aac"])
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(detect(Path::new("ffmpeg"), &path).unwrap(), None);
}
