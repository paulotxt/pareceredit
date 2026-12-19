//! The sequence of several videos (docs/adr/0025-decisoes-da-sprint-13.md).
//!
//! A clip is a stretch of one video, in source time, with a rank that gives
//! its place. Its position in the sequence is never stored: it is the sum of
//! the output lengths of the clips before it (invariant 2). Inside a clip the
//! cuts of its video still close the gaps, so a clip is a window of the
//! edited timeline of its video: from the output time of its entry to the
//! output time of its exit.

use serde::{Deserialize, Serialize};

use crate::ops::{Anchor, OpId, OpKind, OpState, Operation, SourceRange};
use crate::project::AssetId;
use crate::time::{FrameRate, Micros, Rational};
use crate::timemap::TimeMap;

/// Room left between two ranks, so a clip can move between any two
/// neighbours with one update (ADR 0025, item 2).
pub const RANK_STEP: i64 = 1 << 20;

/// The length a new transition gets (ADR 0030, item 3).
pub const DEFAULT_TRANSITION: Micros = Micros::from_millis(500);
/// The longest a transition may be (ADR 0030, item 3).
pub const MAX_TRANSITION: Micros = Micros::from_millis(3000);
/// The fewest frames a transition takes in the export (ADR 0030, item 3).
pub const MIN_TRANSITION_FRAMES: i64 = 2;

/// How one clip comes after the one before it (ADR 0030, item 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransitionKind {
    /// The clip leaving fades while the clip coming in appears.
    Dissolve,
    /// The clip leaving goes dark up to the cut; the one coming in lights
    /// up after it.
    Black,
}

/// The transition into a clip from the clip before it: centred on the cut,
/// it moves nothing in the sequence (ADR 0030, items 1 and 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transition {
    pub kind: TransitionKind,
    /// The length asked for, in the time of the sequence.
    #[serde(rename = "duration_us")]
    pub duration: Micros,
}

/// What a clip operation keeps in its parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipParams {
    pub rank: i64,
    /// The transition from the clip before; left out of the parameters when
    /// there is none, so a project without transitions stores the same bytes
    /// as before (ADR 0030, item 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<Transition>,
}

/// The frames a transition of `duration` takes at `rate` between a clip of
/// `frames_out` frames and the next one of `frames_in`: `(before, after)`
/// the cut, or `None` when it does not fit (ADR 0030, items 3 and 5).
///
/// `D` is the duration rounded to frames, at least two. The cut splits it,
/// `⌊D/2⌋` before and the rest after. Each clip gives a transition at most
/// `⌊(N − 1)/2⌋` of its `N` frames, so a clip with a transition at both ends
/// keeps at least one frame of its own; a longer transition is shortened
/// until both sides fit.
pub fn transition_frames(
    duration: Micros,
    rate: FrameRate,
    frames_out: i64,
    frames_in: i64,
) -> Option<(i64, i64)> {
    let asked = rate.round_to_frame(duration).max(MIN_TRANSITION_FRAMES);
    let room_out = (frames_out - 1).max(0) / 2;
    let room_in = (frames_in - 1).max(0) / 2;
    // The longest D whose halves fit: ⌊D/2⌋ ≤ room_out and ⌈D/2⌉ ≤ room_in.
    let longest = (2 * room_out + 1).min(2 * room_in);
    let frames = asked.min(longest);
    (frames >= MIN_TRANSITION_FRAMES).then(|| (frames / 2, frames - frames / 2))
}

/// A transition as the export makes it: `before` frames of the clip
/// leaving and `after` frames of the clip coming in, around the cut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransitionWindow {
    pub kind: TransitionKind,
    pub before: i64,
    pub after: i64,
}

/// The window of the transition into each clip, given the transition each
/// asks for and the frames each keeps at `rate`; `None` where there is none
/// or it does not fit. A clip with no frame is left out of the program, so
/// a transition joins the nearest clips before and after that have frames
/// (ADR 0030, items 3 and 5). The export, the timeline and the interchange
/// files all take their windows from here.
pub fn transition_windows(
    entries: &[Option<Transition>],
    frames: &[i64],
    rate: FrameRate,
) -> Vec<Option<TransitionWindow>> {
    let mut previous: Option<i64> = None;
    frames
        .iter()
        .enumerate()
        .map(|(index, &count)| {
            if count <= 0 {
                return None;
            }
            let window = previous.and_then(|before_frames| {
                let entry = entries.get(index).copied().flatten()?;
                let (before, after) =
                    transition_frames(entry.duration, rate, before_frames, count)?;
                Some(TransitionWindow {
                    kind: entry.kind,
                    before,
                    after,
                })
            });
            previous = Some(count);
            window
        })
        .collect()
}

