//! The project layer of the cuts (`suggest_cuts`, `set_state`, `accept_all`,
//! `adjust_range`, `edits`) on a real project file, with the analyses of the
//! synthetic fixture in a real cache: the path the app and the CLI take.
//! Skipped when the fixtures have not been generated (`cargo xtask
//! fixtures`).

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use ae_analysis::{jobs, Sources, Versions};
use ae_core::analysis::AnalysisKind;
use ae_core::media::MediaInfo;
use ae_core::ops::{OpId, OpKind, OpState, Operation, Origin, SourceRange};
use ae_core::project::MediaAsset;
use ae_core::time::Micros;
use ae_cuts::{
    accept_all, adjust_range, cut_range, edits, set_state, subject, suggest_cuts, BreathHandling,
    CutParams, CutsError, Intensity,
};
use ae_media::{classify, probe};
use ae_store::{fast_hash, NewAsset, ProjectStore};
use ae_tasks::CancelToken;

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fala-base.mp4")
}

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("cuts-project")
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn add(store: &ProjectStore, media: &Path, info: &MediaInfo) -> MediaAsset {
    store
        .add_asset(NewAsset {
            original_path: media.to_str().unwrap(),
            fast_hash: &fast_hash(media).unwrap(),
            probe: info,
            flags: classify(info, media),
        })
        .unwrap()
}

/// A project with the fixture imported, and the folder of its cache.
/// `analysed` runs what the cuts read: voice activity and breaths.
fn project(test: &str, analysed: bool) -> Option<(ProjectStore, MediaAsset, PathBuf)> {
    let media = fixture();
    if !media.is_file() {
        eprintln!("skipped: tests/fixtures is missing (run `cargo xtask fixtures`)");
        return None;
    }
    let dir = scratch(test);
    let cache = dir.join("cache");
    let store = ProjectStore::create(&dir.join("cortes.autoedit"), "cortes", "test").unwrap();
    let info = probe(Path::new("ffprobe"), &media).unwrap();
    let asset = add(&store, &media, &info);
    if analysed {
        let subject = subject(&asset);
        let pending: Vec<_> = jobs(&cache, &subject, &Versions::default())
            .into_iter()
            .filter(|job| matches!(job.kind, AnalysisKind::Vad | AnalysisKind::Breaths))
            .collect();
        assert_eq!(pending.len(), 2);
        let sources = Sources {
            ffmpeg: Path::new("ffmpeg"),
            original: &media,
            picture: &media,
            duration: asset.probe.duration,
        };
        ae_analysis::run(&pending, &subject, &sources, &CancelToken::new(), |_, _| {}).unwrap();
    }
    Some((store, asset, cache))
}

fn cuts(store: &ProjectStore, asset: &MediaAsset) -> Vec<Operation> {
    store
        .operations(Some(asset.id))
        .unwrap()
        .into_iter()
        .filter(|operation| operation.kind == OpKind::Cut)
        .collect()
}

fn find(store: &ProjectStore, id: OpId) -> Option<Operation> {
    store
        .operations(None)
        .unwrap()
        .into_iter()
        .find(|operation| operation.id == id)
}

/// The dynamic intensity with breaths cut instead of turned down: the
/// silences around a breath and the breath become one cut.
fn dynamic_cutting_breaths() -> CutParams {
    CutParams {
        breaths: BreathHandling::Cut,
        ..CutParams::preset(Intensity::Dynamic)
    }
}

