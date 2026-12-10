//! Which silences to cut and which breaths to turn down.

use ae_core::ops::{Anchor, OpId, OpKind, OpState, Operation, Origin, SourceRange};
use ae_core::project::AssetId;
use ae_core::time::Micros;
use ae_core::timemap::TimeMap;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Name under which this module signs its operations.
pub const CUTS_MODULE: &str = "cuts";

/// A cut shorter than this is not worth a join.
const SHORTEST_CUT: Micros = Micros::from_millis(40);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Intensity {
    Soft,
    Balanced,
    Dynamic,
}

/// What to do with a breath that is left in the result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum BreathHandling {
    Keep,
    /// Turn it down by this much, in hundredths of a dB (a negative number).
    Attenuate {
        gain_cdb: i32,
    },
    /// Remove it, together with the silence around it.
    Cut,
}

/// The rules of one run. The presets are those of the specification; the
/// custom mode is this struct with other values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CutParams {
    /// Only silences longer than this are cut.
    pub min_silence: Micros,
    /// What is left of a cut silence is never shorter than this.
    pub kept_pause: Micros,
    /// Silence kept just before speech starts.
    pub margin_before: Micros,
    /// Silence kept just after speech ends.
    pub margin_after: Micros,
    pub breaths: BreathHandling,
}

impl CutParams {
    pub const fn preset(intensity: Intensity) -> Self {
        match intensity {
            Intensity::Soft => Self {
                min_silence: Micros::from_millis(1000),
                kept_pause: Micros::from_millis(350),
                margin_before: Micros::from_millis(120),
                margin_after: Micros::from_millis(180),
                breaths: BreathHandling::Keep,
            },
            Intensity::Balanced => Self {
                min_silence: Micros::from_millis(600),
                kept_pause: Micros::from_millis(250),
                margin_before: Micros::from_millis(90),
                margin_after: Micros::from_millis(140),
                breaths: BreathHandling::Attenuate { gain_cdb: -1200 },
            },
            Intensity::Dynamic => Self {
                min_silence: Micros::from_millis(300),
                kept_pause: Micros::from_millis(120),
                margin_before: Micros::from_millis(60),
                margin_after: Micros::from_millis(100),
                breaths: BreathHandling::Attenuate { gain_cdb: -1500 },
            },
        }
    }

    /// How much silence stays after the speech and before the next speech
    /// when a silence between two stretches of speech is cut: the margins,
    /// stretched in proportion when together they are under the kept pause.
    fn kept_between(&self) -> (Micros, Micros) {
        let (after, before) = (
            self.margin_after.max(Micros::ZERO),
            self.margin_before.max(Micros::ZERO),
        );
        let margins = after + before;
        if margins >= self.kept_pause || margins == Micros::ZERO {
            // With no margins at all the kept pause goes after the speech.
            let after = if margins == Micros::ZERO {
                self.kept_pause.max(Micros::ZERO)
            } else {
                after
            };
            return (after, before);
        }
        let extra = self.kept_pause - margins;
        let extra_after =
            Micros((i128::from(extra.0) * i128::from(after.0) / i128::from(margins.0)) as i64);
        (after + extra_after, before + (extra - extra_after))
    }
}

/// What the analyses found in one media file.
#[derive(Debug, Clone, Copy)]
pub struct CutInput<'a> {
    pub asset_id: AssetId,
    pub duration: Micros,
    /// Stretches of speech, sorted and not overlapping.
    pub speech: &'a [SourceRange],
    /// Breaths, all of them outside `speech`.
    pub breaths: &'a [SourceRange],
}

fn operation(
    asset_id: AssetId,
    kind: OpKind,
    range: SourceRange,
    params: serde_json::Value,
    confidence: Option<f32>,
    run_id: i64,
) -> Operation {
    Operation {
        id: OpId(0),
        kind,
        anchor: Anchor::Source {
            asset_id,
            at: range.start,
        },
        range,
        params,
        origin: Origin::Auto {
            run_id,
            module: CUTS_MODULE.to_owned(),
        },
        state: OpState::Suggested,
        pinned: false,
        confidence,
        revision: 0,
    }
}

