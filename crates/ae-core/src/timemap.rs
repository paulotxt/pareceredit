//! Map between the time of the original media and the time of the edited
//! output (docs/ESPECIFICACAO.md section 3).
//!
//! The output is what is left of one source after the accepted cuts are
//! removed. The map is derived from the cuts every time: it is never stored.

use crate::ops::SourceRange;
use crate::time::{FrameRate, Micros};

/// A stretch of the source that survives, and where it lands in the output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeptPiece {
    pub source: SourceRange,
    /// Output time of `source.start`.
    pub output_start: Micros,
}

impl KeptPiece {
    fn output_end(self) -> Micros {
        self.output_start + self.source.duration()
    }
}

/// Frames `[start, end)` of the source, at some constant frame rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameSpan {
    pub start: i64,
    pub end: i64,
}

/// Piecewise map from source time to output time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeMap {
    pieces: Vec<KeptPiece>,
    source_duration: Micros,
}

impl TimeMap {
    /// Builds the map of a source that lasts `duration` after `cuts` are
    /// removed. The cuts may come in any order, overlap, or reach outside the
    /// source: they are clamped and merged.
    pub fn from_cuts(duration: Micros, cuts: &[SourceRange]) -> Self {
        let duration = duration.max(Micros::ZERO);
        let whole = SourceRange::new(Micros::ZERO, duration);
        let mut cuts: Vec<SourceRange> = cuts
            .iter()
            .filter_map(|cut| cut.intersection(whole))
            .collect();
        cuts.sort();

        let mut pieces = Vec::new();
        let mut cursor = Micros::ZERO;
        let mut output = Micros::ZERO;
        let mut keep = |start: Micros, end: Micros, output: &mut Micros| {
            if end > start {
                let source = SourceRange::new(start, end);
                pieces.push(KeptPiece {
                    source,
                    output_start: *output,
                });
                *output += source.duration();
            }
        };
        for cut in cuts {
            keep(cursor, cut.start, &mut output);
            cursor = cursor.max(cut.end);
        }
        keep(cursor, duration, &mut output);
        Self {
            pieces,
            source_duration: duration,
        }
    }

    /// The map of a source without cuts.
    pub fn identity(duration: Micros) -> Self {
        Self::from_cuts(duration, &[])
    }

    /// The map of a stretch of the source, `window`, with the cuts inside
    /// it: what a clip of a sequence shows (ADR 0025, item 3). Its output
    /// starts at the entry of the clip.
    pub fn within(&self, window: SourceRange) -> Self {
        let mut cuts = self.cuts();
        cuts.push(SourceRange::new(Micros::ZERO, window.start));
        cuts.push(SourceRange::new(window.end, self.source_duration));
        Self::from_cuts(self.source_duration, &cuts)
    }

    /// The pieces that survive, in order.
    pub fn pieces(&self) -> &[KeptPiece] {
        &self.pieces
    }

    pub fn source_duration(&self) -> Micros {
        self.source_duration
    }

    /// Length of the output: the sum of the kept pieces.
    pub fn output_duration(&self) -> Micros {
        self.pieces
            .last()
            .map_or(Micros::ZERO, |piece| piece.output_end())
    }

    /// The stretches that were removed, merged and in order.
    pub fn cuts(&self) -> Vec<SourceRange> {
        let mut cuts = Vec::new();
        let mut cursor = Micros::ZERO;
        for piece in &self.pieces {
            if piece.source.start > cursor {
                cuts.push(SourceRange::new(cursor, piece.source.start));
            }
            cursor = piece.source.end;
        }
        if self.source_duration > cursor {
            cuts.push(SourceRange::new(cursor, self.source_duration));
        }
        cuts
    }

    /// Output time of a source instant, or `None` when it was cut out.
    pub fn to_output(&self, source: Micros) -> Option<Micros> {
        let index = self
            .pieces
            .partition_point(|piece| piece.source.end <= source);
        let piece = self.pieces.get(index)?;
        piece
            .source
            .contains(source)
            .then(|| piece.output_start + (source - piece.source.start))
    }

    /// Output time of a source instant; an instant inside a cut maps to the
    /// join that replaced the cut. Never decreases as `source` grows.
    pub fn to_output_clamped(&self, source: Micros) -> Micros {
        let index = self
            .pieces
            .partition_point(|piece| piece.source.end <= source);
        match self.pieces.get(index) {
            Some(piece) => {
                piece.output_start + (source.max(piece.source.start) - piece.source.start)
            }
            None => self.output_duration(),
        }
    }

    /// Source time shown at an output instant, or `None` outside the output.
    pub fn to_source(&self, output: Micros) -> Option<Micros> {
        if output < Micros::ZERO {
            return None;
        }
        let index = self
            .pieces
            .partition_point(|piece| piece.output_end() <= output);
        let piece = self.pieces.get(index)?;
        Some(piece.source.start + (output - piece.output_start))
    }

