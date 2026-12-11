//! S8-A1, by the rule of ADR 0019 (item 19), fixed before measuring.
//!
//! On each speech fixture, with the cuts of the Balanced preset accepted,
//! a constant sine is laid under the whole edit. The bus is encoded by the
//! path of the export (FLAC) and decoded back by FFmpeg. Then:
//!
//! - the loudest 50 ms window of music during the speech is at least 10 dB
//!   below the median of the windows where the music is fully back up;
//! - after a 4th-order Butterworth high-pass at 2 kHz, the peak of what is
//!   left is at most -50 dB from the peak of the sine: no click;
//! - the same bus with a stepped envelope and no fades goes above -50 dB,
//!   which proves the measure sees a click.
//!
//! Each fixture prints one `METRIC` line that `cargo xtask accept --sprint 8`
//! reads. Skipped when the fixtures have not been generated, unless
//! `AE_REQUIRE_FIXTURES` is set, as the acceptance run does.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use ae_analysis::{VadParams, VoiceActivityBuilder, VAD_SAMPLE_RATE};
use ae_core::ops::{OpId, OpKind, SourceRange};
use ae_core::project::AssetId;
use ae_core::time::Micros;
use ae_core::timemap::TimeMap;
use ae_cuts::{CutInput, CutParams, Intensity};
use ae_effects::bus::{encode_bus, Bank, BusError};
use ae_effects::suggest::speech_in_output;
use ae_media::decode_mono_f32_stream;
use ae_tasks::CancelToken;
use ae_tracks::ducking::{regions, DuckRegion, DuckingParams};
use ae_tracks::mix::MusicBed;
use ae_tracks::music::{MusicClip, MusicParams};
use ae_tracks::probe_file;

const RATE: usize = 48_000;
const WINDOW: usize = RATE / 20;
const FIXTURES: [&str; 3] = [
    "fala-base.mp4",
    "ação e vídeos/fala base.mp4",
    "fala-ruido-snr10.mp4",
];

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
}

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("ducking ação")
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn speech_of(file: &Path) -> (Vec<SourceRange>, Micros) {
    let mut builder = VoiceActivityBuilder::new().unwrap();
    let mut failed = None;
    decode_mono_f32_stream(
        Path::new("ffmpeg"),
        file,
        0,
        VAD_SAMPLE_RATE,
        &CancelToken::new(),
        |samples| {
            if let Err(error) = builder.push(samples) {
                failed.get_or_insert(error);
            }
        },
    )
    .unwrap();
    assert!(failed.is_none(), "{failed:?}");
    let activity = builder.finish().unwrap();
    (
        activity.speech_ranges(&VadParams::default()),
        activity.duration(),
    )
}

