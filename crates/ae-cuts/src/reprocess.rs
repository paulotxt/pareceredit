//! Running the engine again over a project that already has its results
//! (docs/ESPECIFICACAO.md section 4, "Reprocessamento").
//!
//! What the user did by hand always wins: an adjusted operation stays as it
//! is, an accepted suggestion stays accepted, and a rejected one is not
//! offered again.

use ae_core::ops::{Anchor, OpKind, OpState, Operation, Origin, SourceRange};
use ae_core::time::Micros;

/// What has to change in the project for the new suggestions to take the
/// place of the old ones.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Replacement {
    /// Old results of the module to remove.
    pub delete: Vec<Operation>,
    /// New operations to add.
    pub insert: Vec<Operation>,
}

/// What is left of a suggestion around a rejected region is not worth an
/// operation when it is shorter than this.
const SHORTEST_PIECE: Micros = Micros::from_millis(40);

/// Share of `new` that `old` covers, 0 to 1.
fn covered(new: &Operation, old: &Operation) -> f64 {
    let length = new.range.duration().0.max(1) as f64;
    new.range
        .intersection(old.range)
        .map_or(0.0, |common| common.duration().0 as f64 / length)
}

/// `range` without the stretches in `holes`: the pieces left, in order.
fn carve(range: SourceRange, holes: &[SourceRange]) -> Vec<SourceRange> {
    let mut holes: Vec<SourceRange> = holes
        .iter()
        .filter_map(|hole| hole.intersection(range))
        .collect();
    holes.sort();
    let mut pieces = Vec::new();
    let mut cursor = range.start;
    for hole in holes {
        if hole.start > cursor {
            pieces.push(SourceRange::new(cursor, hole.start));
        }
        cursor = cursor.max(hole.end);
    }
    if range.end > cursor {
        pieces.push(SourceRange::new(cursor, range.end));
    }
    pieces
}

/// `operation` moved to `range`.
fn moved_to(operation: &Operation, range: SourceRange) -> Operation {
    Operation {
        range,
        anchor: match operation.anchor {
            Anchor::Source { asset_id, .. } => Anchor::Source {
                asset_id,
                at: range.start,
            },
            other => other,
        },
        ..operation.clone()
    }
}

/// Made or adjusted by the user.
fn users(operation: &Operation) -> bool {
    operation.pinned || operation.origin == Origin::Manual
}

/// Decides how `suggested`, fresh from `module`, replaces what the project
/// has in `existing`.
///
/// - Old results of the module that the user did not adjust are deleted.
/// - A suggestion that touches an operation of the same kind that the user
///   made or adjusted (manual or pinned) is dropped: the user's version
///   stands.
/// - A suggestion mostly inside the regions rejected for this module (or
///   rejected after the user made them) is dropped. From any other, those
///   regions are taken out, so that nothing suggested ever reaches into what
///   was rejected: a larger suggestion that contains a rejected region comes
///   back as the pieces around it. A region rejected for another module
///   does not count: refusing to cut a take says nothing about the silence
///   inside it.
/// - The suggestions of other modules do not stop this one: overlapping
///   cuts add up to one in the result.
/// - A suggestion that mostly matches an old accepted result starts accepted.
pub fn reprocess(existing: &[Operation], suggested: Vec<Operation>, module: &str) -> Replacement {
    let (replaceable, kept): (Vec<&Operation>, Vec<&Operation>) = existing
        .iter()
        .partition(|operation| operation.is_replaceable_by(module));
    let this_module = |operation: &Operation| matches!(&operation.origin, Origin::Auto { module: owner, .. } if owner == module);

    let same_kind = |a: &Operation, b: &Operation| a.kind == b.kind;
    let insert = suggested
        .into_iter()
        // The user's own version of an edit stands.
        .filter(|new| {
            !kept.iter().any(|old| {
                same_kind(new, old)
                    && users(old)
                    && old.state != OpState::Rejected
                    && new.range.overlaps(old.range)
            })
        })
        // Remembered: a rejected region is not suggested again.
        .flat_map(|new| {
            let rejected: Vec<SourceRange> = kept
                .iter()
                .filter(|old| {
                    same_kind(&new, old)
                        && old.state == OpState::Rejected
                        && (this_module(old) || users(old))
                })
                .map(|old| old.range)
                .collect();
            let pieces = carve(new.range, &rejected);
            let left: i64 = pieces.iter().map(|piece| piece.duration().0).sum();
            // Mostly rejected already: the leftovers are not a suggestion.
            if left * 2 < new.range.duration().0 {
                return Vec::new();
            }
            pieces
                .into_iter()
                .filter(|piece| piece.duration() >= SHORTEST_PIECE)
                .map(|piece| moved_to(&new, piece))
                .collect()
        })
        .map(|mut new| {
            let was_accepted = replaceable.iter().any(|old| {
                same_kind(&new, old) && old.state == OpState::Accepted && covered(&new, old) > 0.5
            });
            // A volume change that goes with an accepted set of cuts needs no
            // separate decision; cuts carry over what was decided for them.
            if was_accepted && matches!(new.kind, OpKind::Cut | OpKind::Volume) {
                new.state = OpState::Accepted;
            }
            new
        })
        .collect();

    Replacement {
        delete: replaceable.into_iter().cloned().collect(),
        insert,
    }
}