/// Criterion S2-A3 through the project file: five adjustments and two
/// rejections survive every change of intensity, the custom mode included,
/// and what was rejected is never cut again, not even by "accept all".
#[test]
fn adjustments_and_rejections_survive_every_run_of_the_engine() {
    let Some((mut store, asset, cache)) = project("s2_a3", true) else {
        return;
    };
    suggest_cuts(
        &mut store,
        &asset,
        &cache,
        &CutParams::preset(Intensity::Dynamic),
    )
    .unwrap();
    let first = cuts(&store, &asset);
    assert_eq!(first.len(), 9, "{first:?}");
    assert!(first
        .iter()
        .all(|cut| cut.state == OpState::Suggested && !cut.pinned));

    // Five edges moved by hand.
    for index in [0, 1, 2, 5, 6] {
        let cut = &first[index];
        let range = SourceRange::new(cut.range.start, cut.range.end - Micros::from_millis(100));
        adjust_range(&mut store, &asset, cut.id, range).unwrap();
    }
    // Two suggestions rejected. The first of them is the silence before the
    // breath at 11.7 s: cutting breaths later makes a cut three times its
    // size that contains it.
    for index in [3, 7] {
        set_state(&mut store, first[index].id, OpState::Rejected).unwrap();
    }
    // And one plain acceptance, which is not an adjustment.
    set_state(&mut store, first[8].id, OpState::Accepted).unwrap();

    let adjusted: Vec<Operation> = [0, 1, 2, 5, 6]
        .iter()
        .map(|&index| find(&store, first[index].id).unwrap())
        .collect();
    for (operation, before) in adjusted.iter().zip([0, 1, 2, 5, 6]) {
        assert_eq!(operation.origin, Origin::Manual);
        assert!(operation.pinned);
        assert_eq!(operation.state, OpState::Accepted);
        assert_eq!(
            operation.range.end,
            first[before].range.end - Micros::from_millis(100)
        );
    }
    let rejected: Vec<Operation> = [3, 7]
        .iter()
        .map(|&index| find(&store, first[index].id).unwrap())
        .collect();
    assert!(rejected.iter().all(|op| op.state == OpState::Rejected));
    let breath_silence = rejected[0].range;

    let runs = [
        CutParams::preset(Intensity::Soft),
        CutParams::preset(Intensity::Balanced),
        dynamic_cutting_breaths(),
        CutParams::preset(Intensity::Dynamic),
    ];
    for (run, params) in runs.iter().enumerate() {
        suggest_cuts(&mut store, &asset, &cache, params).unwrap();
        let check = |store: &ProjectStore, when: &str| {
            let now = cuts(store, &asset);
            // What the user did is in the project exactly as it was.
            for operation in adjusted.iter().chain(&rejected) {
                assert!(
                    now.contains(operation),
                    "run {run}, {when}: lost {operation:?}"
                );
            }
            // Nothing else reaches into an adjusted or rejected stretch.
            for other in now
                .iter()
                .filter(|cut| !adjusted.contains(cut) && !rejected.contains(cut))
            {
                for mine in adjusted.iter().chain(&rejected) {
                    assert!(
                        !other.range.overlaps(mine.range),
                        "run {run}, {when}: {:?} over {:?}",
                        other.range,
                        mine.range
                    );
                }
            }
            // What comes out of it: the adjusted cuts are made as adjusted,
            // and not an instant of a rejected stretch is removed.
            let (map, _) = edits(store, &asset).unwrap();
            for operation in &adjusted {
                assert!(
                    map.cuts().contains(&operation.range),
                    "run {run}, {when}: {:?} is not cut as adjusted",
                    operation.range
                );
            }
            for operation in &rejected {
                assert!(
                    map.cuts().iter().all(|cut| !cut.overlaps(operation.range)),
                    "run {run}, {when}: the rejected {:?} is cut",
                    operation.range
                );
            }
        };
        check(&store, "after the run");
        if *params == dynamic_cutting_breaths() {
            // The engine did offer to cut around the rejected silence.
            assert!(cuts(&store, &asset).iter().any(|cut| {
                cut.state == OpState::Suggested && cut.range.start == breath_silence.end
            }));
        }
        accept_all(&mut store, &asset).unwrap();
        check(&store, "after accepting all");
    }

    // The last run can be undone and redone as one step each.
    let end = store.operations(Some(asset.id)).unwrap();
    store.undo().unwrap();
    assert_ne!(store.operations(Some(asset.id)).unwrap(), end);
    store.redo().unwrap();
    assert_eq!(store.operations(Some(asset.id)).unwrap(), end);
}

#[test]
fn accepting_all_leaves_rejected_and_decided_operations_alone() {
    let Some((mut store, asset, cache)) = project("accept_all", true) else {
        return;
    };
    suggest_cuts(
        &mut store,
        &asset,
        &cache,
        &CutParams::preset(Intensity::Balanced),
    )
    .unwrap();
    let all = store.operations(Some(asset.id)).unwrap();
    let gains: Vec<&Operation> = all.iter().filter(|op| op.kind == OpKind::Volume).collect();
    // The fixture has two breaths; balanced turns each down by 12 dB.
    assert_eq!(gains.len(), 2);
    // Nothing is in effect until it is accepted.
    let (map, accepted_gains) = edits(&store, &asset).unwrap();
    assert_eq!(map.output_duration(), map.source_duration());
    assert!(accepted_gains.is_empty());

    let first_cut = all.iter().find(|op| op.kind == OpKind::Cut).unwrap();
    set_state(&mut store, first_cut.id, OpState::Rejected).unwrap();
    // Setting the state it already has is not a new command.
    let revision = store.revision().unwrap();
    set_state(&mut store, first_cut.id, OpState::Rejected).unwrap();
    assert_eq!(store.revision().unwrap(), revision);

    let applied = accept_all(&mut store, &asset).unwrap();
    assert_eq!(applied.changes.len(), all.len() - 1);
    let after = store.operations(Some(asset.id)).unwrap();
    assert_eq!(find(&store, first_cut.id).unwrap().state, OpState::Rejected);
    assert!(after
        .iter()
        .filter(|op| op.id != first_cut.id)
        .all(|op| op.state == OpState::Accepted));

    let (map, accepted_gains) = edits(&store, &asset).unwrap();
    assert!(map.output_duration() < map.source_duration());
    assert!(map.cuts().iter().all(|cut| !cut.overlaps(first_cut.range)));
    assert_eq!(accepted_gains.len(), 2);
    assert!(accepted_gains.iter().all(|&(_, gain)| gain == -1200));
    // A second "accept all" has nothing left to do.
    let again = accept_all(&mut store, &asset).unwrap();
    assert!(again.changes.is_empty());
    assert_eq!(again.revision, applied.revision);

    // Putting a decision back to undecided is a command like any other.
    set_state(&mut store, first_cut.id, OpState::Suggested).unwrap();
    assert_eq!(
        find(&store, first_cut.id).unwrap().state,
        OpState::Suggested
    );
}

