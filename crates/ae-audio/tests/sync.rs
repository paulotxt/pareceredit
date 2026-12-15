//! S10-A2 (ADR 0022, item 26): the sound of an external recorder is lined
//! up with the camera to within one frame.
//!
//! The "recorder" is made in `target/accept/sprint10/sync/` from a copy of
//! the sound of `fala-base.mp4`: moved by a known offset, resampled to
//! 44.1 kHz, band-limited to 120 Hz to 7 kHz, 6 dB quieter, with white noise
//! 20 dB under it and 3 s of noise before and after. `tests/fixtures` is
//! only read.
//!
//! Controls: an unrelated sound (white noise, and the 220 Hz tone of the
//! second track of `fala-duas-faixas.mp4`) must be refused, and leaving the
//! offset at zero must miss by more than a frame in every case but the one
//! shorter than a frame.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use ae_audio::{find_offset, SyncError, SyncRequest};
use ae_media::{decode_mono_f32, RunningFfmpeg};
use ae_tasks::CancelToken;

const RATE: usize = 48_000;
/// One frame of the fixture, which is 30 fps.
const FRAME_MS: f64 = 1000.0 / 30.0;
/// The offsets of the rule, in seconds.
const OFFSETS: [f64; 4] = [2.5, -1.25, 0.0123, 7.777];

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
}

fn work_dir() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/accept/sprint10/sync");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Deterministic white noise, uniform in [-1, 1).
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 40) as f32 / (1u64 << 23) as f32) * 2.0 - 1.0
    }
}

fn rms(samples: &[f32]) -> f32 {
    (samples.iter().map(|value| value * value).sum::<f32>() / samples.len().max(1) as f32).sqrt()
}

/// Writes `samples` (mono, 48 kHz) through FFmpeg as the recorder would
/// have: band-limited, at 44.1 kHz, 16-bit.
fn write_recording(samples: &[f32], output: &Path) {
    let raw = output.with_extension("f32");
    let bytes: Vec<u8> = samples
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect();
    std::fs::write(&raw, bytes).unwrap();
    let mut args: Vec<OsString> = [
        "-y", "-v", "error", "-f", "f32le", "-ar", "48000", "-ac", "1", "-i",
    ]
    .map(OsString::from)
    .to_vec();
    args.push(raw.clone().into());
    args.extend(
        [
            "-af",
            "highpass=f=120,lowpass=f=7000,aresample=44100",
            "-c:a",
            "pcm_s16le",
        ]
        .map(OsString::from),
    );
    args.push(output.into());
    RunningFfmpeg::spawn(Path::new("ffmpeg"), args)
        .unwrap()
        .wait(&CancelToken::new(), |_| {})
        .unwrap();
    std::fs::remove_file(raw).unwrap();
}

/// The recording of the camera's sound moved by `offset` seconds: 3 s of
/// noise, then the sound from `3 - offset` seconds on (or, past 3 s of
/// offset, `offset` seconds of noise and the whole sound), then 3 s of
/// noise.
fn recording(sound: &[f32], offset: f64) -> Vec<f32> {
    let (lead, trim) = if offset >= 3.0 {
        (offset, 0.0)
    } else {
        (3.0, 3.0 - offset)
    };
    let lead = (lead * RATE as f64).round() as usize;
    let trim = (trim * RATE as f64).round() as usize;
    let gain = 10f32.powf(-6.0 / 20.0);
    let mut out: Vec<f32> = vec![0.0; lead];
    out.extend(sound[trim..].iter().map(|value| value * gain));
    out.extend(std::iter::repeat_n(0.0, 3 * RATE));
    let noise_level = rms(&sound[trim..]) * gain / 10.0;
    // Uniform noise has an RMS of 1/sqrt(3).
    let scale = noise_level * 3f32.sqrt();
    let mut noise = Noise(42);
    for value in &mut out {
        *value += noise.next() * scale;
    }
    out
}

#[test]
fn the_offset_of_an_external_recorder() {
    let video = fixtures().join("fala-base.mp4");
    if !video.is_file() {
        eprintln!("skipped: tests/fixtures is missing (run `cargo xtask fixtures`)");
        return;
    }
    let dir = work_dir();
    let sound = decode_mono_f32(Path::new("ffmpeg"), &video, 0, RATE as u32).unwrap();
    let mut worst_ms: f64 = 0.0;
    // The error of the zero estimator ("the recorder is already in sync").
    let mut worst_unsynced_ms: f64 = 0.0;
    for offset in OFFSETS {
        let file = dir.join(format!("gravador {offset:+.4}.wav"));
        write_recording(&recording(&sound, offset), &file);
        let result = find_offset(
            &SyncRequest {
                ffmpeg: Path::new("ffmpeg"),
                video: &video,
                video_stream: 0,
                external: &file,
                external_stream: 0,
            },
            &CancelToken::new(),
        )
        .unwrap();
        let found = result.offset.0 as f64 / 1000.0;
        let error_ms = (found - offset * 1000.0).abs();
        worst_ms = worst_ms.max(error_ms);
        // Control: without lining up, the error is the whole offset.
        let unsynced_ms = offset.abs() * 1000.0;
        println!(
            "METRIC s10a2 offset={offset:+.4}s found={found:+.3}ms error_ms={error_ms:.3} \
             peak={:.3} ratio={:.2} unsynced_ms={unsynced_ms:.1}",
            result.peak, result.ratio
        );
        worst_unsynced_ms = worst_unsynced_ms.max(unsynced_ms);
    }
    // Control: the zero estimator, judged by the same rule, must fail it.
    // Otherwise the cases would not tell lining up from doing nothing.
    println!("METRIC s10a2 control=zero worst_error_ms={worst_unsynced_ms:.3}");
    assert!(
        worst_unsynced_ms > FRAME_MS,
        "control: the zero offset passes S10-A2 ({worst_unsynced_ms:.3} ms)"
    );
    println!("METRIC s10a2 worst_error_ms={worst_ms:.3} frame_ms={FRAME_MS:.3}");
    assert!(
        worst_ms <= FRAME_MS,
        "S10-A2: {worst_ms:.3} ms is more than one frame"
    );
}

#[test]
fn unrelated_sounds_are_refused() {
    let video = fixtures().join("fala-base.mp4");
    let two_tracks = fixtures().join("fala-duas-faixas.mp4");
    if !video.is_file() || !two_tracks.is_file() {
        eprintln!("skipped: tests/fixtures is missing (run `cargo xtask fixtures`)");
        return;
    }
    let dir = work_dir();
    let noise_file = dir.join("ruido.wav");
    let mut noise = Noise(7);
    let samples: Vec<f32> = (0..RATE * 44).map(|_| noise.next() * 0.1).collect();
    write_recording(&samples, &noise_file);
    for (label, external, stream) in [
        ("noise", noise_file.as_path(), 0),
        ("tone", two_tracks.as_path(), 1),
    ] {
        let result = find_offset(
            &SyncRequest {
                ffmpeg: Path::new("ffmpeg"),
                video: &video,
                video_stream: 0,
                external,
                external_stream: stream,
            },
            &CancelToken::new(),
        );
        match result {
            Err(SyncError::NoMatch { peak, ratio }) => {
                println!("METRIC s10a2 control={label} refused=1 peak={peak:.3} ratio={ratio:.2}");
            }
            other => panic!("control {label}: {other:?} instead of a refusal"),
        }
    }
}