#[cfg(test)]
mod tests {
    use ae_core::ops::Origin;
    use ae_core::project::AssetId;

    use super::*;
    use crate::engine::{suggest, CutInput, CutParams, Intensity, CUTS_MODULE};

    fn ms(start: i64, end: i64) -> SourceRange {
        SourceRange::new(Micros::from_millis(start), Micros::from_millis(end))
    }

    /// Thirty seconds with eight silences of 1.2 s between stretches of speech.
    fn speech() -> Vec<SourceRange> {
        (0..9)
            .map(|index| ms(index * 3200, index * 3200 + 2000))
            .collect()
    }

    fn run(intensity: Intensity, run_id: i64) -> Vec<Operation> {
        let speech = speech();
        let input = CutInput {
            asset_id: AssetId(1),
            duration: Micros::from_millis(27_600),
            speech: &speech,
            breaths: &[],
        };
        suggest(&input, &CutParams::preset(intensity), run_id)
    }

    /// Applies a replacement the way the project store would, giving ids.
    fn apply(existing: &mut Vec<Operation>, replacement: Replacement, next_id: &mut i64) {
        existing.retain(|operation| !replacement.delete.contains(operation));
        for mut operation in replacement.insert {
            operation.id = ae_core::ops::OpId(*next_id);
            *next_id += 1;
            existing.push(operation);
        }
        existing.sort_by_key(|operation| operation.range.start);
    }