/// Every sample of `path`, interleaved stereo at 48 kHz.
fn decode(path: &Path) -> Vec<f32> {
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(path)
        .args(["-f", "f32le", "-ar", "48000", "-ac", "2", "-"])
        .output()
        .unwrap();
    assert!(output.status.success());
    output
        .stdout
        .chunks_exact(4)
        .map(|bytes| f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
        .collect()
}

fn rms_db(left: &[f32]) -> f64 {
    let power = left.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / left.len().max(1) as f64;
    10.0 * power.max(1e-20).log10()
}

/// A 4th-order Butterworth high-pass at 2 kHz: two biquads.
fn high_pass(input: &[f32]) -> Vec<f64> {
    let mut out: Vec<f64> = input.iter().map(|v| f64::from(*v)).collect();
    for q in [0.541_196_100_146_197, 1.306_562_964_876_376_7] {
        let w = 2.0 * std::f64::consts::PI * 2000.0 / RATE as f64;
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

/// Encodes a bus of `total` frames whose sound comes from `bed`, and
/// decodes it back: the left channel.
fn through_flac(
    dir: &Path,
    name: &str,
    total: usize,
    bed: impl FnMut(i64, &mut [f32]) -> Result<(), BusError> + Send,
) -> Vec<f32> {
    let flac = dir.join(name);
    encode_bus(
        Path::new("ffmpeg"),
        &[],
        &Bank::load(&std::collections::HashMap::new()).unwrap(),
        (total as i64) * 1_000_000 / RATE as i64,
        &flac,
        &CancelToken::new(),
        bed,
    )
    .unwrap();
    decode(&flac)
        .chunks_exact(2)
        .map(|frame| frame[0])
        .collect()
}

fn frame(us: i64) -> usize {
    (us.max(0) as usize) * RATE / 1_000_000
}

struct Measured {
    worst_speech_db: f64,
    /// The level of the same music without ducking.
    nominal_db: f64,
    /// Median of the windows where the music came back up, when there are.
    released_db: Option<f64>,
    regions: usize,
    click_db: f64,
    control_db: f64,
    speech_windows: usize,
    released_windows: usize,
    held_gaps: usize,
}

fn measure(fixture: &str, cut: bool) -> Option<Measured> {
    let source = fixtures().join(fixture);
    if !source.is_file() {
        assert!(
            std::env::var_os("AE_REQUIRE_FIXTURES").is_none(),
            "{} is missing, and AE_REQUIRE_FIXTURES asks for a real measure",
            source.display()
        );
        eprintln!("skipped: run `cargo xtask fixtures` first");
        return None;
    }
    let dir = scratch(&format!(
        "{}-{}",
        fixture.replace(['/', ' '], "-"),
        if cut { "cortes" } else { "inteiro" }
    ));
    let (speech, duration) = speech_of(&source);
    let cuts: Vec<SourceRange> = ae_cuts::suggest(
        &CutInput {
            asset_id: AssetId(1),
            duration,
            speech: &speech,
            breaths: &[],
        },
        &CutParams::preset(Intensity::Balanced),
        1,
    )
    .into_iter()
    .filter(|op| cut && op.kind == OpKind::Cut)
    .map(|op| op.range)
    .collect();
    let map = TimeMap::from_cuts(duration, &cuts);
    let output_us = map.output_duration().0;
    let total = frame(output_us);
    let seconds = output_us / 1_000_000 + 2;

    let song = dir.join("trilha constante.wav");
    let status = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
        ])
        .arg(format!(
            "sine=frequency=220:sample_rate=48000:duration={seconds}"
        ))
        .args(["-ac", "2", "-c:a", "pcm_f32le"])
        .arg(&song)
        .status()
        .unwrap();
    assert!(status.success());
    let params = DuckingParams::default();
    let found: Vec<DuckRegion> = regions(&map, &speech, &params, &[]);
    let clips = [MusicClip {
        op: OpId(1),
        start_us: 0,
        end_us: output_us,
        params: MusicParams {
            file: probe_file(Path::new("ffprobe"), &song).unwrap().file,
            trim_us: 0,
            volume_db: 0.0,
            fade_in_ms: 0,
            fade_out_ms: 0,
            ducked: true,
            beats: None,
        },
    }];
    let mut bed = MusicBed::new(Path::new("ffmpeg"), &clips, &found).unwrap();
    let bus = through_flac(&dir, "bus.flac", total, |first, window| {
        bed.add(first, window)
            .map_err(|error| BusError::Bed(error.to_string()))
    });
    // The level of the music without speech: the same piece, not ducked.
    let mut level = clips.clone();
    level[0].params.ducked = false;
    let mut bed = MusicBed::new(Path::new("ffmpeg"), &level, &found).unwrap();
    let nominal = through_flac(&dir, "nominal.flac", total, |first, window| {
        bed.add(first, window)
            .map_err(|error| BusError::Bed(error.to_string()))
    });

    // During the speech: every stretch whole, cut by the edit as the output
    // has it.
    let spoken = speech_in_output(&map, &speech);
    let mut speech_windows = Vec::new();
    for &(start, end) in &spoken {
        let (start, end) = (frame(start), frame(end).min(bus.len()));
        let mut at = start;
        while at < end {
            let upto = (at + WINDOW).min(end);
            speech_windows.push(rms_db(&bus[at..upto]));
            at = upto;
        }
    }
    // Without speech: away from every region, by its ramps. The edges of the
    // piece (its 10 ms fades) are left out.
    let margin = frame(20_000);
    let mut released = Vec::new();
    let mut free: Vec<(usize, usize)> = Vec::new();
    let mut cursor = margin;
    for region in &found {
        free.push((cursor, frame(region.attack_start)));
        cursor = frame(region.release_end);
    }
    free.push((cursor, total.saturating_sub(margin)));
    let peak = |samples: &[f32]| {
        samples
            .iter()
            .fold(0.0f64, |m, v| m.max(f64::from(v.abs())))
    };
    for (start, end) in free {
        let mut at = start;
        while at + WINDOW <= end {
            released.push(rms_db(&bus[at..at + WINDOW]));
            at += WINDOW;
        }
    }
    released.sort_by(f64::total_cmp);
    let held_gaps = spoken.len() - found.len();
    let mut levels: Vec<f64> = nominal[margin..total - margin]
        .chunks_exact(WINDOW)
        .map(rms_db)
        .collect();
    levels.sort_by(f64::total_cmp);
    let sine_peak = peak(&nominal[margin..total - margin]);
    assert!(sine_peak > 0.0);

    let click = |samples: &[f32]| {
        let residual = high_pass(samples);
        let top = residual.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        20.0 * (top / sine_peak).max(1e-12).log10()
    };

    // The control: the same sine, the envelope in steps, no fades.
    let sine = decode(&song);
    let low = 10f32.powf(-params.depth_db / 20.0);
    let stepped = found.clone();
    let control = through_flac(&dir, "controle.flac", total, move |first, window| {
        for (index, pair) in window.chunks_exact_mut(2).enumerate() {
            let at = first as usize + index;
            let t = (at * 1_000_000 / RATE) as i64;
            let down = stepped
                .iter()
                .any(|r| r.speech_start <= t && t < r.speech_end);
            let gain = if down { low } else { 1.0 };
            pair[0] += sine[at * 2] * gain;
            pair[1] += sine[at * 2 + 1] * gain;
        }
        Ok(())
    });

    Some(Measured {
        worst_speech_db: speech_windows
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max),
        nominal_db: levels[levels.len() / 2],
        released_db: (!released.is_empty()).then(|| released[released.len() / 2]),
        click_db: click(&bus),
        control_db: click(&control),
        speech_windows: speech_windows.len(),
        released_windows: released.len(),
        regions: found.len(),
        held_gaps,
    })
}

