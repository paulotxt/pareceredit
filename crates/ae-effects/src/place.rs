//! Where suggested effects go (ADR 0017, items 9 and 10): which triggers get
//! an effect, when it starts, which sound it plays and how loud.
//!
//! Everything here is in output time: the caller maps triggers and speech
//! through the cuts first. A pure function, so the rules can be checked on
//! its own output (S7-A1).

use serde::{Deserialize, Serialize};

use crate::generate::Category;

/// One minute, the window of the budget.
pub const BUDGET_WINDOW_US: i64 = 60_000_000;
/// How far a trigger may move to find a pause.
pub const MAX_SHIFT_US: i64 = 400_000;
/// Volume of an effect clear of speech, relative to the library level.
pub const DEFAULT_VOLUME_DB: f32 = -6.0;
/// Highest volume of an effect that touches speech.
pub const SPEECH_VOLUME_DB: f32 = -14.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Intensity {
    Low,
    Medium,
    High,
}

impl Intensity {
    /// Most effects in any window of a minute.
    pub fn budget(self) -> usize {
        match self {
            Intensity::Low => 2,
            Intensity::Medium => 4,
            Intensity::High => 8,
        }
    }

    /// Least time between the starts of two effects.
    pub fn min_interval_us(self) -> i64 {
        match self {
            Intensity::Low => 6_000_000,
            Intensity::Medium => 3_000_000,
            Intensity::High => 1_500_000,
        }
    }
}

/// What asks for an effect, in order of priority.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TriggerKind {
    /// A word marked as an impact: bass hit.
    Impact,
    /// A word marked as a highlight: pop.
    Highlight,
    /// A change of scene: transition.
    Scene,
    /// A caption block appearing: click when the template animates it,
    /// whoosh otherwise.
    BlockEntry { animated: bool },
}

impl TriggerKind {
    pub fn category(self) -> Category {
        match self {
            TriggerKind::Impact => Category::BassHit,
            TriggerKind::Highlight => Category::Pop,
            TriggerKind::Scene => Category::Transition,
            TriggerKind::BlockEntry { animated: true } => Category::Click,
            TriggerKind::BlockEntry { animated: false } => Category::Whoosh,
        }
    }

    fn priority(self) -> u8 {
        match self {
            TriggerKind::Impact => 0,
            TriggerKind::Highlight => 1,
            TriggerKind::Scene => 2,
            TriggerKind::BlockEntry { .. } => 3,
        }
    }

