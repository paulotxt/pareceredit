//! Probe for ADR 0017: a two-hour effects bus streamed into a FLAC encode.
//! Run by hand: `cargo test -p ae-effects --release --test bus_probe -- --ignored --nocapture`.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Instant;

use ae_effects::{ensure_builtin, BuiltinSound};

#[test]
#[ignore = "probe, run by hand"]
fn a_two_hour_bus_with_720_effects() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("bus-probe");
    let sounds: Vec<BuiltinSound> = ensure_builtin(&root).unwrap();
    let decoded: Vec<Vec<f32>> = sounds
        .iter()
        .map(|sound| {
            let bytes = std::fs::read(&sound.path).unwrap();
            bytes[44..]
                .chunks_exact(4)
                .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                .collect()
        })
        .collect();
    let rate = 48_000usize;
    let total = 7200 * rate;
    // 720 effects, one every 10 s, cycling through the library.
    let placements: Vec<(usize, usize)> = (0..720)
        .map(|i| (i * 10 * rate + 3 * rate, i % decoded.len()))
        .collect();
    let out = root.join("bus.flac");
    let started = Instant::now();
    let mut child = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "f32le",
            "-ar",
            "48000",
            "-ac",
            "2",
            "-i",
            "-",
            "-c:a",
            "flac",
            "-sample_fmt",
            "s32",
            "-bits_per_raw_sample",
            "24",
        ])
        .arg(&out)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let chunk = rate;
    let mut buffer = vec![0f32; chunk * 2];
    let mut bytes = vec![0u8; chunk * 8];
    let mut next = 0;
    let mut active: Vec<(usize, usize)> = Vec::new();
    for start in (0..total).step_by(chunk) {
        buffer.iter_mut().for_each(|v| *v = 0.0);
        while next < placements.len() && placements[next].0 < start + chunk {
            active.push(placements[next]);
            next += 1;
        }
        active.retain(|&(at, sound)| at + decoded[sound].len() / 2 > start);
        for &(at, sound) in &active {
            let samples = &decoded[sound];
            for frame in start.max(at)..(start + chunk).min(at + samples.len() / 2) {
                let i = frame - at;
                buffer[(frame - start) * 2] += samples[i * 2];
                buffer[(frame - start) * 2 + 1] += samples[i * 2 + 1];
            }
        }
        for (i, v) in buffer.iter().enumerate() {
            bytes[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        stdin.write_all(&bytes).unwrap();
    }
    drop(stdin);
    assert!(child.wait().unwrap().success());
    let size = std::fs::metadata(&out).unwrap().len();
    println!(
        "PROBE bus 2 h, 720 effects: {:.1} s, {:.1} MiB",
        started.elapsed().as_secs_f64(),
        size as f64 / 1048576.0
    );
}