#[test]
fn the_music_goes_ten_db_down_under_the_speech_without_clicks() {
    for fixture in FIXTURES {
        for cut in [false, true] {
            let Some(measured) = measure(fixture, cut) else {
                continue;
            };
            let drop = measured.nominal_db - measured.worst_speech_db;
            println!(
                "METRIC {}",
                serde_json::json!({
                    "fixture": fixture,
                    "cut": cut,
                    "drop_db": drop,
                    "worst_speech_db": measured.worst_speech_db,
                    "nominal_db": measured.nominal_db,
                    "released_db": measured.released_db,
                    "click_db": measured.click_db,
                    "control_click_db": measured.control_db,
                    "speech_windows": measured.speech_windows,
                    "released_windows": measured.released_windows,
                    "regions": measured.regions,
                    "held_gaps": measured.held_gaps,
                })
            );
            let name = format!("{fixture} ({})", if cut { "cut" } else { "uncut" });
            assert!(measured.speech_windows > 20, "{name}");
            assert!(drop >= 10.0, "{name}: the music goes down {drop:.2} dB");
            if !cut {
                // Between sentences the music must come all the way back.
                assert!(measured.released_windows > 20, "{name}");
            }
            if let Some(released) = measured.released_db {
                assert!(
                    (released - measured.nominal_db).abs() <= 0.5,
                    "{name}: the music comes back to {released:.2} dB, not {:.2}",
                    measured.nominal_db
                );
            }
            assert!(
                measured.click_db <= -50.0,
                "{name}: click at {:.1} dB",
                measured.click_db
            );
            assert!(
                measured.control_db > -50.0,
                "{name}: the control has no click ({:.1} dB)",
                measured.control_db
            );
        }
    }
}
