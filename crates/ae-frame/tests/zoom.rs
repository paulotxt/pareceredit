//! The `Zoom` operations in a real project (ADR 0020, items 12 and 13):
//! zooms by hand, their checks, the automatic zoom on the marked words,
//! running it again and undo.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use ae_core::media::{MediaFlags, MediaInfo};
use ae_core::ops::{OpState, Origin};
use ae_core::project::MediaAsset;
use ae_core::time::Micros;
use ae_core::words::{Word, WordId};
use ae_effects::project::{mark_word, EmphasisLevel};
use ae_frame::zoom::{
    add_zoom, delete_zoom, set_zoom, zoom_marked_words, zooms, AUTO_HIGHLIGHT, AUTO_IMPACT,
};
use ae_frame::{FrameError, ZoomCentre, ZoomParams, ZoomStyle};
use ae_store::{Change, NewAsset, ProjectStore, TranscriptInfo, TranscriptRecord};

/// A minute of media with ten words, one a second, each 600 ms long.
fn project(test: &str) -> (ProjectStore, MediaAsset) {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("zoom")
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut store = ProjectStore::create(&dir.join("ação.autoedit"), "Zoom", "test").unwrap();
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
    let words: Vec<Word> = (0..10)
        .map(|index| Word {
            id: WordId(0),
            asset_id: asset.id,
            text: format!("palavra{index}"),
            heard: format!("palavra{index}"),
            start: Micros(index * 1_000_000),
            end: Micros(index * 1_000_000 + 600_000),
            confidence: 1.0,
            speaker: None,
            is_filler: false,
        })
        .collect();
    store
        .apply(
            "transcript.set",
            vec![Change::Transcript {
                asset_id: asset.id,
                before: None,
                after: Some(TranscriptRecord {
                    info: TranscriptInfo {
                        model: "test".into(),
                        language: "pt".into(),
                        cache_key: "key".into(),
                    },
                    words,
                }),
            }],
        )
        .unwrap();
    (store, asset)
}

fn word(store: &ProjectStore, asset: &MediaAsset, index: usize) -> i64 {
    store.words(asset.id).unwrap()[index].id.0
}

fn params(scale: f64) -> ZoomParams {
    ZoomParams {
        scale,
        style: ZoomStyle::Punch,
        centre: ZoomCentre::Target,
    }
}

#[test]
fn a_zoom_by_hand_is_checked_changed_removed_and_undone() {
    let (mut store, asset) = project("manual");
    let w = word(&store, &asset, 3);
    let read = |store: &ProjectStore| zooms(&store.operations(Some(asset.id)).unwrap()).unwrap();

    // A scale out of range is refused, never clamped (ADR 0020, item 12).
    assert!(matches!(
        add_zoom(&mut store, &asset, w, params(2.5)),
        Err(FrameError::Invalid(_))
    ));
    assert!(read(&store).is_empty());

    add_zoom(&mut store, &asset, w, params(1.5)).unwrap();
    let zoom = read(&store)[0];
    assert_eq!(
        (zoom.start, zoom.end),
        (Micros(3_000_000), Micros(3_600_000))
    );
    assert_eq!(zoom.params.scale, 1.5);
    assert!(
        matches!(
            add_zoom(&mut store, &asset, w, params(1.2)),
            Err(FrameError::Invalid(_))
        ),
        "one zoom per word"
    );
    assert!(matches!(
        add_zoom(&mut store, &asset, 9999, params(1.2)),
        Err(FrameError::Invalid(_))
    ));

    set_zoom(&mut store, &asset, zoom.id, params(1.8)).unwrap();
    assert_eq!(read(&store)[0].params.scale, 1.8);
    assert!(matches!(
        set_zoom(&mut store, &asset, zoom.id, params(2.01)),
        Err(FrameError::Invalid(_))
    ));
    store.undo().unwrap();
    assert_eq!(read(&store)[0].params.scale, 1.5);

    delete_zoom(&mut store, &asset, zoom.id).unwrap();
    assert!(read(&store).is_empty());
    assert!(
        store.operations(Some(asset.id)).unwrap().is_empty(),
        "a zoom by hand is deleted"
    );
    store.undo().unwrap();
    assert_eq!(read(&store).len(), 1);
}

#[test]
fn the_marked_words_get_zooms_that_running_again_respects() {
    let (mut store, asset) = project("automatico");
    let (w1, w4, w7) = (
        word(&store, &asset, 1),
        word(&store, &asset, 4),
        word(&store, &asset, 7),
    );
    mark_word(&mut store, &asset, w1, Some(EmphasisLevel::Highlight)).unwrap();
    mark_word(&mut store, &asset, w4, Some(EmphasisLevel::Impact)).unwrap();
    mark_word(&mut store, &asset, w7, Some(EmphasisLevel::Impact)).unwrap();
    let all = |store: &ProjectStore| store.operations(Some(asset.id)).unwrap();
    let read = |store: &ProjectStore| zooms(&all(store)).unwrap();

    zoom_marked_words(&mut store, &asset).unwrap();
    let first = read(&store);
    let scales: Vec<(i64, f64)> = first.iter().map(|z| (z.word_id, z.params.scale)).collect();
    assert_eq!(
        scales,
        [(w1, AUTO_HIGHLIGHT), (w4, AUTO_IMPACT), (w7, AUTO_IMPACT)]
    );
    assert!(first.iter().all(|z| z.params.style == ZoomStyle::Smooth));

    // The user changes the zoom on word 4 and refuses the one on word 7.
    let on = |zooms: &[ae_frame::Zoom], word| zooms.iter().find(|z| z.word_id == word).unwrap().id;
    set_zoom(&mut store, &asset, on(&first, w4), params(1.4)).unwrap();
    delete_zoom(&mut store, &asset, on(&first, w7)).unwrap();
    let refused = all(&store)
        .into_iter()
        .find(|op| op.id == on(&first, w7))
        .unwrap();
    assert_eq!(
        refused.state,
        OpState::Rejected,
        "an automatic zoom is refused, not deleted"
    );

    // Running again: word 1 is replaced, word 4 keeps the user's zoom,
    // word 7 does not come back.
    zoom_marked_words(&mut store, &asset).unwrap();
    let second = read(&store);
    let scales: Vec<(i64, f64)> = second.iter().map(|z| (z.word_id, z.params.scale)).collect();
    assert_eq!(scales, [(w1, AUTO_HIGHLIGHT), (w4, 1.4)]);
    assert_ne!(on(&second, w1), on(&first, w1), "replaced by the new run");
    let replaced = all(&store)
        .into_iter()
        .find(|op| op.id == on(&second, w1))
        .unwrap();
    assert!(matches!(replaced.origin, Origin::Auto { ref module, .. } if module == "zoom"));
    assert!(!replaced.pinned);

    // One undo takes the whole run back.
    store.undo().unwrap();
    assert_eq!(on(&read(&store), w1), on(&first, w1));
}