    /// Criterion S2-A3: after five manual adjustments, changing the
    /// intensity keeps all five, and the rejected cuts do not come back.
    #[test]
    fn manual_work_survives_a_change_of_intensity() {
        let mut project = Vec::new();
        let mut next_id = 1;
        let first = reprocess(&project, run(Intensity::Balanced, 1), CUTS_MODULE);
        assert!(first.delete.is_empty());
        apply(&mut project, first, &mut next_id);
        assert_eq!(project.len(), 8);

        // Five adjustments by hand: four edges dragged and one cut drawn by
        // the user, inside a stretch of speech.
        for index in [0, 1, 2, 3] {
            project[index].range.end -= Micros::from_millis(150);
            project[index].origin = Origin::Manual;
            project[index].pinned = true;
            project[index].state = OpState::Accepted;
        }
        let mut drawn = project[4].clone();
        drawn.id = ae_core::ops::OpId(next_id);
        next_id += 1;
        drawn.range = ms(17_000, 17_400);
        drawn.origin = Origin::Manual;
        drawn.pinned = true;
        drawn.state = OpState::Accepted;
        // Two suggestions rejected.
        project[4].state = OpState::Rejected;
        project[5].state = OpState::Rejected;
        // And one plain acceptance, which is not an adjustment.
        project[6].state = OpState::Accepted;
        project.push(drawn);
        project.sort_by_key(|operation| operation.range.start);
        let manual: Vec<Operation> = project
            .iter()
            .filter(|operation| operation.pinned || operation.state == OpState::Rejected)
            .cloned()
            .collect();
        let adjusted = manual.iter().filter(|operation| operation.pinned).count();
        assert_eq!((adjusted, manual.len() - adjusted), (5, 2));
        let accepted_range = project
            .iter()
            .find(|operation| operation.state == OpState::Accepted && !operation.pinned)
            .map(|operation| operation.range)
            .unwrap();

        for (intensity, run_id) in [
            (Intensity::Dynamic, 2),
            (Intensity::Soft, 3),
            (Intensity::Balanced, 4),
        ] {
            let replacement = reprocess(&project, run(intensity, run_id), CUTS_MODULE);
            // Nothing the user did is deleted.
            assert!(replacement
                .delete
                .iter()
                .all(|operation| !manual.contains(operation)));
            apply(&mut project, replacement, &mut next_id);

            // The five adjustments and the two rejections are still there,
            // untouched.
            for operation in &manual {
                assert!(
                    project.contains(operation),
                    "{intensity:?} lost {operation:?}"
                );
            }
            // Nothing new was suggested over a rejected or adjusted region.
            for new in project
                .iter()
                .filter(|operation| !manual.contains(operation))
            {
                for old in &manual {
                    assert!(
                        !new.range.overlaps(old.range),
                        "{intensity:?}: {:?} over {:?}",
                        new.range,
                        old.range
                    );
                }
            }
            // The plain acceptance carried over to the cut that replaced it.
            let carried = project.iter().find(|operation| {
                !manual.contains(operation) && operation.range.overlaps(accepted_range)
            });
            assert_eq!(
                carried.map(|operation| operation.state),
                Some(OpState::Accepted)
            );
            // The rest are fresh suggestions of the last run.
            assert!(project
                .iter()
                .filter(|operation| !manual.contains(operation))
                .all(|operation| operation.origin
                    == Origin::Auto {
                        run_id,
                        module: CUTS_MODULE.into()
                    }));
        }
    }

    #[test]
    fn results_of_other_modules_are_left_alone() {
        let mut caption = run(Intensity::Balanced, 1).remove(0);
        caption.kind = OpKind::CaptionBlock;
        caption.origin = Origin::Auto {
            run_id: 1,
            module: "captions".into(),
        };
        let existing = vec![caption.clone()];
        let replacement = reprocess(&existing, run(Intensity::Balanced, 2), CUTS_MODULE);
        assert!(replacement.delete.is_empty());
        // The caption does not block the cut over the same stretch.
        assert_eq!(replacement.insert.len(), 8);
    }

    #[test]
    fn a_rejection_blocks_only_what_it_mostly_covers() {
        let mut rejected = run(Intensity::Balanced, 1).remove(0);
        rejected.state = OpState::Rejected;
        // Rejected: 2152-3102 ms. Soft suggests 2210-3060 there: inside it.
        let soft = reprocess(&[rejected.clone()], run(Intensity::Soft, 2), CUTS_MODULE);
        assert_eq!(soft.insert.len(), 7);
        // A rejection of a sliver at the edge does not block the whole cut:
        // the cut comes back without the sliver.
        rejected.range = ms(2152, 2300);
        let again = reprocess(&[rejected.clone()], run(Intensity::Soft, 3), CUTS_MODULE);
        assert_eq!(again.insert.len(), 8);
        assert_eq!(again.insert[0].range, ms(2300, 3060));
        assert!(again
            .insert
            .iter()
            .all(|new| !new.range.overlaps(rejected.range)));
    }

