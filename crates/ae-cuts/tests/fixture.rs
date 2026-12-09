//! Criteria S2-A1 and S2-A2 on the synthetic fixture: the cuts made from
//! what the analyses detect against the cuts made from the answer key.
//! Skipped when the fixtures have not been generated (`cargo xtask
//! fixtures`); `cargo xtask accept --sprint 2` measures the same and does
//! not skip.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use ae_analysis::{NoisinessBuilder, VadParams, VoiceActivityBuilder, VAD_SAMPLE_RATE};
use ae_core::ops::{OpKind, Operation, SourceRange};
use ae_core::project::AssetId;
use ae_core::time::Micros;
use ae_cuts::{suggest, CutInput, CutParams, Intensity};
use ae_media::decode_mono_f32_stream;
use ae_tasks::CancelToken;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
}

fn span(value: &serde_json::Value) -> SourceRange {
    SourceRange::new(
        Micros(value["start_us"].as_i64().unwrap()),
        Micros(value["end_us"].as_i64().unwrap()),
    )
}

/// What the answer key says: speech (everything outside the listed
/// silences), breaths, words and the length of the file.
struct Known {
    silences: Vec<SourceRange>,
    speech: Vec<SourceRange>,
    breaths: Vec<SourceRange>,
    words: Vec<SourceRange>,
    duration: Micros,
}

fn known() -> Option<Known> {
    let text = std::fs::read_to_string(fixtures().join("manifest.json")).ok()?;
    let manifest: serde_json::Value = serde_json::from_str(&text).unwrap();
    let silences = manifest.pointer("/transcript/silences")?.as_array()?;
    let duration = Micros(manifest["files"][0]["duration_us"].as_i64().unwrap());
    let mut speech = Vec::new();
    let mut cursor = Micros::ZERO;
    for silence in silences.iter().map(span) {
        if silence.start > cursor {
            speech.push(SourceRange::new(cursor, silence.start));
        }
        cursor = silence.end;
    }
    if duration > cursor {
        speech.push(SourceRange::new(cursor, duration));
    }
    Some(Known {
        silences: silences.iter().map(span).collect(),
        speech,
        breaths: silences
            .iter()
            .filter_map(|silence| silence.get("breath"))
            .map(span)
            .collect(),
        words: manifest["transcript"]["words"]
            .as_array()
            .unwrap()
            .iter()
            .map(span)
            .collect(),
        duration,
    })
}

/// Speech and breaths as the analyses find them in the clean fixture.
fn detected() -> (Vec<SourceRange>, Vec<SourceRange>, Micros) {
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
    let breaths = noisiness.finish().breaths(&activity, &speech);
    (speech, breaths, activity.duration())
}

fn cut_ranges(operations: &[Operation]) -> Vec<SourceRange> {
    operations
        .iter()
        .filter(|operation| operation.kind == OpKind::Cut)
        .map(|operation| operation.range)
        .collect()
}

#[test]
fn cuts_match_the_answer_key_in_every_intensity() {
    let Some(known) = known() else {
        eprintln!("skipped: tests/fixtures is missing (run `cargo xtask fixtures`)");
        return;
    };
    let (speech, breaths, duration) = detected();

    for intensity in [Intensity::Soft, Intensity::Balanced, Intensity::Dynamic] {
        let params = CutParams::preset(intensity);
        // A silence whose true length is within 50 ms of the minimum can
        // fall on either side of it with a detection error the criterion
        // allows: whether it is cut is not a mistake either way.
        let borderline: Vec<SourceRange> = known
            .silences
            .iter()
            .copied()
            .filter(|silence| (silence.duration() - params.min_silence).0.abs() <= 50_000)
            .collect();
        let decided = |cuts: Vec<SourceRange>| -> Vec<SourceRange> {
            cuts.into_iter()
                .filter(|cut| !borderline.iter().any(|silence| silence.overlaps(*cut)))
                .collect()
        };
        let expected = cut_ranges(&suggest(
            &CutInput {
                asset_id: AssetId(1),
                duration: known.duration,
                speech: &known.speech,
                breaths: &known.breaths,
            },
            &params,
            1,
        ));
        let expected = decided(expected);
        let found = cut_ranges(&suggest(
            &CutInput {
                asset_id: AssetId(1),
                duration,
                speech: &speech,
                breaths: &breaths,
            },
            &params,
            1,
        ));
        let found = decided(found);
        eprintln!(
            "{intensity:?}: {} borderline silences left out",
            borderline.len()
        );

        // S2-A1: edges of the cuts within 50 ms of where the answer key
        // puts them. The first and last instants of the file do not count.
        let inner = |edge: &Micros| edge.0 > 0 && edge.0 < known.duration.0 - 50_000;
        let expected_edges: Vec<Micros> = expected
            .iter()
            .flat_map(|cut| [cut.start, cut.end])
            .filter(inner)
            .collect();
        let errors: Vec<i64> = found
            .iter()
            .flat_map(|cut| [cut.start, cut.end])
            .filter(inner)
            .map(|edge| {
                expected_edges
                    .iter()
                    .map(|expected| (expected.0 - edge.0).abs())
                    .min()
                    .unwrap_or(i64::MAX)
                    / 1000
            })
            .collect();
        let within = errors.iter().filter(|&&error| error <= 50).count();

        // S2-A2: no cut takes more than 30 ms of a word.
        let invasion = found
            .iter()
            .flat_map(|cut| {
                known
                    .words
                    .iter()
                    .filter_map(|word| cut.intersection(*word))
            })
            .map(|common| common.duration().0 / 1000)
            .max()
            .unwrap_or(0);

        eprintln!(
            "{intensity:?}: {} cuts ({} expected); {within} of {} edges within 50 ms, \
             worst {} ms; worst invasion of a word {invasion} ms",
            found.len(),
            expected.len(),
            errors.len(),
            errors.iter().max().copied().unwrap_or(0),
        );
        assert_eq!(
            found.len(),
            expected.len(),
            "{intensity:?}: {found:?} / {expected:?}"
        );
        assert!(!errors.is_empty(), "{intensity:?}: nothing was cut");
        assert!(
            within * 100 >= errors.len() * 95,
            "{intensity:?}: only {within} of {} edges within 50 ms: {errors:?}",
            errors.len()
        );
        assert!(
            invasion <= 30,
            "{intensity:?}: a cut takes {invasion} ms of a word"
        );
    }
}
