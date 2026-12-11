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
    clicks_over(name, first, period, seconds, 0.08)
}

/// Clicks at 0.8 over pink noise of amplitude `noise` (seed 7).
fn clicks_over(name: &str, first: f64, period: f64, seconds: u32, noise: f64) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("batidas ação");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let click = format!(
        "aevalsrc=exprs='0.8*sin(2*PI*1500*t)*exp(-60*mod(t-{first}+{period}*1000,{period}))':s=44100:d={seconds}"
    );
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", &click])
        .args(["-f", "lavfi", "-i"])
        .arg(format!(
            "anoisesrc=c=pink:a={noise}:r=44100:d={seconds}:seed=7"
        ))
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
fn a_beat_under_noise_as_loud_as_it_is_still_found() {
    let path = clicks_over("cliques 120 ruído alto.m4a", 0.25, 0.5, 40, 0.8);
    check(&path, 0.25, 0.5, 40.0);
}

/// Noise of three colours at two levels, ten fixed seeds each: none of the
/// sixty has a beat. The seeds are fixed so a failure can be reproduced,
/// and many so one lucky seed cannot hide a detector that sees beats in
/// noise.
#[test]
fn noise_alone_has_no_beat() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("batidas ação");
    std::fs::create_dir_all(&dir).unwrap();
    let mut found = Vec::new();
    for colour in ["pink", "white", "brown"] {
        for amplitude in ["0.05", "0.5"] {
            for seed in 1..=10 {
                let path = dir.join(format!("ruído {colour} {amplitude} {seed}.wav"));
                let status = Command::new("ffmpeg")
                    .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
                    .arg(format!(
                        "anoisesrc=c={colour}:a={amplitude}:r=44100:d=30:seed={seed}"
                    ))
                    .arg(&path)
                    .status()
                    .unwrap();
                assert!(status.success());
                if let Some(grid) = detect(Path::new("ffmpeg"), &path).unwrap() {
                    found.push(format!(
                        "{colour} {amplitude} seed {seed}: {} BPM",
                        grid.bpm
                    ));
                }
            }
        }
    }
    assert!(found.is_empty(), "beats found in noise: {found:?}");
}

/// Short noises, of seeds outside the calibration: a stretch under 10 s
/// is not judged, and from 10 s on, none has a beat (third audit).
#[test]
fn short_noise_has_no_beat() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("batidas ação");
    std::fs::create_dir_all(&dir).unwrap();
    let mut found = Vec::new();
    for seconds in ["4.5", "6", "8", "10", "12"] {
        for seed in 101..=110 {
            let path = dir.join(format!("ruído curto {seconds} {seed}.wav"));
            let status = Command::new("ffmpeg")
                .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
                .arg(format!(
                    "anoisesrc=c=pink:a=0.3:r=44100:d={seconds}:seed={seed}"
                ))
                .arg(&path)
                .status()
                .unwrap();
            assert!(status.success());
            if let Some(grid) = detect(Path::new("ffmpeg"), &path).unwrap() {
                found.push(format!("{seconds} s seed {seed}: {} BPM", grid.bpm));
            }
        }
    }
    assert!(found.is_empty(), "beats found in short noise: {found:?}");
}

/// Calibration probe (ADR 0019, item 17): prints the statistics of noise
/// of three colours, two levels and 20 seeds, and of the click tracks.
#[test]
#[ignore = "calibration probe, run by hand"]
fn probe_noise_and_clicks() {
    use ae_tracks::beats::{analyse, onsets_of};
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("batidas ação");
    std::fs::create_dir_all(&dir).unwrap();
    let show = |name: &str, path: &Path| {
        let found = analyse(&onsets_of(Path::new("ffmpeg"), path).unwrap());
        match found {
            Some(a) => println!(
                "PROBE {name} bpm={:.1} confidence={:.3} strength={:.3} contrast={:.3}",
                a.grid.bpm, a.confidence, a.strength, a.contrast
            ),
            None => println!("PROBE {name} none"),
        }
    };
    for colour in ["pink", "white", "brown"] {
        for amplitude in ["0.05", "0.5"] {
            for seed in 1..=20 {
                let path = dir.join(format!("ruído {colour} {amplitude} {seed}.wav"));
                let status = Command::new("ffmpeg")
                    .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
                    .arg(format!(
                        "anoisesrc=c={colour}:a={amplitude}:r=44100:d=30:seed={seed}"
                    ))
                    .arg(&path)
                    .status()
                    .unwrap();
                assert!(status.success());
                show(&format!("noise {colour} {amplitude} {seed}"), &path);
            }
        }
    }
    show("clicks 120", &clicks("cliques 120.m4a", 0.25, 0.5, 40));
    show("clicks 96", &clicks("cliques 96.m4a", 0.4, 0.625, 40));
    for noise in ["0.2", "0.4", "0.8"] {
        let path = clicks_over(
            &format!("cliques 120 ruído {noise}.m4a"),
            0.25,
            0.5,
            40,
            noise.parse().unwrap(),
        );
        show(&format!("clicks 120 noise {noise}"), &path);
    }
}
