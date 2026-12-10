//! The voice detector against the synthetic fixtures, whose silences are
//! known. Skipped when the fixtures have not been generated
//! (`cargo xtask fixtures`); `cargo xtask accept --sprint 2` measures the
//! same thing and does not skip.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use ae_analysis::{NoisinessBuilder, VadParams, VoiceActivityBuilder, VAD_SAMPLE_RATE};
use ae_core::ops::SourceRange;
use ae_core::time::Micros;
use ae_media::decode_mono_f32_stream;
use ae_tasks::CancelToken;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
}

/// Silences of the answer key, as (start, end) in microseconds.
fn known_silences() -> Option<Vec<(i64, i64)>> {
    let text = std::fs::read_to_string(fixtures().join("manifest.json")).ok()?;
    let manifest: serde_json::Value = serde_json::from_str(&text).unwrap();
    let silences = manifest.pointer("/transcript/silences")?.as_array()?;
    Some(
        silences
            .iter()
            .map(|silence| {
                (
                    silence["start_us"].as_i64().unwrap(),
                    silence["end_us"].as_i64().unwrap(),
                )
            })
            .collect(),
    )
}

fn speech_of(file: &str) -> (Vec<SourceRange>, Micros) {
    let mut builder = VoiceActivityBuilder::new().unwrap();
    let mut failed = None;
    decode_mono_f32_stream(
        Path::new("ffmpeg"),
        &fixtures().join(file),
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

/// The stretches without speech, from the start to the end of the file.
fn silences_between(speech: &[SourceRange], duration: Micros) -> Vec<(i64, i64)> {
    let mut silences = Vec::new();
    let mut cursor = 0;
    for range in speech {
        if range.start.0 > cursor {
            silences.push((cursor, range.start.0));
        }
        cursor = range.end.0;
    }
    if duration.0 > cursor {
        silences.push((cursor, duration.0));
    }
    silences
}

/// Distance from each known edge (inside the file) to the nearest detected
/// edge, in milliseconds.
fn edge_errors(known: &[(i64, i64)], found: &[(i64, i64)], duration: Micros) -> Vec<i64> {
    let found_edges: Vec<i64> = found
        .iter()
        .flat_map(|&(start, end)| [start, end])
        .collect();
    known
        .iter()
        .flat_map(|&(start, end)| [start, end])
        // The first and last instants of the file are not edges of speech.
        .filter(|&edge| edge > 0 && edge < duration.0 - 1000)
        .map(|edge| {
            found_edges
                .iter()
                .map(|&other| (other - edge).abs())
                .min()
                .unwrap_or(i64::MAX)
                / 1000
        })
        .collect()
}

/// Words of the answer key, as (start, end) in microseconds.
fn known_words() -> Vec<(i64, i64)> {
    let text = std::fs::read_to_string(fixtures().join("manifest.json")).unwrap();
    let manifest: serde_json::Value = serde_json::from_str(&text).unwrap();
    manifest["transcript"]["words"]
        .as_array()
        .unwrap()
        .iter()
        .map(|word| {
            (
                word["start_us"].as_i64().unwrap(),
                word["end_us"].as_i64().unwrap(),
            )
        })
        .collect()
}

/// The longest stretch, in milliseconds, that a detected silence takes from
/// a known word.
fn worst_invasion(found: &[(i64, i64)], words: &[(i64, i64)]) -> i64 {
    found
        .iter()
        .flat_map(|&(start, end)| {
            words
                .iter()
                .map(move |&(word_start, word_end)| end.min(word_end) - start.max(word_start))
        })
        .max()
        .unwrap_or(0)
        .max(0)
        / 1000
}

/// What the detector must achieve on one fixture.
struct Target {
    /// Known edges that must be found within 50 ms, of the 22.
    edges_within_50_ms: usize,
    worst_edge_ms: i64,
    /// Longest stretch of a known word that may be taken for silence.
    worst_invasion_ms: i64,
}

fn check(file: &str, target: &Target) {
    let Some(known) = known_silences() else {
        eprintln!("skipped: tests/fixtures is missing (run `cargo xtask fixtures`)");
        return;
    };
    let (speech, duration) = speech_of(file);
    let found = silences_between(&speech, duration);
    let errors = edge_errors(&known, &found, duration);
    let within = errors.iter().filter(|&&error| error <= 50).count();
    let worst = errors.iter().copied().max().unwrap_or(0);
    let invasion = worst_invasion(&found, &known_words());
    eprintln!(
        "{file}: {within} of {} known edges within 50 ms, worst {worst} ms; \
         {} silences found for {} known (the others are pauses between words); \
         worst invasion of a word {invasion} ms",
        errors.len(),
        found.len(),
        known.len(),
    );
    assert!(within >= target.edges_within_50_ms, "{file}: {errors:?}");
    assert!(worst <= target.worst_edge_ms, "{file}: {errors:?}");
    assert!(
        invasion <= target.worst_invasion_ms,
        "{file}: a silence takes {invasion} ms of a word: {found:?}"
    );
}

/// Criteria S2-A1 and S2-A2 at the level of the detector: every known edge
/// within 50 ms and no word invaded by more than 30 ms.
const CLEAN: Target = Target {
    edges_within_50_ms: 22,
    worst_edge_ms: 50,
    worst_invasion_ms: 30,
};

#[test]
fn clean_speech_edges_are_within_fifty_milliseconds() {
    check("fala-base.mp4", &CLEAN);
}

#[test]
fn the_path_with_accents_gives_the_same_result() {
    check("ação e vídeos/fala base.mp4", &CLEAN);
}

/// At 10 dB of signal to noise the quiet end of some words is under the
/// noise and the model lets go early (docs/adr/0011). The margins of the
/// cuts engine exist for this; here the detector only has to stay close.
#[test]
fn noisy_speech_stays_close() {
    check(
        "fala-ruido-snr10.mp4",
        &Target {
            edges_within_50_ms: 17,
            worst_edge_ms: 150,
            worst_invasion_ms: 200,
        },
    );
}

/// Breaths of the answer key, as (start, end) in microseconds.
fn known_breaths() -> Option<Vec<(i64, i64)>> {
    let text = std::fs::read_to_string(fixtures().join("manifest.json")).ok()?;
    let manifest: serde_json::Value = serde_json::from_str(&text).unwrap();
    let silences = manifest.pointer("/transcript/silences")?.as_array()?;
    Some(
        silences
            .iter()
            .filter_map(|silence| silence.get("breath"))
            .map(|breath| {
                (
                    breath["start_us"].as_i64().unwrap(),
                    breath["end_us"].as_i64().unwrap(),
                )
            })
            .collect(),
    )
}

#[test]
fn the_two_breaths_are_found_and_nothing_else() {
    let Some(known) = known_breaths() else {
        eprintln!("skipped: tests/fixtures is missing (run `cargo xtask fixtures`)");
        return;
    };
    let mut voice = VoiceActivityBuilder::new().unwrap();
    let mut noisiness = NoisinessBuilder::new();
    decode_mono_f32_stream(
        Path::new("ffmpeg"),
        &fixtures().join("fala-base.mp4"),
        0,
        VAD_SAMPLE_RATE,
        &CancelToken::new(),
        |samples| {
            voice.push(samples).unwrap();
            noisiness.push(samples);
        },
    )
    .unwrap();
    let activity = voice.finish().unwrap();
    let speech = activity.speech_ranges(&VadParams::default());
    let breaths: Vec<(i64, i64)> = noisiness
        .finish()
        .breaths(&activity, &speech)
        .iter()
        .map(|range| (range.start.0, range.end.0))
        .collect();
    eprintln!("breaths found: {breaths:?}; known: {known:?}");
    assert_eq!(breaths.len(), known.len(), "{breaths:?}");
    for (found, expected) in breaths.iter().zip(&known) {
        // The bursts fade in and out, so their edges are soft.
        assert!(
            (found.0 - expected.0).abs() <= 80_000,
            "{found:?} for {expected:?}"
        );
        assert!(
            (found.1 - expected.1).abs() <= 80_000,
            "{found:?} for {expected:?}"
        );
    }
}