    /// Word effects belong on their word; the others may move to a pause.
    fn movable(self) -> bool {
        matches!(self, TriggerKind::Scene | TriggerKind::BlockEntry { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trigger {
    pub kind: TriggerKind,
    /// Output time of the trigger.
    pub at_us: i64,
    /// Names the trigger across runs (the word, the moment of the scene), so
    /// a refused suggestion is not made again.
    pub key: String,
}

/// A sound the engine may use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sound {
    pub id: String,
    pub category: Category,
    pub duration_us: i64,
}

/// An effect already in the edit that the engine must make room for (one the
/// user placed, or one kept from an earlier run).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fixed {
    pub start_us: i64,
    pub sound_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    pub key: String,
    pub kind: TriggerKind,
    pub sound_id: String,
    pub start_us: i64,
    pub duration_us: i64,
    pub volume_db: f32,
}

/// Whether `[start, end)` touches any of the sorted, disjoint `speech`
/// ranges.
pub fn touches_speech(speech: &[(i64, i64)], start: i64, end: i64) -> bool {
    let first = speech.partition_point(|&(_, speech_end)| speech_end <= start);
    speech
        .get(first)
        .is_some_and(|&(speech_start, _)| speech_start < end)
}

/// The start nearest to `at` (at most [`MAX_SHIFT_US`] away) where `length`
/// fits without touching speech, if any.
fn nearest_pause(speech: &[(i64, i64)], at: i64, length: i64) -> Option<i64> {
    if !touches_speech(speech, at, at + length) {
        return Some(at);
    }
    // Candidates: right after the end of a stretch of speech, or so the
    // effect ends right at the start of one.
    let mut best: Option<i64> = None;
    for &(start, end) in speech {
        if start > at + MAX_SHIFT_US + length || end < at - MAX_SHIFT_US {
            continue;
        }
        for candidate in [end, start - length] {
            if candidate < 0 || (candidate - at).abs() > MAX_SHIFT_US {
                continue;
            }
            if touches_speech(speech, candidate, candidate + length) {
                continue;
            }
            if best.is_none_or(|current| (candidate - at).abs() < (current - at).abs()) {
                best = Some(candidate);
            }
        }
    }
    best
}

/// Whether one more effect starting at `start` keeps the budget in every
/// window of a minute, given the starts already taken (sorted).
fn within_budget(taken: &[i64], start: i64, budget: usize) -> bool {
    // The fullest window that holds `start` begins at one of the starts in
    // the minute before it, or at `start` itself.
    let from = taken.partition_point(|&other| other < start - BUDGET_WINDOW_US + 1);
    let mut window_starts: Vec<i64> = taken[from..]
        .iter()
        .copied()
        .filter(|&other| other <= start)
        .collect();
    window_starts.push(start);
    window_starts.into_iter().all(|window| {
        let end = window + BUDGET_WINDOW_US;
        let inside = taken
            .iter()
            .filter(|&&other| other >= window && other < end)
            .count();
        inside + usize::from(start >= window && start < end) <= budget
    })
}

fn far_enough(taken: &[i64], start: i64, interval: i64) -> bool {
    let at = taken.partition_point(|&other| other < start);
    let before = at.checked_sub(1).and_then(|index| taken.get(index));
    let after = taken.get(at);
    before.is_none_or(|&other| start - other >= interval)
        && after.is_none_or(|&other| other - start >= interval)
}

/// Places effects for `triggers`, skipping the keys in `refused`, around
/// the `fixed` effects and the `speech` (sorted, disjoint output ranges).
pub fn place(
    triggers: &[Trigger],
    speech: &[(i64, i64)],
    library: &[Sound],
    fixed: &[Fixed],
    intensity: Intensity,
    refused: &std::collections::BTreeSet<String>,
) -> Vec<Placement> {
    let longest = |category: Category| {
        library
            .iter()
            .filter(|sound| sound.category == category)
            .map(|sound| sound.duration_us)
            .max()
    };
    // Where each usable trigger would start.
    let mut candidates: Vec<(&Trigger, i64)> = triggers
        .iter()
        .filter(|trigger| !refused.contains(&trigger.key) && trigger.at_us >= 0)
        .filter_map(|trigger| {
            let length = longest(trigger.kind.category())?;
            let start = if trigger.kind.movable() {
                nearest_pause(speech, trigger.at_us, length).unwrap_or(trigger.at_us)
            } else {
                trigger.at_us
            };
            Some((trigger, start))
        })
        .collect();
    candidates
        .sort_by_key(|(trigger, start)| (trigger.kind.priority(), *start, trigger.key.clone()));

    let mut taken: Vec<i64> = fixed.iter().map(|effect| effect.start_us).collect();
    taken.sort_unstable();
    let mut chosen: Vec<(&Trigger, i64)> = Vec::new();
    for (trigger, start) in candidates {
        if far_enough(&taken, start, intensity.min_interval_us())
            && within_budget(&taken, start, intensity.budget())
        {
            let at = taken.partition_point(|&other| other < start);
            taken.insert(at, start);
            chosen.push((trigger, start));
        }
    }
    chosen.sort_by_key(|(trigger, start)| (*start, trigger.key.clone()));

    // Sounds: never the same file as the effect just before, counting the
    // fixed ones.
    let previous_of = |start: i64, placed: &[Placement]| -> Option<String> {
        let fixed_before = fixed
            .iter()
            .filter(|effect| effect.start_us < start)
            .max_by_key(|effect| effect.start_us);
        let placed_before = placed.last();
        match (fixed_before, placed_before) {
            (Some(fixed), Some(placed)) if fixed.start_us > placed.start_us => {
                Some(fixed.sound_id.clone())
            }
            (_, Some(placed)) => Some(placed.sound_id.clone()),
            (Some(fixed), None) => Some(fixed.sound_id.clone()),
            (None, None) => None,
        }
    };
    let mut placements: Vec<Placement> = Vec::new();
    for (index, (trigger, start)) in chosen.into_iter().enumerate() {
        let previous = previous_of(start, &placements);
        let options: Vec<&Sound> = library
            .iter()
            .filter(|sound| sound.category == trigger.kind.category())
            .collect();
        let next_fixed = fixed
            .iter()
            .filter(|effect| effect.start_us > start)
            .min_by_key(|effect| effect.start_us)
            .map(|effect| effect.sound_id.as_str());
        let sound = (0..options.len())
            .map(|offset| options[(index + offset) % options.len()])
            .find(|sound| {
                Some(sound.id.as_str()) != previous.as_deref()
                    && Some(sound.id.as_str()) != next_fixed
            });
        let Some(sound) = sound else {
            continue;
        };
        let volume_db = if touches_speech(speech, start, start + sound.duration_us) {
            SPEECH_VOLUME_DB
        } else {
            DEFAULT_VOLUME_DB
        };
        placements.push(Placement {
            key: trigger.key.clone(),
            kind: trigger.kind,
            sound_id: sound.id.clone(),
            start_us: start,
            duration_us: sound.duration_us,
            volume_db,
        });
    }
    placements
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    use proptest::prelude::*;

    fn library() -> Vec<Sound> {
        Category::ALL
            .iter()
            .flat_map(|&category| {
                (0..4).map(move |variant| Sound {
                    id: format!("{}-{}", category.as_str(), variant + 1),
                    category,
                    duration_us: 300_000 + i64::from(variant) * 250_000,
                })
            })
            .collect()
    }

    fn trigger(kind: TriggerKind, at_us: i64, key: &str) -> Trigger {
        Trigger {
            kind,
            at_us,
            key: key.into(),
        }
    }

    #[test]
    fn a_scene_change_on_speech_moves_to_the_pause() {
        let speech = [(0, 5_000_000), (5_600_000, 9_000_000)];
        let placed = place(
            &[trigger(TriggerKind::Scene, 4_900_000, "scene")],
            &speech,
            &library(),
            &[],
            Intensity::Medium,
            &BTreeSet::new(),
        );
        assert_eq!(placed.len(), 1);
        // The longest transition (1.05 s) does not fit the 0.6 s pause, so
        // the effect stays and is ducked.
        assert_eq!(placed[0].start_us, 4_900_000);
        assert_eq!(placed[0].volume_db, SPEECH_VOLUME_DB);

        let speech = [(0, 5_000_000), (7_000_000, 9_000_000)];
        let placed = place(
            &[trigger(TriggerKind::Scene, 4_900_000, "scene")],
            &speech,
            &library(),
            &[],
            Intensity::Medium,
            &BTreeSet::new(),
        );
        assert_eq!(placed[0].start_us, 5_000_000);
        assert_eq!(placed[0].volume_db, DEFAULT_VOLUME_DB);
    }

    #[test]
    fn impact_wins_over_a_block_entry_and_refused_keys_stay_out() {
        let triggers = [
            trigger(
                TriggerKind::BlockEntry { animated: false },
                1_000_000,
                "entry",
            ),
            trigger(TriggerKind::Impact, 2_000_000, "word:7"),
            trigger(TriggerKind::Highlight, 10_000_000, "word:9"),
        ];
        let placed = place(
            &triggers,
            &[],
            &library(),
            &[],
            Intensity::Medium,
            &BTreeSet::new(),
        );
        let keys: Vec<&str> = placed.iter().map(|p| p.key.as_str()).collect();
        assert_eq!(keys, ["word:7", "word:9"]);
        assert!(placed[0].sound_id.starts_with("bass_hit"));
        assert!(placed[1].sound_id.starts_with("pop"));

        let refused = BTreeSet::from(["word:7".to_owned()]);
        let placed = place(&triggers, &[], &library(), &[], Intensity::Medium, &refused);
        let keys: Vec<&str> = placed.iter().map(|p| p.key.as_str()).collect();
        assert_eq!(keys, ["entry", "word:9"]);
    }

    fn kind() -> impl Strategy<Value = TriggerKind> {
        prop_oneof![
            Just(TriggerKind::Impact),
            Just(TriggerKind::Highlight),
            Just(TriggerKind::Scene),
            any::<bool>().prop_map(|animated| TriggerKind::BlockEntry { animated }),
        ]
    }

    fn intensity() -> impl Strategy<Value = Intensity> {
        prop_oneof![
            Just(Intensity::Low),
            Just(Intensity::Medium),
            Just(Intensity::High)
        ]
    }

    /// Sorted, disjoint stretches of speech over ten minutes.
    fn speech() -> impl Strategy<Value = Vec<(i64, i64)>> {
        prop::collection::vec((0i64..600_000, 1i64..8_000), 0..80).prop_map(|mut spans| {
            spans.sort_unstable();
            let mut out: Vec<(i64, i64)> = Vec::new();
            for (start_ms, length_ms) in spans {
                let start = start_ms * 1000;
                let end = start + length_ms * 1000;
                match out.last_mut() {
                    Some(last) if start <= last.1 => last.1 = last.1.max(end),
                    _ => out.push((start, end)),
                }
            }
            out
        })
    }

    fn fixed() -> impl Strategy<Value = Vec<Fixed>> {
        prop::collection::vec((0i64..600_000, 0usize..40), 0..6).prop_map(|items| {
            let library = library();
            let mut fixed: Vec<Fixed> = items
                .into_iter()
                .map(|(start_ms, sound)| Fixed {
                    start_us: start_ms * 1000,
                    sound_id: library[sound].id.clone(),
                })
                .collect();
            fixed.sort_by_key(|effect| effect.start_us);
            fixed
        })
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(512))]

        /// S7-A1: the rules hold on whatever the engine places.
        #[test]
        fn the_rules_hold_on_every_placement(
            triggers in prop::collection::vec((kind(), 0i64..600_000), 0..300),
            speech in speech(),
            fixed in fixed(),
            intensity in intensity(),
            refused_every in 0usize..6,
        ) {
            let triggers: Vec<Trigger> = triggers
                .into_iter()
                .enumerate()
                .map(|(index, (kind, at_ms))| trigger(kind, at_ms * 1000, &format!("t{index}")))
                .collect();
            let refused: BTreeSet<String> = triggers
                .iter()
                .enumerate()
                .filter(|(index, _)| refused_every > 0 && index % refused_every == 0)
                .map(|(_, trigger)| trigger.key.clone())
                .collect();
            let placed = place(&triggers, &speech, &library(), &fixed, intensity, &refused);

            // Every effect, the fixed ones included, in output order.
            let mut all: Vec<(i64, String)> = placed
                .iter()
                .map(|p| (p.start_us, p.sound_id.clone()))
                .chain(fixed.iter().map(|f| (f.start_us, f.sound_id.clone())))
                .collect();
            all.sort();

            for placement in &placed {
                // Nothing refused comes back.
                prop_assert!(!refused.contains(&placement.key));
                // The budget holds in the minute starting at every effect.
                let inside = all
                    .iter()
                    .filter(|(start, _)| {
                        *start >= placement.start_us && *start < placement.start_us + BUDGET_WINDOW_US
                    })
                    .count();
                prop_assert!(inside <= intensity.budget());
                // So does the least interval, to every other effect: only the
                // effect itself is closer than it.
                let close = all
                    .iter()
                    .filter(|(start, _)| (start - placement.start_us).abs() < intensity.min_interval_us())
                    .count();
                prop_assert_eq!(close, 1);
                // No effect over speech louder than the ducked level.
                if touches_speech(&speech, placement.start_us, placement.start_us + placement.duration_us) {
                    prop_assert!(placement.volume_db <= SPEECH_VOLUME_DB);
                }
            }
            // Within the minute before each suggestion too: every window
            // holding a suggestion.
            for placement in &placed {
                for (window, _) in all.iter().filter(|(s, _)| *s <= placement.start_us && *s > placement.start_us - BUDGET_WINDOW_US) {
                    let inside = all.iter().filter(|(s, _)| *s >= *window && *s < window + BUDGET_WINDOW_US).count();
                    prop_assert!(inside <= intensity.budget());
                }
            }
            // Never the same file twice in a row.
            for pair in all.windows(2) {
                let touches_suggestion = placed.iter().any(|p| p.start_us == pair[0].0 || p.start_us == pair[1].0);
                if touches_suggestion {
                    prop_assert_ne!(&pair[0].1, &pair[1].1);
                }
            }
        }
    }
}
