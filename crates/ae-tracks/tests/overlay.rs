//! Overlays on the timeline (ADR 0019, item 11): where they start, how
//! long they may last, where they go on the picture.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use ae_core::media::{MediaFlags, MediaInfo};
use ae_core::time::Micros;
use ae_store::{NewAsset, ProjectStore};
use ae_tracks::overlay::{
    add_overlay, delete_overlay, overlays, set_overlay_placement, set_overlay_span, Placement,
};
use ae_tracks::{FileRef, TracksError};

fn project(test: &str) -> (ProjectStore, ae_core::project::MediaAsset) {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("sobreposições")
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = ProjectStore::create(&dir.join("ação.autoedit"), "Sobreposições", "test").unwrap();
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

fn file(image: bool, seconds: i64) -> FileRef {
    FileRef {
        path: if image {
            "C:\\logo.png"
        } else {
            "C:\\b-roll.mp4"
        }
        .into(),
        fast_hash: "hash".into(),
        duration_us: if image { 0 } else { seconds * 1_000_000 },
        has_audio: false,
        image,
        width: 1920,
        height: 1080,
    }
}

#[test]
fn a_video_lasts_its_length_over_the_whole_picture_and_a_logo_goes_in_the_corner() {
    let (mut store, asset) = project("padroes");
    add_overlay(&mut store, &asset, file(false, 4), 1_000_000).unwrap();
    add_overlay(&mut store, &asset, file(true, 0), 0).unwrap();
    let all = overlays(&store.operations(Some(asset.id)).unwrap()).unwrap();
    // From the lowest layer up.
    assert_eq!((all[0].params.layer, all[0].params.width), (0, 1.0));
    assert_eq!((all[0].start_us, all[0].end_us), (1_000_000, 5_000_000));
    assert_eq!(all[1].params.layer, 1);
    assert!(all[1].params.width < 0.5 && all[1].params.x > 0.5);
    assert_eq!(all[1].end_us, 5_000_000);
    let no_picture = FileRef {
        width: 0,
        height: 0,
        ..file(false, 4)
    };
    assert!(matches!(
        add_overlay(&mut store, &asset, no_picture, 0),
        Err(TracksError::NoPicture(_))
    ));
}

#[test]
fn a_video_stays_inside_its_file_and_a_picture_lasts_as_long_as_wanted() {
    let (mut store, asset) = project("limites");
    add_overlay(&mut store, &asset, file(false, 4), 0).unwrap();
    add_overlay(&mut store, &asset, file(true, 0), 0).unwrap();
    let [video, logo] = overlays(&store.operations(Some(asset.id)).unwrap())
        .unwrap()
        .try_into()
        .unwrap();
    assert!(matches!(
        set_overlay_span(&mut store, &asset, video.op, 0, 3_500_000, 1_000_000),
        Err(TracksError::Invalid(_))
    ));
    set_overlay_span(
        &mut store, &asset, video.op, 2_000_000, 5_000_000, 1_000_000,
    )
    .unwrap();
    set_overlay_span(&mut store, &asset, logo.op, 0, 50_000_000, 0).unwrap();
    assert!(matches!(
        set_overlay_placement(
            &mut store,
            &asset,
            logo.op,
            Placement {
                x: 0.5,
                y: 0.5,
                width: 0.01,
                opacity: 1.0,
                layer: 1,
            },
        ),
        Err(TracksError::Invalid(_))
    ));
    assert!(matches!(
        set_overlay_placement(
            &mut store,
            &asset,
            logo.op,
            Placement {
                x: 0.5,
                y: 0.5,
                width: 0.3,
                opacity: 1.0,
                layer: 4,
            },
        ),
        Err(TracksError::Invalid(_))
    ));
    set_overlay_placement(
        &mut store,
        &asset,
        logo.op,
        Placement {
            x: 0.1,
            y: 0.9,
            width: 0.3,
            opacity: 0.5,
            layer: 2,
        },
    )
    .unwrap();
    let [video, logo] = overlays(&store.operations(Some(asset.id)).unwrap())
        .unwrap()
        .try_into()
        .unwrap();
    assert_eq!(
        (video.start_us, video.params.trim_us),
        (2_000_000, 1_000_000)
    );
    assert_eq!(
        (logo.end_us, logo.params.layer, logo.params.opacity),
        (50_000_000, 2, 0.5)
    );
    delete_overlay(&mut store, &asset, video.op).unwrap();
    assert_eq!(
        overlays(&store.operations(Some(asset.id)).unwrap())
            .unwrap()
            .len(),
        1
    );
    store.undo().unwrap();
    assert_eq!(
        overlays(&store.operations(Some(asset.id)).unwrap())
            .unwrap()
            .len(),
        2
    );
}
