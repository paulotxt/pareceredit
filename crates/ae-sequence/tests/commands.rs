//! The commands of the sequence on a real project file: change counts,
//! ranks, undo, and the edges of 40 ms. The videos are records only (no
//! media is read), so these tests run without the fixtures.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use ae_core::media::{MediaFlags, MediaInfo};
use ae_core::ops::{Anchor, OpId, OpKind, OpState, Operation, Origin, SourceRange};
use ae_core::project::MediaAsset;
use ae_core::sequence::{SequenceClip, Transition, TransitionKind, RANK_STEP};
use ae_core::time::Micros;
use ae_cuts::cut_range;
use ae_sequence::{
    assemble, clear, clear_transition, cut, delete, insert, move_clip, set_transition, split,
    start, trim, Sequence, SequenceError,
};
use ae_store::{Change, NewAsset, ProjectStore};
use proptest::prelude::*;

fn scratch(test: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("sequence-commands")
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn s(seconds: f64) -> Micros {
    Micros((seconds * 1_000_000.0).round() as i64)
}

fn range(start: f64, end: f64) -> SourceRange {
    SourceRange::new(s(start), s(end))
}

/// A project with one video record per length, in seconds.
fn project(test: &str, lengths: &[f64]) -> (ProjectStore, Vec<MediaAsset>) {
    let dir = scratch(test);
    let store = ProjectStore::create(&dir.join("seq.autoedit"), "seq", "test").unwrap();
    let assets = lengths
        .iter()
        .enumerate()
        .map(|(index, length)| {
            let probe = MediaInfo {
                container: "mov,mp4".into(),
                duration: s(*length),
                start_time: Micros::ZERO,
                size_bytes: 1,
                video: None,
                audio: Vec::new(),
            };
            store
                .add_asset(NewAsset {
                    original_path: &format!("C:/videos/v{index}.mp4"),
                    fast_hash: &format!("hash{index}"),
                    probe: &probe,
                    flags: MediaFlags::default(),
                })
                .unwrap()
        })
        .collect();
    (store, assets)
}

fn clips(store: &ProjectStore) -> Vec<SequenceClip> {
    Sequence::read(store).unwrap().clips
}

/// (video index in `assets`, start, end) of every clip, in order.
fn layout(store: &ProjectStore, assets: &[MediaAsset]) -> Vec<(usize, i64, i64)> {
    clips(store)
        .iter()
        .map(|clip| {
            let video = assets
                .iter()
                .position(|asset| asset.id == clip.asset_id)
                .unwrap();
            (video, clip.source.start.0, clip.source.end.0)
        })
        .collect()
}

#[test]
fn assemble_puts_every_video_whole_in_import_order_and_clear_takes_it_apart() {
    let (mut store, assets) = project("assemble", &[10.0, 5.0, 8.0]);
    assert!(!Sequence::read(&store).unwrap().exists());
    let applied = assemble(&mut store).unwrap();
    assert_eq!(applied.changes.len(), 3);
    assert_eq!(
        layout(&store, &assets),
        vec![(0, 0, 10_000_000), (1, 0, 5_000_000), (2, 0, 8_000_000)]
    );
    let sequence = Sequence::read(&store).unwrap();
    assert_eq!(sequence.map.duration(), s(23.0));
    assert!(matches!(
        assemble(&mut store),
        Err(SequenceError::AlreadyAssembled)
    ));

    // Music of the whole sequence goes with "Desfazer" too (ADR 0025, item 7).
    let music = Operation {
        id: OpId(0),
        kind: OpKind::Music,
        anchor: Anchor::Sequence { at: s(1.0) },
        range: range(1.0, 4.0),
        params: serde_json::json!({}),
        origin: Origin::Manual,
        state: OpState::Accepted,
        pinned: true,
        confidence: None,
        revision: 0,
    };
    store
        .apply("test.music", vec![Change::Insert { op: music }])
        .unwrap();
    let cleared = clear(&mut store).unwrap().unwrap();
    assert_eq!(cleared.changes.len(), 4);
    assert!(store.operations(None).unwrap().is_empty());
    assert!(clear(&mut store).unwrap().is_none());

    // One undo brings all of it back.
    store.undo().unwrap();
    assert_eq!(clips(&store).len(), 3);
    assert_eq!(store.operations(None).unwrap().len(), 4);
}

#[test]
fn a_drop_starts_the_sequence_with_the_video_on_screen_in_one_command() {
    let (mut store, assets) = project("start", &[10.0, 5.0, 8.0]);
    // Video 2 on screen, video 0 dropped before it.
    let applied = start(
        &mut store,
        &[assets[0].clone(), assets[2].clone()],
        "sequence.drop",
    )
    .unwrap();
    assert_eq!(applied.changes.len(), 2);
    assert_eq!(
        layout(&store, &assets),
        vec![(0, 0, 10_000_000), (2, 0, 8_000_000)]
    );
    assert_eq!(
        store.undo_state().unwrap().undo.unwrap().kind,
        "sequence.drop"
    );
    assert!(matches!(
        start(&mut store, &assets, "sequence.drop"),
        Err(SequenceError::AlreadyAssembled)
    ));
    store.undo().unwrap();
    assert!(!Sequence::read(&store).unwrap().exists());
    assert!(matches!(
        start(&mut store, &[], "sequence.drop"),
        Err(SequenceError::NoVideos)
    ));
}

#[test]
fn a_move_changes_one_clip_wherever_it_goes() {
    let (mut store, assets) = project("move", &[1.0, 2.0, 3.0, 4.0]);
    assemble(&mut store).unwrap();
    let ids: Vec<OpId> = clips(&store).iter().map(|clip| clip.id).collect();
    // Last to the front, first to the middle, a middle one to the end.
    for (id, to, expected) in [
        (ids[3], 0, vec![3, 0, 1, 2]),
        (ids[3], 2, vec![0, 1, 3, 2]),
        (ids[1], 3, vec![0, 3, 2, 1]),
    ] {
        let applied = move_clip(&mut store, id, to).unwrap().unwrap();
        assert_eq!(applied.changes.len(), 1, "move of {id:?} to {to}");
        let order: Vec<usize> = layout(&store, &assets).iter().map(|clip| clip.0).collect();
        assert_eq!(order, expected);
    }
    // To where it already is: nothing to undo.
    let first = clips(&store)[0].id;
    assert!(move_clip(&mut store, first, 0).unwrap().is_none());
    assert!(matches!(
        move_clip(&mut store, OpId(999), 0),
        Err(SequenceError::UnknownClip(999))
    ));
}

#[test]
fn moves_with_no_room_left_number_the_clips_again() {
    let (mut store, assets) = project("renumber", &[1.0, 2.0, 3.0]);
    assemble(&mut store).unwrap();
    // Every move to the front of the second place halves the room: 20 moves
    // use up a step of 2^20, and the next one has to number all again.
    let mut renumbered = false;
    for _ in 0..24 {
        let ids: Vec<OpId> = clips(&store).iter().map(|clip| clip.id).collect();
        let applied = move_clip(&mut store, ids[2], 1).unwrap().unwrap();
        if applied.changes.len() > 1 {
            renumbered = true;
        }
        let ranks: Vec<i64> = clips(&store).iter().map(|clip| clip.rank).collect();
        assert!(ranks.windows(2).all(|pair| pair[0] < pair[1]), "{ranks:?}");
    }
    assert!(renumbered);
    assert_eq!(layout(&store, &assets).len(), 3);
}

#[test]
fn split_trim_insert_and_delete_with_their_edges() {
    let (mut store, assets) = project("split", &[10.0, 5.0]);
    assemble(&mut store).unwrap();
    let first = clips(&store)[0].id;

    // 40 ms is the least on each side.
    assert!(matches!(
        split(&mut store, first, s(0.039)),
        Err(SequenceError::InvalidSplit)
    ));
    assert!(matches!(
        split(&mut store, first, s(9.961)),
        Err(SequenceError::InvalidSplit)
    ));
    let applied = split(&mut store, first, s(4.0)).unwrap();
    assert_eq!(applied.changes.len(), 2, "one update and one insert");
    assert_eq!(
        layout(&store, &assets),
        vec![
            (0, 0, 4_000_000),
            (0, 4_000_000, 10_000_000),
            (1, 0, 5_000_000)
        ]
    );

    let second = clips(&store)[1].id;
    assert!(matches!(
        trim(&mut store, second, range(4.0, 4.039)),
        Err(SequenceError::InvalidRange)
    ));
    assert!(matches!(
        trim(&mut store, second, range(4.0, 10.5)),
        Err(SequenceError::InvalidRange)
    ));
    assert_eq!(
        trim(&mut store, second, range(5.0, 6.0))
            .unwrap()
            .changes
            .len(),
        1
    );

    insert(&mut store, &assets[1], range(1.0, 2.0), 0).unwrap();
    assert_eq!(
        layout(&store, &assets),
        vec![
            (1, 1_000_000, 2_000_000),
            (0, 0, 4_000_000),
            (0, 5_000_000, 6_000_000),
            (1, 0, 5_000_000)
        ]
    );

    let ids: Vec<OpId> = clips(&store).iter().map(|clip| clip.id).collect();
    let applied = delete(&mut store, &[ids[1], ids[1], ids[3]]).unwrap();
    assert_eq!(applied.changes.len(), 2, "a repeated id is deleted once");
    assert_eq!(
        layout(&store, &assets),
        vec![(1, 1_000_000, 2_000_000), (0, 5_000_000, 6_000_000)]
    );

    // Undo goes back command by command, to the exact clips.
    store.undo().unwrap();
    assert_eq!(clips(&store).len(), 4);
    store.undo().unwrap();
    store.undo().unwrap();
    store.undo().unwrap();
    assert_eq!(
        layout(&store, &assets),
        vec![(0, 0, 10_000_000), (1, 0, 5_000_000)]
    );
}

#[test]
fn a_clip_follows_the_cuts_of_its_video_and_a_split_counts_kept_time() {
    let (mut store, assets) = project("cuts", &[10.0]);
    cut_range(&mut store, &assets[0], range(2.0, 6.0)).unwrap();
    assemble(&mut store).unwrap();
    let sequence = Sequence::read(&store).unwrap();
    assert_eq!(sequence.map.duration(), s(6.0));
    let id = sequence.clips[0].id;
    // The 40 ms are counted in kept time: at 6.03 s the right side has
    // 3.97 s, but at 2.03 s, inside the cut, the left side has 2 s and the
    // right side 4 s, so both splits are allowed...
    split(&mut store, id, s(6.03)).unwrap();
    store.undo().unwrap();
    split(&mut store, id, s(2.03)).unwrap();
    store.undo().unwrap();
    // ...while at 9.97 s the right side keeps 30 ms: refused.
    assert!(matches!(
        split(&mut store, id, s(9.97)),
        Err(SequenceError::InvalidSplit)
    ));
    // A trim that keeps only cut time is too short in the sequence.
    assert!(matches!(
        trim(&mut store, id, range(2.5, 5.5)),
        Err(SequenceError::InvalidRange)
    ));
}

#[test]
fn a_cut_of_the_sequence_splits_trims_and_deletes_in_one_command() {
    let (mut store, assets) = project("cut", &[10.0, 5.0, 8.0]);
    cut_range(&mut store, &assets[1], range(1.0, 2.0)).unwrap();
    assemble(&mut store).unwrap();
    // Sequence: video 0 (0–10 s), video 1 (10–14 s, 4 s kept), video 2 (14–22 s).
    assert_eq!(Sequence::read(&store).unwrap().map.duration(), s(22.0));
    let revision = store.revision().unwrap();
    // From 8 s to 16 s: trims video 0 to 0–8, deletes video 1, trims video 2.
    cut(&mut store, s(8.0), s(16.0)).unwrap();
    assert_eq!(store.revision().unwrap(), revision + 1);
    assert_eq!(
        layout(&store, &assets),
        vec![(0, 0, 8_000_000), (2, 2_000_000, 8_000_000)]
    );
    assert_eq!(Sequence::read(&store).unwrap().map.duration(), s(14.0));
    // The cuts of the videos are untouched.
    assert_eq!(
        store
            .operations(Some(assets[1].id))
            .unwrap()
            .iter()
            .filter(|op| op.kind == OpKind::Cut)
            .count(),
        1
    );
    store.undo().unwrap();
    assert_eq!(Sequence::read(&store).unwrap().map.duration(), s(22.0));

    // Inside one clip: it is split around the gap.
    cut(&mut store, s(3.0), s(4.0)).unwrap();
    assert_eq!(
        layout(&store, &assets)[..2],
        [(0, 0, 3_000_000), (0, 4_000_000, 10_000_000)]
    );
    // A cut over the cut stretch of video 1: in sequence time 11–12 s is
    // video 1 at 2–3 s, past its cut.
    store.undo().unwrap();
    cut(&mut store, s(11.0), s(12.0)).unwrap();
    assert_eq!(
        layout(&store, &assets)[1..3],
        [(1, 0, 2_000_000), (1, 3_000_000, 5_000_000)]
    );
}

#[test]
fn a_rank_is_stored_where_older_versions_can_see_it() {
    let (mut store, _) = project("rank", &[1.0, 1.0]);
    assemble(&mut store).unwrap();
    let ranks: Vec<i64> = clips(&store).iter().map(|clip| clip.rank).collect();
    assert_eq!(ranks, vec![0, RANK_STEP]);
    let stored = store.operations(None).unwrap();
    assert!(stored.iter().all(|op| op.kind == OpKind::Clip
        && op.pinned
        && op.origin == Origin::Manual
        && op.params.get("rank").is_some()));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// A cut of `[start, end)` takes out `end - start`, plus at most 40 ms
    /// at each end where a sliver too short to keep goes too; what was
    /// before the cut shows the same video instant at the same place, and
    /// what was after it shows it `removed` earlier.
    #[test]
    fn a_cut_takes_out_its_length_and_moves_only_what_follows(
        lengths in prop::collection::vec(1.0f64..20.0, 1..5),
        a in 0.0f64..1.0,
        b in 0.0f64..1.0,
        case in 0u32..1_000_000,
    ) {
        let (mut store, assets) = project(&format!("prop-{case}"), &lengths);
        // The first video has a cut in its middle third.
        let first = lengths[0];
        cut_range(&mut store, &assets[0], range(first * 0.35, first * 0.6)).unwrap();
        assemble(&mut store).unwrap();
        let old = Sequence::read(&store).unwrap();
        let before = old.map.duration();
        let (low, high) = if a < b { (a, b) } else { (b, a) };
        let start = Micros((low * before.0 as f64) as i64);
        let end = Micros((high * before.0 as f64) as i64);
        prop_assume!(end - start > Micros::from_millis(1));
        let result = cut(&mut store, start, end);
        prop_assert!(result.is_ok(), "{:?}", result.err());
        let new = Sequence::read(&store).unwrap();
        let removed = before - new.map.duration();
        let asked = end - start;
        prop_assert!(removed >= asked, "removed {removed:?} < asked {asked:?}");
        prop_assert!(removed <= asked + Micros::from_millis(80));
        // Where neither end leaves a sliver, exactly what was asked goes.
        let sliver_left = old.map.clip_at(start).map_or(Micros::ZERO, |index| {
            start - old.map.clips()[index].start
        });
        let sliver_right = old.map.clip_at(end).map_or(Micros::ZERO, |index| {
            old.map.clips()[index].end() - end
        });
        let short = |length: Micros| length > Micros::ZERO && length < Micros::from_millis(40);
        if !short(sliver_left) && !short(sliver_right) {
            prop_assert_eq!(removed, asked);
        }

        let sliver = Micros::from_millis(40);
        let old_at = |at: Micros| old.map.to_source(at, |asset| old.maps.get(&asset));
        let new_at = |at: Micros| new.map.to_source(at, |asset| new.maps.get(&asset));
        let point = |p: Option<ae_core::sequence::SequencePoint>| p.map(|p| (p.asset_id, p.source));
        for step in 0..50 {
            let at = Micros(before.0 * step / 50);
            if at < start - sliver {
                prop_assert_eq!(point(new_at(at)), point(old_at(at)), "before the cut at {:?}", at);
            } else if at >= end + sliver {
                prop_assert_eq!(point(new_at(at - removed)), point(old_at(at)), "after the cut at {:?}", at);
                // Control: one microsecond off shows another instant.
                if at - removed > Micros::ZERO {
                    prop_assert_ne!(point(new_at(at - removed - Micros(1))), point(old_at(at)));
                }
            }
        }
    }
}

fn dissolve(millis: i64) -> Transition {
    Transition {
        kind: TransitionKind::Dissolve,
        duration: Micros::from_millis(millis),
    }
}

/// ADR 0030, items 1 and 4: the transition is the entry of the clip coming
/// in, one command each, kept by trim and move, left on the left part of a
/// split.
#[test]
fn a_transition_is_the_entry_of_its_clip_and_follows_it() {
    let (mut store, _assets) = project("transition", &[10.0, 5.0, 6.0]);
    assemble(&mut store).unwrap();
    let ids: Vec<OpId> = clips(&store).iter().map(|clip| clip.id).collect();

    // The first clip has nothing to come in from; 0 ms and more than 3 s
    // are refused.
    assert!(matches!(
        set_transition(&mut store, ids[0], dissolve(500)),
        Err(SequenceError::FirstClip)
    ));
    assert!(matches!(
        set_transition(&mut store, ids[1], dissolve(0)),
        Err(SequenceError::InvalidTransition)
    ));
    assert!(matches!(
        set_transition(&mut store, ids[1], dissolve(3001)),
        Err(SequenceError::InvalidTransition)
    ));

    let applied = set_transition(&mut store, ids[1], dissolve(500)).unwrap();
    assert_eq!(applied.changes.len(), 1, "one update");
    assert_eq!(clips(&store)[1].entry, Some(dissolve(500)));
    assert_eq!(
        store.undo_state().unwrap().undo.unwrap().kind,
        "sequence.transition"
    );

    // Trimming and moving keep it.
    trim(&mut store, ids[1], range(1.0, 5.0)).unwrap();
    assert_eq!(clips(&store)[1].entry, Some(dissolve(500)));
    move_clip(&mut store, ids[1], 2).unwrap();
    let moved = clips(&store);
    assert_eq!(moved[2].id, ids[1]);
    assert_eq!(moved[2].entry, Some(dissolve(500)));
    assert_eq!(moved[1].entry, None);

    // A split leaves it on the left part only.
    split(&mut store, ids[1], s(3.0)).unwrap();
    let split_up = clips(&store);
    assert_eq!(split_up.len(), 4);
    assert_eq!(split_up[2].entry, Some(dissolve(500)));
    assert_eq!(split_up[3].entry, None);

    // Taking it away is one command, and undo brings it back.
    clear_transition(&mut store, ids[1]).unwrap();
    assert_eq!(clips(&store)[2].entry, None);
    store.undo().unwrap();
    assert_eq!(clips(&store)[2].entry, Some(dissolve(500)));
}