/// One clip of the sequence, as stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SequenceClip {
    pub id: OpId,
    pub asset_id: AssetId,
    /// Entry and exit in the time of the video.
    pub source: SourceRange,
    pub rank: i64,
    /// The transition from the clip before it; it does not apply to the
    /// first clip of the sequence.
    pub entry: Option<Transition>,
}

impl SequenceClip {
    /// The clip an operation stores, or `None` for any other operation and
    /// for a clip whose parameters cannot be read.
    pub fn of(operation: &Operation) -> Option<Self> {
        if operation.kind != OpKind::Clip || operation.state != OpState::Accepted {
            return None;
        }
        let Anchor::Source { asset_id, .. } = operation.anchor else {
            return None;
        };
        let params: ClipParams = serde_json::from_value(operation.params.clone()).ok()?;
        Some(Self {
            id: operation.id,
            asset_id,
            source: operation.range,
            rank: params.rank,
            entry: params.entry,
        })
    }
}

/// The clips of a project, in the order of the sequence: by rank, and by id
/// when two ranks are equal.
pub fn clips_of(operations: &[Operation]) -> Vec<SequenceClip> {
    let mut clips: Vec<SequenceClip> = operations.iter().filter_map(SequenceClip::of).collect();
    clips.sort_by_key(|clip| (clip.rank, clip.id));
    clips
}

/// A clip with its place in the sequence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlacedClip {
    pub clip: SequenceClip,
    /// Where the clip starts, in sequence time.
    pub start: Micros,
    /// Its length in the sequence: the output length of its stretch.
    pub duration: Micros,
    /// Output time of its entry in the edited timeline of its video.
    pub output_start: Micros,
}

impl PlacedClip {
    pub fn end(&self) -> Micros {
        self.start + self.duration
    }
}

/// Where a sequence instant comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SequencePoint {
    /// Index of the clip in the sequence.
    pub index: usize,
    pub asset_id: AssetId,
    /// The instant of the video shown there.
    pub source: Micros,
}

/// Conversion between the time of the sequence and the time of its videos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SequenceMap {
    placed: Vec<PlacedClip>,
    duration: Micros,
}

impl SequenceMap {
    /// Places `clips`, already in order, with the time map of each video.
    /// A clip whose video has no map is left out: its video is gone.
    pub fn new<'a>(
        clips: &[SequenceClip],
        map_of: impl Fn(AssetId) -> Option<&'a TimeMap>,
    ) -> Self {
        let mut placed = Vec::with_capacity(clips.len());
        let mut start = Micros::ZERO;
        for &clip in clips {
            let Some(map) = map_of(clip.asset_id) else {
                continue;
            };
            let output_start = map.to_output_clamped(clip.source.start);
            let output_end = map.to_output_clamped(clip.source.end).max(output_start);
            let duration = output_end - output_start;
            placed.push(PlacedClip {
                clip,
                start,
                duration,
                output_start,
            });
            start += duration;
        }
        Self {
            placed,
            duration: start,
        }
    }

    pub fn clips(&self) -> &[PlacedClip] {
        &self.placed
    }

    pub fn duration(&self) -> Micros {
        self.duration
    }

    /// The clip shown at a sequence instant, `[start, end)`; clips of no
    /// length are never shown.
    pub fn clip_at(&self, at: Micros) -> Option<usize> {
        if at < Micros::ZERO || at >= self.duration {
            return None;
        }
        let index = self.placed.partition_point(|placed| placed.end() <= at);
        (index < self.placed.len()).then_some(index)
    }

    /// The video instant shown at a sequence instant.
    pub fn to_source<'a>(
        &self,
        at: Micros,
        map_of: impl Fn(AssetId) -> Option<&'a TimeMap>,
    ) -> Option<SequencePoint> {
        let index = self.clip_at(at)?;
        let placed = self.placed[index];
        let map = map_of(placed.clip.asset_id)?;
        let source = map.to_source(placed.output_start + (at - placed.start))?;
        Some(SequencePoint {
            index,
            asset_id: placed.clip.asset_id,
            source,
        })
    }

    /// The sequence instant where clip `index` shows the video instant
    /// `source`, or `None` when that instant is cut or outside the clip.
    pub fn to_sequence(&self, index: usize, source: Micros, map: &TimeMap) -> Option<Micros> {
        let placed = self.placed.get(index)?;
        if !placed.clip.source.contains(source) {
            return None;
        }
        let output = map.to_output(source)?;
        let inside = output - placed.output_start;
        (inside >= Micros::ZERO && inside < placed.duration).then(|| placed.start + inside)
    }

    /// The kept stretches of the video inside clip `index`, in source time
    /// and in order: what the clip shows.
    pub fn kept(&self, index: usize, map: &TimeMap) -> Vec<SourceRange> {
        let Some(placed) = self.placed.get(index) else {
            return Vec::new();
        };
        map.pieces()
            .iter()
            .filter_map(|piece| piece.source.intersection(placed.clip.source))
            .collect()
    }
}