/// The silences of the file: before the first speech, between stretches of
/// speech and after the last. `with_breaths` false makes a breath count as
/// sound, which splits the silence that contains it.
fn silences(input: &CutInput<'_>, with_breaths: bool) -> Vec<SourceRange> {
    let mut sounds: Vec<SourceRange> = input.speech.to_vec();
    if !with_breaths {
        sounds.extend_from_slice(input.breaths);
        sounds.sort();
    }
    let mut silences = Vec::new();
    let mut cursor = Micros::ZERO;
    for sound in sounds {
        if sound.start > cursor {
            silences.push(SourceRange::new(cursor, sound.start));
        }
        cursor = cursor.max(sound.end);
    }
    if input.duration > cursor {
        silences.push(SourceRange::new(cursor, input.duration));
    }
    silences
}

/// How sure the engine is about cutting a silence: one that barely passes
/// the minimum is a coin toss for the review queue, one twice as long or
/// more is certain.
fn confidence(silence: SourceRange, params: &CutParams) -> f32 {
    let minimum = params.min_silence.0.max(1) as f32;
    let over = (silence.duration().0 as f32 - minimum) / minimum;
    (0.5 + 0.5 * over).clamp(0.5, 1.0)
}

/// Suggests the cuts and breath attenuations for one media file. The
/// operations come without ids, as suggestions, signed by run `run_id`.
pub fn suggest(input: &CutInput<'_>, params: &CutParams, run_id: i64) -> Vec<Operation> {
    let (kept_after, kept_before) = params.kept_between();
    // A breath is silence to cut through only when breaths are to be cut;
    // otherwise it is a sound to keep, with the same margins as speech.
    let cut_breaths = params.breaths == BreathHandling::Cut;

    let mut operations = Vec::new();
    for silence in silences(input, cut_breaths) {
        if silence.duration() <= params.min_silence {
            continue;
        }
        // At the very start there is no speech to trail off, and at the very
        // end none about to start: only one margin applies there.
        let after = if silence.start == Micros::ZERO {
            Micros::ZERO
        } else {
            kept_after
        };
        let before = if silence.end >= input.duration {
            Micros::ZERO
        } else {
            kept_before
        };
        let cut = SourceRange::new(silence.start + after, silence.end - before);
        if cut.duration() < SHORTEST_CUT {
            continue;
        }
        operations.push(operation(
            input.asset_id,
            OpKind::Cut,
            cut,
            json!({ "reason": "silence" }),
            Some(confidence(silence, params)),
            run_id,
        ));
    }

    if let BreathHandling::Attenuate { gain_cdb } = params.breaths {
        for &breath in input.breaths {
            operations.push(operation(
                input.asset_id,
                OpKind::Volume,
                breath,
                json!({ "reason": "breath", "gain_cdb": gain_cdb }),
                // The breath detector answers yes or no: there is no
                // measure of how sure it is to show.
                None,
                run_id,
            ));
        }
    }
    operations.sort_by_key(|operation| (operation.range.start, operation.kind != OpKind::Cut));
    operations
}

