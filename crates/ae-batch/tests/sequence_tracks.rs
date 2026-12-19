//! S15-A2, by the rule of ADR 0029 (items 13 and 21), fixed before
//! measuring: the music and the overlays of each video, kept to its clip,
//! start on their frame of the exported sequence, and the music of the
//! sequence goes down under the speech of a clip without clicks.
//!
//! The sequence: three clips, no cuts, each a whole number of frames at the
//! rate of the sequence (30 fps, 1280 × 720, the size and rate of every
//! video). Each video has a piece of music, a tone of its own, and an
//! overlay, a picture of a solid colour of its own, each starting at a known
//! instant inside its clip. The music of the sequence is a 9 kHz tone,
//! ducked, over the speech of the fixture with a voice in the middle clip;
//! the music of that video is not ducked, so its start sees no ramp.
//!
//! - **Starts:** expected on the sum of the lengths of the clips before
//!   plus the instant inside the clip, worked out here without the
//!   `program`; measured on the first frame block where the tone of the
//!   video goes 20 dB above its level before, and on the first frame where
//!   the box of the overlay turns its colour. All six within one frame.
//! - **Drop:** the loudest 50 ms window of the 9 kHz tone during any of the
//!   speech, in the exported file, at least 10 dB under the median of the
//!   windows away from every region.
//! - **Clicks:** the bus of the music of the sequence alone, a 220 Hz tone
//!   mixed by the code of the export (`MusicBed`) with the regions of the
//!   sequence, through FLAC: after a 4th-order Butterworth high-pass at
//!   2 kHz, what is left at most -50 dB from the peak of the tone.
//! - **Controls:** the expected starts moved 3 frames fail; the same
//!   envelope in steps goes above -50 dB; with the ducking of the sequence
//!   off, the drop is under 10 dB.
//!
//! It prints one `METRIC` line that `cargo xtask accept --sprint 15` reads.
//! Skipped without an H.264 encoder or the fixtures, unless
//! `AE_REQUIRE_H264` and `AE_REQUIRE_FIXTURES` ask for the real measure.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use ae_batch::Environment;
use ae_core::ops::{OpId, SourceRange};
use ae_core::project::MediaAsset;
use ae_core::time::Micros;
use ae_effects::bus::{encode_bus, Bank, BusError};
use ae_effects::Catalog;
use ae_export::{ExportPreset, ExportSettings};
use ae_media::{available_h264_encoders, classify, probe};
use ae_store::{fast_hash, Change, NewAsset, ProjectStore};
use ae_tasks::CancelToken;
use ae_tracks::ducking::{DuckRegion, DuckingParams};
use ae_tracks::mix::MusicBed;
use ae_tracks::music::{MusicClip, MusicParams};
use ae_tracks::Track;
use ae_transcribe::ModelStore;

const RATE: usize = 48_000;
const FPS: usize = 30;
/// Samples of one frame of the sequence.
const BLOCK: usize = RATE / FPS;
/// The windows of the drop, as in S8-A1.
const WINDOW: usize = RATE / 20;
const WIDTH: usize = 1280;
const HEIGHT: usize = 720;
/// The rise of the tone of a video that marks its start.
const RISE_DB: f64 = 20.0;
const MIN_DROP_DB: f64 = 10.0;
const MAX_CLICK_DB: f64 = -50.0;

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("faixas da sequência")
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn ffmpeg(args: &[&str], output: &Path) {
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args(args)
        .arg(output)
        .status()
        .unwrap();
    assert!(status.success(), "ffmpeg {args:?}");
}

fn add(store: &mut ProjectStore, path: &Path) -> MediaAsset {
    let info = probe(Path::new("ffprobe"), path).unwrap();
    store
        .add_asset(NewAsset {
            original_path: &path.to_string_lossy(),
            fast_hash: &fast_hash(path).unwrap(),
            probe: &info,
            flags: classify(&info, path),
        })
        .unwrap()
}

/// Runs the voice activity of `asset` into the cache of `dir`.
fn analyse(dir: &Path, asset: &MediaAsset) {
    let subject = ae_cuts::subject(asset);
    let pending: Vec<_> = ae_analysis::jobs(
        &dir.join("cache"),
        &subject,
        &ae_analysis::Versions::default(),
    )
    .into_iter()
    .filter(|job| job.kind == ae_core::analysis::AnalysisKind::Vad)
    .collect();
    let source = Path::new(&asset.original_path);
    let sources = ae_analysis::Sources {
        ffmpeg: Path::new("ffmpeg"),
        original: source,
        picture: source,
        duration: asset.probe.duration,
    };
    ae_analysis::run(&pending, &subject, &sources, &CancelToken::new(), |_, _| {}).unwrap();
}