    /// A suggestion larger than a rejected region, which contains it, must
    /// not bring the region back: it is offered as the pieces around it.
    #[test]
    fn a_suggestion_that_contains_a_rejected_region_is_cut_around_it() {
        let mut rejected = run(Intensity::Balanced, 1).remove(0);
        rejected.state = OpState::Rejected;
        rejected.range = ms(2152, 3102);
        let wide = |start: i64, end: i64| {
            let mut suggestion = run(Intensity::Balanced, 2).remove(0);
            suggestion.range = ms(start, end);
            suggestion
        };

        // The region is a quarter of the suggestion: under the old rule the
        // suggestion passed whole, and accepting it cut what was rejected.
        let around = reprocess(&[rejected.clone()], vec![wide(1000, 5000)], CUTS_MODULE);
        let ranges: Vec<SourceRange> = around.insert.iter().map(|new| new.range).collect();
        assert_eq!(ranges, [ms(1000, 2152), ms(3102, 5000)]);
        // Each piece is an operation of its own, anchored where it starts.
        for piece in &around.insert {
            assert_eq!(
                piece.anchor,
                Anchor::Source {
                    asset_id: AssetId(1),
                    at: piece.range.start
                }
            );
            assert_eq!(piece.state, OpState::Suggested);
        }

        // A leftover too short to be a cut is not offered.
        let short = reprocess(&[rejected.clone()], vec![wide(2130, 5000)], CUTS_MODULE);
        let ranges: Vec<SourceRange> = short.insert.iter().map(|new| new.range).collect();
        assert_eq!(ranges, [ms(3102, 5000)]);

        // Two rejected regions inside one suggestion leave three pieces.
        let mut second = rejected.clone();
        second.range = ms(4000, 4300);
        let both = reprocess(&[rejected, second], vec![wide(1000, 5000)], CUTS_MODULE);
        let ranges: Vec<SourceRange> = both.insert.iter().map(|new| new.range).collect();
        assert_eq!(ranges, [ms(1000, 2152), ms(3102, 4000), ms(4300, 5000)]);
    }

    #[test]
    fn other_modules_neither_block_nor_are_blocked() {
        let silences = run(Intensity::Balanced, 1);
        let silence = silences[0].clone();
        // A filler cut suggested over the same stretch, and a take rejected over it.
        let mut filler = silence.clone();
        filler.origin = Origin::Auto {
            run_id: 1,
            module: "fillers".into(),
        };
        let mut take = filler.clone();
        take.origin = Origin::Auto {
            run_id: 1,
            module: "takes".into(),
        };
        take.state = OpState::Rejected;
        take.range = ms(
            silence.range.start.0 / 1000 - 500,
            silence.range.end.0 / 1000 + 500,
        );
        let replacement = reprocess(&[filler, take], run(Intensity::Balanced, 2), CUTS_MODULE);
        // The silence is suggested whole, as if they were not there.
        assert_eq!(replacement.insert.len(), 8);
        assert_eq!(replacement.insert[0].range, silence.range);
        assert!(replacement.delete.is_empty());

        // A cut the user made from the text does stop a suggestion over it.
        let mut text = silence.clone();
        text.origin = Origin::Manual;
        text.pinned = true;
        text.state = OpState::Accepted;
        let replacement = reprocess(&[text], run(Intensity::Balanced, 3), CUTS_MODULE);
        assert_eq!(replacement.insert.len(), 7);
    }

    #[test]
    fn carving_handles_holes_at_the_edges_and_outside() {
        let whole = ms(1000, 2000);
        assert_eq!(carve(whole, &[]), [whole]);
        assert_eq!(carve(whole, &[ms(0, 500), ms(2000, 2500)]), [whole]);
        assert_eq!(carve(whole, &[ms(500, 1200)]), [ms(1200, 2000)]);
        assert_eq!(carve(whole, &[ms(1800, 2500)]), [ms(1000, 1800)]);
        assert_eq!(carve(whole, &[ms(0, 3000)]), []);
        // Overlapping holes, given out of order.
        assert_eq!(
            carve(whole, &[ms(1500, 1700), ms(1100, 1600)]),
            [ms(1000, 1100), ms(1700, 2000)]
        );
    }
}