#[test]
fn a_range_outside_the_media_or_an_unknown_operation_is_refused() {
    let Some((mut store, asset, cache)) = project("refusals", true) else {
        return;
    };
    suggest_cuts(
        &mut store,
        &asset,
        &cache,
        &CutParams::preset(Intensity::Balanced),
    )
    .unwrap();
    let cut = cuts(&store, &asset).remove(1);
    let duration = asset.probe.duration;
    let before = store.operations(None).unwrap();

    let empty = SourceRange::new(cut.range.start, cut.range.start);
    let beyond = SourceRange::new(cut.range.start, duration + Micros(1));
    let negative = SourceRange::new(Micros(-1), cut.range.end);
    for range in [empty, beyond, negative] {
        assert!(matches!(
            adjust_range(&mut store, &asset, cut.id, range),
            Err(CutsError::InvalidRange)
        ));
    }
    assert!(matches!(
        adjust_range(&mut store, &asset, OpId(9_999), cut.range),
        Err(CutsError::UnknownOperation(9_999))
    ));
    assert!(matches!(
        set_state(&mut store, OpId(9_999), OpState::Accepted),
        Err(CutsError::UnknownOperation(9_999))
    ));
    // An operation of another asset is not this asset's to adjust.
    let other = add(&store, &fixture(), &asset.probe);
    assert!(matches!(
        adjust_range(&mut store, &other, cut.id, cut.range),
        Err(CutsError::UnknownOperation(_))
    ));
    // None of the refusals changed anything.
    assert_eq!(store.operations(None).unwrap(), before);

    // The whole media is a valid range, up to its very end.
    let whole = SourceRange::new(Micros::ZERO, duration);
    adjust_range(&mut store, &asset, cut.id, whole).unwrap();
    let (map, _) = edits(&store, &asset).unwrap();
    assert_eq!(map.output_duration(), Micros::ZERO);
}

#[test]
fn cuts_cannot_be_suggested_before_the_analyses_or_without_sound() {
    let Some((mut store, asset, cache)) = project("not_analysed", false) else {
        return;
    };
    let params = CutParams::preset(Intensity::Balanced);
    assert!(matches!(
        suggest_cuts(&mut store, &asset, &cache, &params),
        Err(CutsError::NotAnalysed("vad"))
    ));

    let silent = MediaInfo {
        audio: Vec::new(),
        ..asset.probe.clone()
    };
    let mute = add(&store, &fixture(), &silent);
    assert!(matches!(
        suggest_cuts(&mut store, &mute, &cache, &params),
        Err(CutsError::NoAudio)
    ));
    assert!(store.operations(None).unwrap().is_empty());
    assert_eq!(store.revision().unwrap(), 0);
}

#[test]
fn a_range_marked_by_hand_is_cut_kept_through_the_engine_and_undone() {
    let Some((mut store, asset, cache)) = project("range", true) else {
        return;
    };
    let duration = asset.probe.duration;
    let range = SourceRange::new(Micros::from_millis(2_000), Micros::from_millis(3_500));
    cut_range(&mut store, &asset, range).unwrap();
    let marked = |store: &ProjectStore| {
        cuts(store, &asset)
            .into_iter()
            .filter(|cut| cut.params["reason"] == "range")
            .collect::<Vec<_>>()
    };
    let made = marked(&store);
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].range, range);
    assert_eq!(made[0].origin, Origin::Manual);
    assert_eq!(made[0].state, OpState::Accepted);
    assert!(made[0].pinned);
    let (map, _) = edits(&store, &asset).unwrap();
    assert_eq!(map.output_duration(), duration - Micros::from_millis(1_500));

    // The engine leaves it alone.
    suggest_cuts(
        &mut store,
        &asset,
        &cache,
        &CutParams::preset(Intensity::Dynamic),
    )
    .unwrap();
    assert_eq!(marked(&store), made);

    // Out of the media, or empty: refused, nothing written.
    let past = SourceRange::new(
        duration - Micros::from_millis(10),
        duration + Micros::from_millis(10),
    );
    assert!(matches!(
        cut_range(&mut store, &asset, past),
        Err(CutsError::InvalidRange)
    ));
    let empty = SourceRange::new(Micros::from_millis(1_000), Micros::from_millis(1_000));
    assert!(matches!(
        cut_range(&mut store, &asset, empty),
        Err(CutsError::InvalidRange)
    ));

    // Undo takes the suggestions back first, then the cut.
    store.undo().unwrap();
    assert_eq!(marked(&store), made);
    store.undo().unwrap();
    assert!(marked(&store).is_empty());
}