/// The stretches the accepted cuts remove, and the time map they give.
pub fn accepted_cuts(operations: &[Operation], duration: Micros) -> TimeMap {
    let cuts: Vec<SourceRange> = operations
        .iter()
        .filter(|operation| operation.kind == OpKind::Cut && operation.state == OpState::Accepted)
        .map(|operation| operation.range)
        .collect();
    TimeMap::from_cuts(duration, &cuts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(start: i64, end: i64) -> SourceRange {
        SourceRange::new(Micros::from_millis(start), Micros::from_millis(end))
    }

    fn as_ms(range: SourceRange) -> (i64, i64) {
        (range.start.0 / 1000, range.end.0 / 1000)
    }

    fn cuts(operations: &[Operation]) -> Vec<(i64, i64)> {
        operations
            .iter()
            .filter(|operation| operation.kind == OpKind::Cut)
            .map(|operation| as_ms(operation.range))
            .collect()
    }

    /// Speech 1-3 s, 4.5-6 s and 6.8-9 s in a 10 s file.
    fn input<'a>(speech: &'a [SourceRange], breaths: &'a [SourceRange]) -> CutInput<'a> {
        CutInput {
            asset_id: AssetId(1),
            duration: Micros::from_millis(10_000),
            speech,
            breaths,
        }
    }

    const SPEECH: [(i64, i64); 3] = [(1000, 3000), (4500, 6000), (6800, 9000)];

    fn speech() -> Vec<SourceRange> {
        SPEECH.iter().map(|&(start, end)| ms(start, end)).collect()
    }

    #[test]
    fn the_presets_are_those_of_the_specification() {
        let soft = CutParams::preset(Intensity::Soft);
        assert_eq!(soft.min_silence, Micros::from_millis(1000));
        assert_eq!(soft.breaths, BreathHandling::Keep);
        let dynamic = CutParams::preset(Intensity::Dynamic);
        assert_eq!(
            (dynamic.margin_before, dynamic.margin_after),
            (Micros::from_millis(60), Micros::from_millis(100))
        );
        assert_eq!(
            CutParams::preset(Intensity::Balanced).breaths,
            BreathHandling::Attenuate { gain_cdb: -1200 }
        );
    }

    #[test]
    fn margins_stretch_to_the_kept_pause() {
        // Soft: 180 + 120 = 300 ms of margins for a 350 ms pause.
        let (after, before) = CutParams::preset(Intensity::Soft).kept_between();
        assert_eq!((after.0 / 1000, before.0 / 1000), (210, 140));
        // Dynamic: the margins (160 ms) already exceed the 120 ms pause.
        let (after, before) = CutParams::preset(Intensity::Dynamic).kept_between();
        assert_eq!((after.0 / 1000, before.0 / 1000), (100, 60));
        let bare = CutParams {
            margin_before: Micros::ZERO,
            margin_after: Micros::ZERO,
            ..CutParams::preset(Intensity::Dynamic)
        };
        assert_eq!(
            bare.kept_between(),
            (Micros::from_millis(120), Micros::ZERO)
        );
    }

    #[test]
    fn each_intensity_cuts_the_silences_it_should() {
        let speech = speech();
        let input = input(&speech, &[]);
        // Silences: 0-1 s, 3-4.5 s, 6-6.8 s, 9-10 s.
        // Soft cuts only what is longer than 1 s: the middle one.
        assert_eq!(
            cuts(&suggest(&input, &CutParams::preset(Intensity::Soft), 1)),
            [(3210, 4360)]
        );
        // Balanced (over 0.6 s; keeps 153 ms after and 97 ms before, the
        // margins stretched to 250 ms): all four.
        assert_eq!(
            cuts(&suggest(&input, &CutParams::preset(Intensity::Balanced), 1)),
            [(0, 902), (3152, 4402), (6152, 6702), (9152, 10_000)]
        );
        // Dynamic (over 0.3 s; 100 ms after, 60 ms before).
        assert_eq!(
            cuts(&suggest(&input, &CutParams::preset(Intensity::Dynamic), 1)),
            [(0, 940), (3100, 4440), (6100, 6740), (9100, 10_000)]
        );
    }

    #[test]
    fn a_cut_never_touches_speech_or_its_margins() {
        let speech = speech();
        for intensity in [Intensity::Soft, Intensity::Balanced, Intensity::Dynamic] {
            let params = CutParams::preset(intensity);
            for operation in suggest(&input(&speech, &[]), &params, 1) {
                for word in &speech {
                    let before_speech = word.start - operation.range.end;
                    let after_speech = operation.range.start - word.end;
                    assert!(
                        before_speech >= params.margin_before
                            || after_speech >= params.margin_after
                            || operation.range.end <= word.start
                                && operation.range.start >= word.end,
                        "{intensity:?}: {:?} against {word:?}",
                        operation.range
                    );
                    assert!(!operation.range.overlaps(*word));
                }
            }
        }
    }

    #[test]
    fn breaths_are_kept_turned_down_or_cut() {
        let speech = speech();
        // A breath in the long silence, 3.6-3.95 s.
        let breaths = [ms(3600, 3950)];
        let input = input(&speech, &breaths);

        // Balanced keeps the breath, with margins around it like speech,
        // and turns it down. The silence before it (600 ms) is not over
        // the minimum; the one after (550 ms) is not either.
        let balanced = suggest(&input, &CutParams::preset(Intensity::Balanced), 7);
        assert_eq!(cuts(&balanced), [(0, 902), (6152, 6702), (9152, 10_000)]);
        let volume: Vec<&Operation> = balanced
            .iter()
            .filter(|operation| operation.kind == OpKind::Volume)
            .collect();
        assert_eq!(volume.len(), 1);
        assert_eq!(as_ms(volume[0].range), (3600, 3950));
        assert_eq!(volume[0].params["gain_cdb"], -1200);
        assert_eq!(volume[0].confidence, None);
        assert_eq!(
            volume[0].origin,
            Origin::Auto {
                run_id: 7,
                module: "cuts".into()
            }
        );

        // Dynamic cuts the shorter silences on both sides of the breath.
        let dynamic = suggest(&input, &CutParams::preset(Intensity::Dynamic), 1);
        assert_eq!(
            cuts(&dynamic),
            [
                (0, 940),
                (3100, 3540),
                (4050, 4440),
                (6100, 6740),
                (9100, 10_000)
            ]
        );

        // Soft keeps breaths and does nothing to them.
        let soft = suggest(&input, &CutParams::preset(Intensity::Soft), 1);
        assert!(soft.iter().all(|operation| operation.kind == OpKind::Cut));

        // Cutting breaths: the breath is silence like the rest.
        let cut_them = CutParams {
            breaths: BreathHandling::Cut,
            ..CutParams::preset(Intensity::Dynamic)
        };
        let all_cut = suggest(&input, &cut_them, 1);
        assert_eq!(
            cuts(&all_cut),
            [(0, 940), (3100, 4440), (6100, 6740), (9100, 10_000)]
        );
        assert!(all_cut
            .iter()
            .all(|operation| operation.kind == OpKind::Cut));
    }

    #[test]
    fn confidence_grows_with_the_length_of_the_silence() {
        let params = CutParams::preset(Intensity::Dynamic);
        assert_eq!(confidence(ms(0, 300), &params), 0.5);
        assert!((confidence(ms(0, 450), &params) - 0.75).abs() < 0.01);
        assert_eq!(confidence(ms(0, 900), &params), 1.0);
    }

    #[test]
    fn silence_and_nothing_are_handled() {
        // No speech at all: one cut for the whole file.
        let empty = input(&[], &[]);
        assert_eq!(
            cuts(&suggest(&empty, &CutParams::preset(Intensity::Soft), 1)),
            [(0, 10_000)]
        );
        // Speech from start to end: nothing to cut.
        let full = [ms(0, 10_000)];
        assert!(suggest(
            &input(&full, &[]),
            &CutParams::preset(Intensity::Dynamic),
            1
        )
        .is_empty());
    }

    #[test]
    fn only_accepted_cuts_shape_the_time_map() {
        let speech = speech();
        let mut operations = suggest(
            &input(&speech, &[]),
            &CutParams::preset(Intensity::Dynamic),
            1,
        );
        let duration = Micros::from_millis(10_000);
        assert_eq!(
            accepted_cuts(&operations, duration).output_duration(),
            duration
        );
        operations[1].state = OpState::Accepted;
        operations[2].state = OpState::Rejected;
        let map = accepted_cuts(&operations, duration);
        assert_eq!(map.cuts(), [ms(3100, 4440)]);
        assert_eq!(map.output_duration(), Micros::from_millis(10_000 - 1340));
    }
}