    /// The kept pieces as whole frames at `rate`, for the video encoder.
    ///
    /// Each piece starts at the frame nearest to its start. Its length is
    /// chosen so that the total number of frames kept so far follows the
    /// exact output time: rounding every edge on its own would let the
    /// errors of many cuts add up, while this way the output is never more
    /// than half a frame away from the sum of the pieces, however many cuts
    /// there are. A piece that rounds to nothing disappears and pieces that
    /// touch are joined, so the result is sorted and has no empty span.
    pub fn kept_frames(&self, rate: FrameRate) -> Vec<FrameSpan> {
        let last_frame = rate.round_to_frame(self.source_duration);
        let mut spans: Vec<FrameSpan> = Vec::new();
        let mut frames_out = 0;
        for piece in &self.pieces {
            let previous_end = spans.last().map_or(0, |span| span.end);
            let start = rate.round_to_frame(piece.source.start).max(previous_end);
            let length = rate.round_to_frame(piece.output_end()) - frames_out;
            let end = (start + length).min(last_frame);
            if end <= start {
                continue;
            }
            frames_out += end - start;
            match spans.last_mut() {
                Some(last) if start == last.end => last.end = end,
                _ => spans.push(FrameSpan { start, end }),
            }
        }
        spans
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn range(start: i64, end: i64) -> SourceRange {
        SourceRange::new(Micros(start), Micros(end))
    }

    #[test]
    fn a_window_keeps_only_the_kept_pieces_inside_it() {
        let map = TimeMap::from_cuts(Micros(100), &[range(10, 20), range(50, 60)]);
        let clip = map.within(range(15, 55));
        let kept: Vec<SourceRange> = clip.pieces().iter().map(|piece| piece.source).collect();
        assert_eq!(kept, vec![range(20, 50)]);
        assert_eq!(clip.output_duration(), Micros(30));
        assert_eq!(clip.source_duration(), Micros(100));
        // A window all inside a cut keeps nothing.
        assert_eq!(map.within(range(11, 19)).output_duration(), Micros::ZERO);
    }

    #[test]
    fn a_source_without_cuts_maps_to_itself() {
        let map = TimeMap::identity(Micros(1000));
        assert_eq!(map.output_duration(), Micros(1000));
        assert_eq!(map.to_output(Micros(250)), Some(Micros(250)));
        assert_eq!(map.to_source(Micros(999)), Some(Micros(999)));
        assert_eq!(map.to_source(Micros(1000)), None);
        assert!(map.cuts().is_empty());
    }

    #[test]
    fn cuts_shift_what_comes_after_them() {
        let map = TimeMap::from_cuts(Micros(1000), &[range(600, 700), range(100, 300)]);
        assert_eq!(map.output_duration(), Micros(700));
        assert_eq!(map.to_output(Micros(50)), Some(Micros(50)));
        assert_eq!(map.to_output(Micros(100)), None);
        assert_eq!(map.to_output(Micros(299)), None);
        assert_eq!(map.to_output(Micros(300)), Some(Micros(100)));
        assert_eq!(map.to_output(Micros(700)), Some(Micros(400)));
        assert_eq!(map.to_output_clamped(Micros(200)), Micros(100));
        assert_eq!(map.to_source(Micros(100)), Some(Micros(300)));
        assert_eq!(map.to_source(Micros(400)), Some(Micros(700)));
        assert_eq!(map.cuts(), [range(100, 300), range(600, 700)]);
    }

    #[test]
    fn overlapping_and_outside_cuts_are_merged_and_clamped() {
        let map = TimeMap::from_cuts(
            Micros(1000),
            &[
                range(-50, 100),
                range(400, 600),
                range(500, 800),
                range(950, 5000),
            ],
        );
        assert_eq!(
            map.cuts(),
            [range(0, 100), range(400, 800), range(950, 1000)]
        );
        assert_eq!(map.output_duration(), Micros(450));
        let everything = TimeMap::from_cuts(Micros(1000), &[range(0, 1000)]);
        assert!(everything.pieces().is_empty());
        assert_eq!(everything.output_duration(), Micros::ZERO);
        assert_eq!(everything.to_output_clamped(Micros(500)), Micros::ZERO);
    }

    #[test]
    fn frames_follow_the_nearest_boundary() {
        let rate = FrameRate::new(30, 1).unwrap();
        // A cut of 5 ms inside one frame: both sides round to the same boundary.
        let map = TimeMap::from_cuts(
            Micros(3_000_000),
            &[range(0, 1_000_000), range(2_005_000, 2_010_000)],
        );
        assert_eq!(map.kept_frames(rate), [FrameSpan { start: 30, end: 90 }]);
        // Many cuts off the frame grid: 20 pieces of 105 ms are 2.1 s, 63
        // frames. Rounding each edge alone would keep 3 frames per piece: 60.
        let cuts: Vec<SourceRange> = (0..20)
            .map(|index| range(index * 200_000 + 105_000, (index + 1) * 200_000))
            .collect();
        let many = TimeMap::from_cuts(Micros(4_000_000), &cuts);
        assert_eq!(many.output_duration(), Micros(2_100_000));
        let frames: i64 = many
            .kept_frames(rate)
            .iter()
            .map(|span| span.end - span.start)
            .sum();
        assert_eq!(frames, 63);
        // A sliver shorter than half a frame is dropped.
        let sliver = TimeMap::from_cuts(
            Micros(3_000_000),
            &[range(0, 1_000_000), range(1_010_000, 3_000_000)],
        );
        assert!(sliver.kept_frames(rate).is_empty());
    }

    fn any_cuts() -> impl Strategy<Value = (i64, Vec<SourceRange>)> {
        (1i64..10_000_000).prop_flat_map(|duration| {
            let cut = (-1000i64..duration + 1000, 0i64..duration / 4 + 2)
                .prop_map(|(start, length)| range(start, start + length));
            (Just(duration), proptest::collection::vec(cut, 0..40))
        })
    }

    proptest! {
        /// Monotonic: a later source instant never lands earlier in the output.
        #[test]
        fn output_time_never_goes_back(
            (duration, cuts) in any_cuts(),
            a in 0i64..10_000_000,
            b in 0i64..10_000_000,
        ) {
            let map = TimeMap::from_cuts(Micros(duration), &cuts);
            let (early, late) = (Micros(a.min(b) % duration), Micros(a.max(b) % duration));
            let (early, late) = (early.min(late), early.max(late));
            prop_assert!(map.to_output_clamped(early) <= map.to_output_clamped(late));
        }

        /// Exact round trip on every kept instant, in both directions.
        #[test]
        fn kept_instants_round_trip((duration, cuts) in any_cuts(), pick in 0i64..10_000_000) {
            let map = TimeMap::from_cuts(Micros(duration), &cuts);
            let source = Micros(pick % duration);
            match map.to_output(source) {
                Some(output) => {
                    prop_assert_eq!(map.to_source(output), Some(source));
                    prop_assert_eq!(map.to_output_clamped(source), output);
                }
                None => prop_assert!(map.cuts().iter().any(|cut| cut.contains(source))),
            }
            let total = map.output_duration();
            if total > Micros::ZERO {
                let output = Micros(pick % total.0);
                let back = map.to_source(output).unwrap();
                prop_assert_eq!(map.to_output(back), Some(output));
            }
        }

        /// The output lasts the sum of the kept pieces, which is the source
        /// minus the merged cuts; pieces are sorted and contiguous in the output.
        #[test]
        fn durations_add_up((duration, cuts) in any_cuts()) {
            let map = TimeMap::from_cuts(Micros(duration), &cuts);
            let kept: i64 = map.pieces().iter().map(|piece| piece.source.duration().0).sum();
            let removed: i64 = map.cuts().iter().map(|cut| cut.duration().0).sum();
            prop_assert_eq!(map.output_duration(), Micros(kept));
            prop_assert_eq!(kept + removed, duration);
            let mut expected_output = Micros::ZERO;
            let mut previous_end = Micros::ZERO;
            for piece in map.pieces() {
                prop_assert!(!piece.source.is_empty());
                prop_assert!(piece.source.start >= previous_end);
                prop_assert_eq!(piece.output_start, expected_output);
                expected_output += piece.source.duration();
                previous_end = piece.source.end;
            }
        }

        /// The frames kept add up to the output time, to within one frame,
        /// however many cuts there are.
        #[test]
        fn frames_follow_the_output_time((duration, cuts) in any_cuts()) {
            let rate = FrameRate::new(30_000, 1_001).unwrap();
            let map = TimeMap::from_cuts(Micros(duration), &cuts);
            let kept: i64 = map.kept_frames(rate).iter().map(|span| span.end - span.start).sum();
            let exact = rate.round_to_frame(map.output_duration());
            prop_assert!((kept - exact).abs() <= 1, "{} frames for {}", kept, exact);
        }

        /// Frame spans are sorted, disjoint and inside the source.
        #[test]
        fn frame_spans_are_well_formed((duration, cuts) in any_cuts()) {
            let rate = FrameRate::new(30_000, 1_001).unwrap();
            let map = TimeMap::from_cuts(Micros(duration), &cuts);
            let last = rate.round_to_frame(Micros(duration));
            let mut previous_end = -1;
            for span in map.kept_frames(rate) {
                prop_assert!(span.start < span.end);
                prop_assert!(span.start >= previous_end.max(0));
                prop_assert!(span.start >= 0 && span.end <= last);
                previous_end = span.end;
            }
        }
    }
}
