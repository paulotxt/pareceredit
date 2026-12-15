//! The `Reframe` operations in a real project (ADR 0020, item 5): the
//! format, the holds, their checks and undo.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use ae_core::media::{MediaFlags, MediaInfo};
use ae_core::time::Micros;
use ae_frame::reframe::{add_hold, delete_hold, read, set_format, set_hold};
use ae_frame::{Aspect, FollowMode, FrameError};
use ae_store::{NewAsset, ProjectStore};

fn project(test: &str) -> (ProjectStore, ae_core::project::MediaAsset) {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("enquadramento")
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = ProjectStore::create(&dir.join("ação.autoedit"), "Enquadramento", "test").unwrap();
    let info = MediaInfo {
        container: "mp4".into(),
        duration: Micros(60_000_000),
        start_time: Micros::ZERO,
        size_bytes: 1,
        video: None,
        audio: Vec::new(),
    };
    let asset = store
        .add_asset(NewAsset {
            original_path: "C:\\vídeos\\fala.mp4",
            fast_hash: "hash",
            probe: &info,
            flags: MediaFlags::default(),
        })
        .unwrap();
    (store, asset)
}

fn s(seconds: i64) -> Micros {
    Micros(seconds * 1_000_000)
}

#[test]
fn the_format_is_set_changed_removed_and_undone() {
    let (mut store, asset) = project("formato");
    let ops = |store: &ProjectStore| read(&store.operations(Some(asset.id)).unwrap()).unwrap();
    assert!(
        ops(&store).is_none(),
        "no format: the proportions of the source"
    );

    set_format(
        &mut store,
        &asset,
        Some((Aspect::Vertical, FollowMode::Center)),
        false,
    )
    .unwrap();
    assert_eq!(ops(&store).unwrap().aspect, Aspect::Vertical);
    set_format(
        &mut store,
        &asset,
        Some((Aspect::Portrait, FollowMode::Center)),
        false,
    )
    .unwrap();
    assert_eq!(ops(&store).unwrap().aspect, Aspect::Portrait);
    let count = store.operations(Some(asset.id)).unwrap().len();
    assert_eq!(count, 1, "one format operation, updated in place");

    store.undo().unwrap();
    assert_eq!(ops(&store).unwrap().aspect, Aspect::Vertical);
    set_format(&mut store, &asset, None, false).unwrap();
    assert!(ops(&store).is_none());
    assert!(matches!(
        set_format(&mut store, &asset, None, false),
        Err(FrameError::Invalid(_))
    ));
}

#[test]
fn following_the_face_needs_the_model() {
    let (mut store, asset) = project("rosto");
    let refused = set_format(
        &mut store,
        &asset,
        Some((Aspect::Vertical, FollowMode::Face)),
        false,
    );
    assert!(matches!(refused, Err(FrameError::FacesUnavailable)));
    set_format(
        &mut store,
        &asset,
        Some((Aspect::Vertical, FollowMode::Face)),
        true,
    )
    .unwrap();
}

#[test]
fn holds_are_added_moved_deleted_and_never_overlap() {
    let (mut store, asset) = project("fixos");
    set_format(
        &mut store,
        &asset,
        Some((Aspect::Square, FollowMode::Center)),
        false,
    )
    .unwrap();
    add_hold(&mut store, &asset, s(2), s(5), 0.25, 0.5).unwrap();
    add_hold(&mut store, &asset, s(10), s(12), 0.75, 0.4).unwrap();
    assert!(matches!(
        add_hold(&mut store, &asset, s(4), s(11), 0.5, 0.5),
        Err(FrameError::Overlap)
    ));
    assert!(matches!(
        add_hold(&mut store, &asset, s(20), s(20), 0.5, 0.5),
        Err(FrameError::Invalid(_))
    ));
    assert!(matches!(
        add_hold(&mut store, &asset, s(20), s(22), 1.5, 0.5),
        Err(FrameError::Invalid(_))
    ));

    let reframe = read(&store.operations(Some(asset.id)).unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(reframe.holds.len(), 2);
    assert_eq!((reframe.holds[0].start, reframe.holds[0].x), (s(2), 0.25));
    let first = reframe.holds[0].id;
    let second = reframe.holds[1].id;

    // Moving onto the other is refused; moving within its own place is not.
    assert!(matches!(
        set_hold(&mut store, &asset, first, s(9), s(11), 0.3, 0.5),
        Err(FrameError::Overlap)
    ));
    set_hold(&mut store, &asset, first, s(3), s(6), 0.3, 0.6).unwrap();
    let reframe = read(&store.operations(Some(asset.id)).unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(
        (
            reframe.holds[0].start,
            reframe.holds[0].end,
            reframe.holds[0].y
        ),
        (s(3), s(6), 0.6)
    );

    delete_hold(&mut store, &asset, second).unwrap();
    assert_eq!(
        read(&store.operations(Some(asset.id)).unwrap())
            .unwrap()
            .unwrap()
            .holds
            .len(),
        1
    );
    store.undo().unwrap();
    assert_eq!(
        read(&store.operations(Some(asset.id)).unwrap())
            .unwrap()
            .unwrap()
            .holds
            .len(),
        2
    );

    // The format is not a hold.
    let format_id = store
        .operations(Some(asset.id))
        .unwrap()
        .into_iter()
        .find(|op| op.params["kind"] == "format")
        .unwrap()
        .id;
    assert!(matches!(
        delete_hold(&mut store, &asset, format_id),
        Err(FrameError::NotAHold)
    ));
}