/// The rank of a clip put between `before` and `after` (either may be
/// missing), or `None` when there is no room left and the ranks must be
/// numbered again with [`renumbered`].
pub fn rank_between(before: Option<i64>, after: Option<i64>) -> Option<i64> {
    match (before, after) {
        (None, None) => Some(0),
        (Some(before), None) => before.checked_add(RANK_STEP),
        (None, Some(after)) => after.checked_sub(RANK_STEP),
        (Some(before), Some(after)) => {
            let middle = before + (after - before) / 2;
            (middle > before && middle < after).then_some(middle)
        }
    }
}

/// Ranks for `count` clips in order, `RANK_STEP` apart.
pub fn renumbered(count: usize) -> Vec<i64> {
    (0..count as i64).map(|index| index * RANK_STEP).collect()
}

/// The smallest frame `n` of a program at `rate` whose middle,
/// `(n + ½) / rate`, is at or after `at_us`.
fn first_middle_at(at_us: i64, rate: Rational) -> i64 {
    let (num, den) = (i128::from(rate.num()), i128::from(rate.den()));
    let over = 2 * i128::from(at_us) * num - 1_000_000 * den;
    let by = 2_000_000 * den;
    let n = over.div_euclid(by) + i128::from(over.rem_euclid(by) != 0);
    i64::try_from(n).unwrap_or(if n < 0 { i64::MIN } else { i64::MAX })
}

/// The frames `[first, end)` of a program at `rate` that an overlay of the
/// sequence from `start_us` to `end_us` of the program is shown on: those
/// whose middle `m_n = (n + ½) / rate` falls in `[start_us, end_us)`
/// (ADR 0031, item 10). Counted in integers, so the export and the measure
/// never disagree on a frame.
pub fn overlay_frames(start_us: i64, end_us: i64, rate: Rational) -> (i64, i64) {
    let first = first_middle_at(start_us, rate).max(0);
    (first, first_middle_at(end_us, rate).max(first))
}