fn inserted(applied: &ae_store::Applied) -> OpId {
    applied
        .changes
        .iter()
        .find_map(|change| match change {
            Change::Insert { op } => Some(op.id),
            _ => None,
        })
        .unwrap()
}

fn export(dir: &Path, store: &ProjectStore, output: &Path) {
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
    ae_batch::export_sequence(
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
    .unwrap();
}

/// The sound of `path`, mono, 48 kHz.
fn decode(path: &Path) -> Vec<f32> {
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(path)
        .args(["-f", "f32le", "-ar", "48000", "-ac", "1", "-"])
        .output()
        .unwrap();
    assert!(output.status.success());
    output
        .stdout
        .chunks_exact(4)
        .map(|bytes| f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
        .collect()
}

/// The level of a tone of `hz` in `samples`, in dB of amplitude: one bin
/// of a Goertzel filter, exact for a whole number of periods in the block.
fn tone_level(samples: &[f32], hz: f64) -> f64 {
    let n = samples.len() as f64;
    let coeff = 2.0 * (2.0 * std::f64::consts::PI * hz / RATE as f64).cos();
    let (mut s1, mut s2) = (0.0_f64, 0.0_f64);
    for value in samples {
        let s = f64::from(*value) + coeff * s1 - s2;
        s2 = s1;
        s1 = s;
    }
    let power = (s1 * s1 + s2 * s2 - coeff * s1 * s2).max(0.0);
    20.0 * (2.0 * power.sqrt() / n).max(1e-12).log10()
}

/// The mean colour, frame by frame, of a 4 × 4 square of the picture of
/// `path` centred on (`x`, `y`), fractions of the picture.
fn colours(path: &Path, x: f64, y: f64) -> Vec<[f64; 3]> {
    let left = ((x * WIDTH as f64) as usize).saturating_sub(2);
    let top = ((y * HEIGHT as f64) as usize).saturating_sub(2);
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(path)
        .args([
            "-vf",
            &format!("crop=4:4:{left}:{top}"),
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-",
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    output
        .stdout
        .chunks_exact(4 * 4 * 3)
        .map(|frame| {
            let mut sum = [0.0; 3];
            for pixel in frame.chunks_exact(3) {
                for (total, value) in sum.iter_mut().zip(pixel) {
                    *total += f64::from(*value) / 16.0;
                }
            }
            sum
        })
        .collect()
}

/// A 4th-order Butterworth high-pass at 2 kHz: two biquads (as S8-A1).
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

/// Encodes a bus of `total` samples whose sound comes from `bed`, and
/// decodes it back: the left channel (as S8-A1).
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
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(&flac)
        .args(["-f", "f32le", "-ar", "48000", "-ac", "2", "-"])
        .output()
        .unwrap();
    assert!(output.status.success());
    output
        .stdout
        .chunks_exact(8)
        .map(|bytes| f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
        .collect()
}

fn sample(us: i64) -> usize {
    (us.max(0) as usize) * RATE / 1_000_000
}

/// A video of the sequence: its clip and where its music and its overlay
/// start inside it, in frames.
struct Planned {
    asset: MediaAsset,
    frames: usize,
    hz: f64,
    music_at: usize,
    colour: [f64; 3],
    overlay_at: usize,
}

/// The first frame block of `range` where the tone goes `RISE_DB` above
/// its median level over `before`, and stays there for 3 blocks: the tone
/// lasts a second, a consonant of the speech a few blocks at most.
fn music_start(
    sound: &[f32],
    hz: f64,
    before: (usize, usize),
    range: (usize, usize),
) -> Option<usize> {
    let level = |frame: usize| {
        let start = frame * BLOCK;
        sound
            .get(start..start + BLOCK)
            .map(|block| tone_level(block, hz))
    };
    let mut quiet: Vec<f64> = (before.0..before.1).filter_map(level).collect();
    quiet.sort_by(f64::total_cmp);
    let floor = *quiet.get(quiet.len() / 2)?;
    let loud = |frame: usize| level(frame).is_some_and(|db| db > floor + RISE_DB);
    (range.0..range.1).find(|frame| (*frame..*frame + 3).all(loud))
}

/// The first frame of `range` whose colour is `colour`, and stays it for 3
/// frames.
fn overlay_start(frames: &[[f64; 3]], colour: [f64; 3], range: (usize, usize)) -> Option<usize> {
    let near = |frame: usize| {
        frames.get(frame).is_some_and(|found| {
            found
                .iter()
                .zip(colour)
                .all(|(value, wanted)| (value - wanted).abs() <= 40.0)
        })
    };
    (range.0..range.1).find(|frame| (*frame..*frame + 3).all(near))
}

/// Loudest 50 ms window of the 9 kHz tone during the speech, and the median
/// of the windows away from every region: (worst speech, nominal) in dB.
fn drop_levels(
    sound: &[f32],
    speech: &[(i64, i64)],
    regions: &[DuckRegion],
    end_us: i64,
) -> (f64, f64, usize) {
    let mut worst = f64::NEG_INFINITY;
    let mut windows = 0;
    for &(start, end) in speech {
        let (start, end) = (sample(start), sample(end).min(sound.len()));
        let mut at = start;
        while at + WINDOW <= end {
            worst = worst.max(tone_level(&sound[at..at + WINDOW], 9000.0));
            windows += 1;
            at += WINDOW;
        }
    }
    let margin = sample(100_000);
    let mut free = Vec::new();
    let mut cursor = margin;
    for region in regions {
        free.push((cursor, sample(region.attack_start).saturating_sub(margin)));
        cursor = sample(region.release_end) + margin;
    }
    free.push((
        cursor,
        sample(end_us).saturating_sub(margin).min(sound.len()),
    ));
    let mut levels = Vec::new();
    for (start, end) in free {
        let mut at = start;
        while at + WINDOW <= end {
            levels.push(tone_level(&sound[at..at + WINDOW], 9000.0));
            at += WINDOW;
        }
    }
    levels.sort_by(f64::total_cmp);
    (worst, levels[levels.len() / 2], windows)
}

#[test]
fn the_music_and_the_overlays_of_each_video_start_on_their_frame_of_the_sequence() {
    if available_h264_encoders(Path::new("ffmpeg")).is_empty() {
        assert!(
            std::env::var_os("AE_REQUIRE_H264").is_none(),
            "no H.264 encoder available, and AE_REQUIRE_H264 asks for a real export"
        );
        eprintln!("skipped: no H.264 encoder available");
        return;
    }
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fala-base.mp4");
    if !fixture.is_file() {
        assert!(
            std::env::var_os("AE_REQUIRE_FIXTURES").is_none(),
            "{} is missing, and AE_REQUIRE_FIXTURES asks for a real measure",
            fixture.display()
        );
        eprintln!("skipped: run `cargo xtask fixtures` first");
        return;
    }
    let dir = scratch("começos e ducking");
    let mut store = ProjectStore::create(&dir.join("projeto.autoedit"), "Faixas", "test").unwrap();

    // Two silent videos of 3 s around 4 s of the fixture with a voice, all
    // of the size and rate of the sequence.
    let silent = |name: &str| {
        let path = dir.join(name);
        ffmpeg(
            &[
                "-f",
                "lavfi",
                "-i",
                "color=c=gray:size=1280x720:rate=30",
                "-f",
                "lavfi",
                "-i",
                "anullsrc=r=48000:cl=mono",
                "-t",
                "3",
                "-c:v",
                "mpeg4",
                "-q:v",
                "4",
                "-c:a",
                "aac",
            ],
            &path,
        );
        path
    };
    let first = add(&mut store, &silent("antes da fala.mp4"));
    let speaking = add(&mut store, &fixture);
    let last = add(&mut store, &silent("depois da fala.mp4"));
    for asset in [&first, &speaking, &last] {
        analyse(&dir, asset);
    }
    let plan = [
        Planned {
            asset: first.clone(),
            frames: 90,
            hz: 3000.0,
            music_at: 30,
            colour: [255.0, 0.0, 0.0],
            overlay_at: 45,
        },
        Planned {
            asset: speaking.clone(),
            frames: 120,
            // Above the consonants of the voice: at 6 kHz they reach 25 dB
            // over the median, at 12 kHz under 18 dB.
            hz: 12_000.0,
            music_at: 60,
            colour: [0.0, 255.0, 0.0],
            overlay_at: 30,
        },
        Planned {
            asset: last.clone(),
            frames: 90,
            hz: 4500.0,
            music_at: 15,
            colour: [0.0, 0.0, 255.0],
            overlay_at: 60,
        },
    ];
    let us_of = |frames: usize| (frames as i64) * 1_000_000 / FPS as i64;
    for (index, planned) in plan.iter().enumerate() {
        ae_sequence::insert(
            &mut store,
            &planned.asset,
            SourceRange::new(Micros::ZERO, Micros(us_of(planned.frames))),
            index,
        )
        .unwrap();
        let tone = dir.join(format!("tom {index}.wav"));
        ffmpeg(
            &[
                "-f",
                "lavfi",
                "-i",
                &format!("sine=frequency={}:sample_rate=48000:duration=1", planned.hz),
                "-af",
                "volume=0.1",
            ],
            &tone,
        );
        let file = ae_tracks::probe_file(Path::new("ffprobe"), &tone)
            .unwrap()
            .file;
        let applied = ae_tracks::music::add_music(
            &mut store,
            &planned.asset,
            file,
            None,
            us_of(planned.music_at),
        )
        .unwrap();
        if planned.asset.id == speaking.id {
            ae_tracks::music::set_music_ducked(
                &mut store,
                &planned.asset,
                inserted(&applied),
                false,
            )
            .unwrap();
        }
        let picture = dir.join(format!("cor {index}.png"));
        let [r, g, b] = planned.colour.map(|value| value as u8);
        ffmpeg(
            &[
                "-f",
                "lavfi",
                "-i",
                &format!("color=c=0x{r:02x}{g:02x}{b:02x}:size=64x64"),
                "-frames:v",
                "1",
            ],
            &picture,
        );
        let file = ae_tracks::probe_file(Path::new("ffprobe"), &picture)
            .unwrap()
            .file;
        ae_tracks::overlay::add_overlay(
            &mut store,
            &planned.asset,
            file,
            us_of(planned.overlay_at),
        )
        .unwrap();
    }
    // The music of the sequence, ducked, over the whole of it.
    let total_frames: usize = plan.iter().map(|planned| planned.frames).sum();
    let end_us = us_of(total_frames);
    let high = dir.join("trilha 9 kHz.wav");
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            &format!(
                "sine=frequency=9000:sample_rate=48000:duration={}",
                total_frames / FPS + 1
            ),
            "-af",
            "volume=0.1",
        ],
        &high,
    );
    let file = ae_tracks::probe_file(Path::new("ffprobe"), &high)
        .unwrap()
        .file;
    ae_tracks::music::add_music(&mut store, Track::Sequence, file, None, 0).unwrap();

    let output = dir.join("sequência com faixas.mp4");
    export(&dir, &store, &output);
    let sound = decode(&output);
    let pictures = colours(&output, 0.88, 0.12);

    // The starts, expected without the program: the clips before, then the
    // instant inside the clip.
    let mut starts = Vec::new();
    let mut at = 0;
    for planned in &plan {
        let range = (at + 2, at + planned.frames);
        let music_expected = at + planned.music_at;
        let music = music_start(&sound, planned.hz, (at + 2, music_expected - 5), range);
        let overlay_expected = at + planned.overlay_at;
        let overlay = overlay_start(&pictures, planned.colour, range);
        starts.push(serde_json::json!({
            "kind": "music", "asset": planned.asset.id.0, "expected": music_expected, "measured": music
        }));
        starts.push(serde_json::json!({
            "kind": "overlay", "asset": planned.asset.id.0, "expected": overlay_expected, "measured": overlay
        }));
        at += planned.frames;
    }
    let within = |shift: i64| {
        starts.iter().all(|start| {
            let expected = start["expected"].as_i64().unwrap() + shift;
            start["measured"]
                .as_i64()
                .is_some_and(|measured| (measured - expected).abs() <= 1)
        })
    };

    // The drop, under the speech of the middle clip, in the time of the export.
    let preview = ae_batch::sequence_preview(
        &store,
        &Catalog::load(&dir.join("biblioteca"), &dir.join("importados")).unwrap(),
        &dir.join("cache"),
        ExportPreset::Original,
    )
    .unwrap();
    let clip_start = us_of(plan[0].frames);
    let clip_end = clip_start + us_of(plan[1].frames);
    let speech: Vec<(i64, i64)> = ae_tracks::ducking::speech_of(&speaking, &dir.join("cache"))
        .unwrap()
        .iter()
        .map(|range| (range.start.0 + clip_start, range.end.0 + clip_start))
        .filter_map(|(start, end)| {
            let (start, end) = (start.max(clip_start), end.min(clip_end));
            (end > start).then_some((start, end))
        })
        .collect();
    assert!(!speech.is_empty(), "the clip of the fixture has no speech");
    let (worst, nominal, speech_windows) = drop_levels(&sound, &speech, &preview.regions, end_us);

    // The clicks: the bus of the music of the sequence alone, a 220 Hz tone.
    let low = dir.join("trilha 220 Hz.wav");
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            &format!(
                "sine=frequency=220:sample_rate=48000:duration={}",
                total_frames / FPS + 1
            ),
            "-ac",
            "2",
            "-c:a",
            "pcm_f32le",
        ],
        &low,
    );
    let clips = [MusicClip {
        op: OpId(1),
        start_us: 0,
        end_us,
        params: MusicParams {
            file: ae_tracks::probe_file(Path::new("ffprobe"), &low)
                .unwrap()
                .file,
            trim_us: 0,
            volume_db: 0.0,
            fade_in_ms: 0,
            fade_out_ms: 0,
            ducked: true,
            beats: None,
        },
    }];
    let samples = sample(end_us);
    let mut bed = MusicBed::new(Path::new("ffmpeg"), &clips, &preview.regions).unwrap();
    let bus = through_flac(&dir, "barramento.flac", samples, |first, window| {
        bed.add(first, window)
            .map_err(|error| BusError::Bed(error.to_string()))
    });
    let mut level = clips.clone();
    level[0].params.ducked = false;
    let mut bed = MusicBed::new(Path::new("ffmpeg"), &level, &preview.regions).unwrap();
    let nominal_bus = through_flac(&dir, "nominal.flac", samples, |first, window| {
        bed.add(first, window)
            .map_err(|error| BusError::Bed(error.to_string()))
    });
    let margin = sample(20_000);
    let peak = nominal_bus[margin..samples - margin]
        .iter()
        .fold(0.0f64, |most, value| most.max(f64::from(value.abs())));
    assert!(peak > 0.0);
    // Filtered from the first sample, where the sine starts at zero: a
    // filter started in the middle of the sine would ring by itself.
    let click = |found: &[f32]| {
        let residual = high_pass(&found[..samples.min(found.len())]);
        let top = residual[margin..residual.len() - margin]
            .iter()
            .fold(0.0f64, |most, value| most.max(value.abs()));
        20.0 * (top / peak).max(1e-12).log10()
    };
    let sine: Vec<f32> = nominal_bus.clone();
    let stepped = preview.regions.clone();
    let depth = DuckingParams::default().depth_db;
    let control = through_flac(&dir, "controle.flac", samples, move |first, window| {
        for (index, pair) in window.chunks_exact_mut(2).enumerate() {
            let at = first as usize + index;
            let t = (at * 1_000_000 / RATE) as i64;
            let down = stepped
                .iter()
                .any(|region| region.speech_start <= t && t < region.speech_end);
            let gain = if down { 10f32.powf(-depth / 20.0) } else { 1.0 };
            let value = sine.get(at).copied().unwrap_or(0.0) * gain;
            pair[0] += value;
            pair[1] += value;
        }
        Ok(())
    });

    // The control of the drop: the same sequence with its ducking off.
    ae_tracks::ducking::set_ducking(
        &mut store,
        Track::Sequence,
        DuckingParams {
            enabled: false,
            ..DuckingParams::default()
        },
    )
    .unwrap();
    let flat = dir.join("sequência sem ducking.mp4");
    export(&dir, &store, &flat);
    let (flat_worst, flat_nominal, _) =
        drop_levels(&decode(&flat), &speech, &preview.regions, end_us);

    let line = serde_json::json!({
        "starts": starts,
        "within": within(0),
        "shiftedWithin": within(3),
        "dropDb": nominal - worst,
        "worstSpeechDb": worst,
        "nominalDb": nominal,
        "speechWindows": speech_windows,
        "regions": preview.regions.len(),
        "clickDb": click(&bus),
        "controlClickDb": click(&control),
        "controlDropDb": flat_nominal - flat_worst,
    });
    println!("METRIC {line}");
    assert!(within(0), "{line}");
    assert!(!within(3), "{line}");
    assert!(nominal - worst >= MIN_DROP_DB, "{line}");
    assert!(
        click(&bus) <= MAX_CLICK_DB && click(&control) > MAX_CLICK_DB,
        "{line}"
    );
    assert!(flat_nominal - flat_worst < MIN_DROP_DB, "{line}");
}