/// The opacity of an overlay of the sequence on frame `n` of the program
/// (ADR 0031, item 10): `opacity × min(1, (m_n − start) / fade_in) ×
/// min(1, (end − m_n) / fade_out)`, taken at the middle of the frame so the
/// first frame of a fade is not invisible; a fade of zero counts 1, and a
/// frame the overlay is not shown on is 0.
pub fn overlay_alpha(
    n: i64,
    rate: Rational,
    (start_us, end_us): (i64, i64),
    (fade_in_us, fade_out_us): (i64, i64),
    opacity: f64,
) -> f64 {
    let (first, end) = overlay_frames(start_us, end_us, rate);
    if n < first || n >= end {
        return 0.0;
    }
    let middle = (n as f64 + 0.5) * rate.den() as f64 / rate.num() as f64;
    let ramp = |from: f64, fade_us: i64| {
        if fade_us <= 0 {
            1.0
        } else {
            (from / (fade_us as f64 / 1e6)).min(1.0)
        }
    };
    let alpha = opacity
        * ramp(middle - start_us as f64 / 1e6, fade_in_us)
        * ramp(end_us as f64 / 1e6 - middle, fade_out_us);
    alpha.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use proptest::prelude::*;

    use super::*;

    fn range(start: i64, end: i64) -> SourceRange {
        SourceRange::new(Micros(start), Micros(end))
    }

    fn clip(id: i64, asset: i64, start: i64, end: i64, rank: i64) -> SequenceClip {
        SequenceClip {
            entry: None,
            id: OpId(id),
            asset_id: AssetId(asset),
            source: range(start, end),
            rank,
        }
    }

    #[test]
    fn clips_follow_each_other_and_their_cuts_close() {
        // Video 1: 10 s with 2–3 s cut. Video 2: 5 s, no cuts.
        let maps: HashMap<i64, TimeMap> = HashMap::from([
            (
                1,
                TimeMap::from_cuts(Micros(10_000_000), &[range(2_000_000, 3_000_000)]),
            ),
            (2, TimeMap::identity(Micros(5_000_000))),
        ]);
        let get = |asset: AssetId| maps.get(&asset.0);
        let clips = [
            clip(1, 1, 1_000_000, 4_000_000, 0),
            clip(2, 2, 0, 5_000_000, RANK_STEP),
            clip(3, 1, 1_000_000, 4_000_000, 2 * RANK_STEP),
        ];
        let map = SequenceMap::new(&clips, get);
        let lengths: Vec<i64> = map.clips().iter().map(|placed| placed.duration.0).collect();
        // 1–4 s of video 1 minus the 1 s cut, twice; all of video 2.
        assert_eq!(lengths, vec![2_000_000, 5_000_000, 2_000_000]);
        assert_eq!(map.duration(), Micros(9_000_000));
        let refs = |asset: AssetId| maps.get(&asset.0);
        // 1.5 s into the sequence is past the closed cut: 1 s kept from 1 s
        // to 2 s, then 0.5 s after 3 s.
        assert_eq!(
            map.to_source(Micros(1_500_000), refs),
            Some(SequencePoint {
                index: 0,
                asset_id: AssetId(1),
                source: Micros(3_500_000)
            })
        );
        assert_eq!(
            map.to_source(Micros(2_000_000), refs)
                .map(|point| point.index),
            Some(1)
        );
        assert_eq!(map.to_source(Micros(9_000_000), refs), None);
        // The repeated clip finds the same instant at its own place.
        let video = &maps[&1];
        assert_eq!(
            map.to_sequence(0, Micros(3_500_000), video),
            Some(Micros(1_500_000))
        );
        assert_eq!(
            map.to_sequence(2, Micros(3_500_000), video),
            Some(Micros(8_500_000))
        );
        assert_eq!(map.to_sequence(0, Micros(2_500_000), video), None);
        assert_eq!(
            map.kept(0, video),
            vec![range(1_000_000, 2_000_000), range(3_000_000, 4_000_000)]
        );
    }

    #[test]
    fn a_clip_inside_a_cut_has_no_length_and_is_never_shown() {
        let video = TimeMap::from_cuts(Micros(10_000_000), &[range(2_000_000, 6_000_000)]);
        let clips = [
            clip(1, 1, 3_000_000, 5_000_000, 0),
            clip(2, 1, 0, 1_000_000, 1),
        ];
        let map = SequenceMap::new(&clips, |_| Some(&video));
        assert_eq!(map.clips()[0].duration, Micros::ZERO);
        assert_eq!(map.clip_at(Micros::ZERO), Some(1));
    }

    #[test]
    fn ranks_leave_room_and_tell_when_there_is_none() {
        assert_eq!(rank_between(None, None), Some(0));
        assert_eq!(rank_between(Some(0), None), Some(RANK_STEP));
        assert_eq!(rank_between(None, Some(0)), Some(-RANK_STEP));
        assert_eq!(rank_between(Some(0), Some(RANK_STEP)), Some(RANK_STEP / 2));
        assert_eq!(rank_between(Some(4), Some(5)), None);
        assert_eq!(renumbered(3), vec![0, RANK_STEP, 2 * RANK_STEP]);
    }

    #[test]
    fn the_clip_of_an_operation_is_read_back() {
        let operation = Operation {
            id: OpId(7),
            kind: OpKind::Clip,
            anchor: Anchor::Source {
                asset_id: AssetId(3),
                at: Micros(1_000),
            },
            range: range(1_000, 9_000),
            params: serde_json::json!({ "rank": 42 }),
            origin: crate::ops::Origin::Manual,
            state: OpState::Accepted,
            pinned: true,
            confidence: None,
            revision: 1,
        };
        assert_eq!(
            SequenceClip::of(&operation),
            Some(clip(7, 3, 1_000, 9_000, 42))
        );
        let cut = Operation {
            kind: OpKind::Cut,
            ..operation.clone()
        };
        assert_eq!(SequenceClip::of(&cut), None);
        assert_eq!(clips_of(&[operation, cut]).len(), 1);
    }

    /// Random videos (cuts sorted, apart) and clips over them.
    fn case() -> impl Strategy<Value = (Vec<TimeMap>, Vec<SequenceClip>)> {
        let video = (
            1_000_000i64..600_000_000,
            prop::collection::vec((0.0f64..1.0, 0.0f64..0.05), 0..30),
        )
            .prop_map(|(duration, cuts)| {
                let cuts: Vec<SourceRange> = cuts
                    .into_iter()
                    .map(|(at, length)| {
                        let start = (at * duration as f64) as i64;
                        let end = (start + (length * duration as f64) as i64 + 1).min(duration);
                        range(start, end)
                    })
                    .collect();
                TimeMap::from_cuts(Micros(duration), &cuts)
            });
        prop::collection::vec(video, 1..4)
            .prop_flat_map(|videos| {
                let count = videos.len();
                let durations: Vec<i64> =
                    videos.iter().map(|map| map.source_duration().0).collect();
                let clip = (0..count, 0.0f64..1.0, 0.0f64..1.0).prop_map(move |(asset, a, b)| {
                    let duration = durations[asset] as f64;
                    let (low, high) = if a < b { (a, b) } else { (b, a) };
                    (
                        asset,
                        (low * duration) as i64,
                        ((high * duration) as i64).max((low * duration) as i64 + 1),
                    )
                });
                (Just(videos), prop::collection::vec(clip, 1..20))
            })
            .prop_map(|(videos, raw)| {
                let clips = raw
                    .into_iter()
                    .enumerate()
                    .map(|(index, (asset, start, end))| {
                        clip(
                            index as i64,
                            asset as i64,
                            start,
                            end,
                            index as i64 * RANK_STEP,
                        )
                    })
                    .collect();
                (videos, clips)
            })
    }

    /// The answer key of the TypeScript mirror (`features/timeline/sequence.ts`):
    /// seeded sequences over videos with cuts, the place and length of every
    /// clip as computed here, and what `to_source` gives at every edge of
    /// every kept piece and at points between them. The Vitest file compares
    /// the mirror with it, to the microsecond. `UPDATE_SEQUENCE_FIXTURE=1`
    /// writes it again; otherwise the committed file must match.
    #[test]
    fn the_answer_key_of_the_typescript_mirror_is_up_to_date() {
        // A small linear congruential generator: the same numbers everywhere.
        let mut seed: u64 = 0x5eed_2026;
        let mut next = |below: i64| -> i64 {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((seed >> 33) % (below.max(1) as u64)) as i64
        };
        let mut cases = Vec::new();
        for _ in 0..24 {
            let count = 1 + next(3);
            let mut videos = Vec::new();
            let mut maps = Vec::new();
            for asset in 0..count {
                let duration = 2_000_000 + next(600_000_000);
                let mut cuts = Vec::new();
                for _ in 0..next(25) {
                    let start = next(duration);
                    let end = (start + 1 + next(3_000_000)).min(duration);
                    cuts.push(range(start, end));
                }
                let map = TimeMap::from_cuts(Micros(duration), &cuts);
                let merged: Vec<[i64; 2]> = map
                    .cuts()
                    .iter()
                    .map(|cut| [cut.start.0, cut.end.0])
                    .collect();
                videos.push(serde_json::json!({
                    "assetId": asset + 1,
                    "durationUs": duration,
                    "cuts": merged,
                }));
                maps.push(map);
            }
            let mut clips = Vec::new();
            for index in 0..(1 + next(12)) {
                let asset = next(count);
                let duration = maps[asset as usize].source_duration().0;
                let a = next(duration);
                let b = next(duration);
                let (start, end) = (a.min(b), a.max(b).max(a.min(b) + 1));
                clips.push(clip(index + 1, asset + 1, start, end, index * RANK_STEP));
            }
            let get = |asset: AssetId| maps.get(asset.0 as usize - 1);
            let map = SequenceMap::new(&clips, get);
            let mut points = Vec::new();
            let mut probe = |at: i64| {
                let point = map.to_source(Micros(at), get);
                points.push(serde_json::json!({
                    "atUs": at,
                    "point": point.map(|point| serde_json::json!({
                        "index": point.index,
                        "assetId": point.asset_id.0,
                        "sourceUs": point.source.0,
                    })),
                }));
            };
            for (index, placed) in map.clips().iter().enumerate() {
                let video = &maps[placed.clip.asset_id.0 as usize - 1];
                let mut at = placed.start.0;
                for piece in map.kept(index, video) {
                    probe(at);
                    probe(at + (piece.end - piece.start).0 / 2);
                    at += (piece.end - piece.start).0;
                    probe(at - 1);
                }
            }
            probe(-1);
            probe(map.duration().0);
            cases.push(serde_json::json!({
                "videos": videos,
                "clips": map.clips().iter().map(|placed| serde_json::json!({
                    "id": placed.clip.id.0,
                    "assetId": placed.clip.asset_id.0,
                    "startUs": placed.clip.source.start.0,
                    "endUs": placed.clip.source.end.0,
                    "atUs": placed.start.0,
                    "durationUs": placed.duration.0,
                })).collect::<Vec<_>>(),
                "durationUs": map.duration().0,
                "points": points,
            }));
        }
        let text = format!("{}\n", serde_json::to_string(&cases).unwrap_or_default());
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../apps/desktop/src/features/timeline/sequence.fixture.json");
        if std::env::var_os("UPDATE_SEQUENCE_FIXTURE").is_some() {
            std::fs::write(&path, &text).unwrap_or_default();
        }
        let committed = std::fs::read_to_string(&path)
            .unwrap_or_default()
            .replace("\r\n", "\n");
        assert!(
            committed == text,
            "sequence.fixture.json is out of date; run: \
             UPDATE_SEQUENCE_FIXTURE=1 cargo test -p ae-core answer_key"
        );
    }

    proptest! {
        /// Every kept edge of every clip goes to the sequence and back to
        /// the same instant of the same clip, and the clips are laid end to
        /// end with nothing between them.
        #[test]
        fn edges_go_there_and_back((videos, clips) in case()) {
            let get = |asset: AssetId| videos.get(asset.0 as usize);
            let refs = |asset: AssetId| videos.get(asset.0 as usize);
            let map = SequenceMap::new(&clips, get);
            let mut end = Micros::ZERO;
            for (index, placed) in map.clips().iter().enumerate() {
                prop_assert_eq!(placed.start, end);
                end = placed.end();
                let video = &videos[placed.clip.asset_id.0 as usize];
                let kept = map.kept(index, video);
                let total: i64 = kept.iter().map(|piece| (piece.end - piece.start).0).sum();
                prop_assert_eq!(total, placed.duration.0);
                for piece in kept {
                    let at = map.to_sequence(index, piece.start, video);
                    prop_assert!(at.is_some());
                    let at = at.unwrap_or_default();
                    let back = map.to_source(at, refs);
                    prop_assert_eq!(back.map(|point| point.index), Some(index));
                    prop_assert_eq!(back.map(|point| point.source), Some(piece.start));
                    let last = piece.end - Micros(1);
                    let at_last = map.to_sequence(index, last, video);
                    prop_assert_eq!(at_last.and_then(|at| map.to_source(at, refs)).map(|point| point.source), Some(last));
                }
            }
            prop_assert_eq!(end, map.duration());
        }

        /// Control: a map that puts one clip 1 µs late is caught by the
        /// same check of the edges.
        #[test]
        fn control_a_shifted_clip_is_caught((videos, clips) in case()) {
            let get = |asset: AssetId| videos.get(asset.0 as usize);
            let map = SequenceMap::new(&clips, get);
            let Some(index) = map.clips().iter().position(|placed| placed.duration > Micros(1)) else {
                return Ok(());
            };
            let mut broken = map.clone();
            broken.placed[index].start += Micros(1);
            let video = &videos[map.clips()[index].clip.asset_id.0 as usize];
            let piece = map.kept(index, video)[0];
            prop_assert_ne!(
                broken.to_sequence(index, piece.start, video),
                map.to_sequence(index, piece.start, video)
            );
        }
    }

    #[test]
    fn a_transition_is_split_at_the_cut_and_kept_inside_both_clips() {
        let rate = FrameRate::new(30, 1).unwrap();
        // 500 ms at 30 fps: 15 frames, 7 before the cut and 8 after.
        assert_eq!(
            transition_frames(Micros::from_millis(500), rate, 100, 100),
            Some((7, 8))
        );
        // Never fewer than two frames.
        assert_eq!(
            transition_frames(Micros::from_millis(1), rate, 100, 100),
            Some((1, 1))
        );
        // A short clip gives at most (N - 1) / 2 frames: 10 frames give 4.
        assert_eq!(
            transition_frames(Micros::from_millis(500), rate, 10, 100),
            Some((4, 5))
        );
        assert_eq!(
            transition_frames(Micros::from_millis(500), rate, 100, 10),
            Some((4, 4))
        );
        // A clip of three frames with a transition at both ends keeps one.
        let (_, after) = transition_frames(Micros::from_millis(500), rate, 100, 3).unwrap();
        let (before, _) = transition_frames(Micros::from_millis(500), rate, 3, 100).unwrap();
        assert_eq!((before, after), (1, 1));
        assert!(3 - before - after >= 1);
        // One frame leaves no room at all.
        assert_eq!(
            transition_frames(Micros::from_millis(500), rate, 1, 100),
            None
        );
        assert_eq!(
            transition_frames(Micros::from_millis(500), rate, 100, 2),
            None
        );
    }

    proptest! {
        #[test]
        fn a_transition_always_leaves_a_frame_of_each_clip(
            duration in 1i64..4_000_000,
            frames_out in 1i64..400,
            frames_in in 1i64..400,
            num in prop::sample::select(vec![(24, 1), (25, 1), (30_000, 1001), (30, 1), (60, 1)]),
        ) {
            let rate = FrameRate::new(num.0, num.1).unwrap();
            if let Some((before, after)) =
                transition_frames(Micros(duration), rate, frames_out, frames_in)
            {
                prop_assert!(before + after >= MIN_TRANSITION_FRAMES);
                prop_assert!(before <= (frames_out - 1) / 2);
                prop_assert!(after <= (frames_in - 1) / 2);
                prop_assert!(before + after <= rate.round_to_frame(Micros(duration)).max(2));
                prop_assert!(after - before <= 1 && after >= before);
            }
        }
    }

    #[test]
    fn the_parameters_of_a_clip_without_a_transition_do_not_change() {
        let plain = ClipParams {
            rank: 7,
            entry: None,
        };
        assert_eq!(serde_json::to_string(&plain).unwrap(), r#"{"rank":7}"#);
        let read: ClipParams = serde_json::from_str(r#"{"rank":7}"#).unwrap();
        assert_eq!(read, plain);
        let with = ClipParams {
            rank: 7,
            entry: Some(Transition {
                kind: TransitionKind::Black,
                duration: Micros::from_millis(500),
            }),
        };
        let text = serde_json::to_string(&with).unwrap();
        assert_eq!(
            text,
            r#"{"rank":7,"entry":{"kind":"black","duration_us":500000}}"#
        );
        assert_eq!(serde_json::from_str::<ClipParams>(&text).unwrap(), with);
    }

    /// The numbers the preview's copy of the formula is tested with
    /// (`sequenceOverlay.test.ts`).
    #[test]
    fn an_overlay_is_shown_and_faded_by_the_middle_of_each_frame() {
        let rate = Rational::new(30, 1).unwrap();
        // 1 s to 3 s: the frame 29 has its middle at 0.9833 s, the 30 at 1.0167 s.
        assert_eq!(overlay_frames(1_000_000, 3_000_000, rate), (30, 90));
        // A start on the middle of a frame shows that frame.
        assert_eq!(overlay_frames(1_016_667, 3_000_000, rate).0, 31);
        assert_eq!(overlay_frames(1_016_666, 3_000_000, rate).0, 30);
        let alpha = |n| overlay_alpha(n, rate, (1_000_000, 3_000_000), (400_000, 250_000), 0.8);
        assert_eq!(alpha(29), 0.0);
        assert!((alpha(30) - 0.8 * (0.5 / 30.0) / 0.4).abs() < 1e-12);
        assert!((alpha(35) - 0.8 * (5.5 / 30.0) / 0.4).abs() < 1e-12);
        assert_eq!(alpha(60), 0.8);
        assert!((alpha(89) - 0.8 * (0.5 / 30.0) / 0.25).abs() < 1e-12);
        assert_eq!(alpha(90), 0.0);
        // No fade: the opacity from the first frame to the last.
        assert_eq!(
            overlay_alpha(30, rate, (1_000_000, 3_000_000), (0, 0), 0.8),
            0.8
        );
        // At 29.97 fps.
        let ntsc = Rational::new(30_000, 1001).unwrap();
        assert_eq!(overlay_frames(1_000_000, 2_000_000, ntsc), (30, 60));
    }
}
