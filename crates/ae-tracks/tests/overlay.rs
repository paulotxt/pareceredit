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

/// The overlays of the sequence (ADR 0031, items 1 to 7): on the anchor of
/// the sequence, never read as the overlays of a video, each command one
/// step of the undo.
#[test]
fn an_overlay_of_the_sequence_is_a_picture_or_a_text_on_its_timeline() {
    use ae_core::ops::Anchor;
    use ae_tracks::sequence_operations;
    use ae_tracks::sequence_overlay::{
        add_sequence_image, add_sequence_text, delete_sequence_overlay, sequence_overlays,
        set_sequence_overlay_fades, set_sequence_overlay_placement, set_sequence_overlay_span,
        set_sequence_overlay_text, TextParams,
    };

    let (mut store, asset) = project("sequência");
    // A video is not a picture for the sequence.
    assert!(add_sequence_image(&mut store, file(false, 5), 0, 30_000_000).is_err());
    add_sequence_image(&mut store, file(true, 0), 1_000_000, 30_000_000).unwrap();
    // A new text near the end lasts up to the end of the sequence.
    add_sequence_text(&mut store, "Título da sequência", 28_000_000, 30_000_000).unwrap();
    let read = sequence_overlays(&sequence_operations(&store).unwrap()).unwrap();
    assert_eq!(read.len(), 2);
    let (picture, text) = (&read[0], &read[1]);
    assert_eq!((picture.start_us, picture.end_us), (1_000_000, 6_000_000));
    assert_eq!((text.start_us, text.end_us), (28_000_000, 30_000_000));
    assert!(text.params.file.is_none());
    for op in sequence_operations(&store).unwrap() {
        assert!(matches!(op.anchor, Anchor::Sequence { .. }));
    }
    // A video reads none of them.
    assert!(overlays(&store.operations(Some(asset.id)).unwrap())
        .unwrap()
        .is_empty());
    assert!(matches!(
        delete_overlay(&mut store, &asset, picture.op),
        Err(TracksError::NotThisKind(_))
    ));

    set_sequence_overlay_span(&mut store, picture.op, 2_000_000, 12_000_000).unwrap();
    set_sequence_overlay_fades(&mut store, picture.op, 400, 20_000).unwrap();
    set_sequence_overlay_placement(
        &mut store,
        picture.op,
        Placement {
            x: 0.5,
            y: 0.5,
            width: 0.3,
            opacity: 0.8,
            layer: 3,
        },
    )
    .unwrap();
    let text_params = TextParams {
        content: "Outro título".into(),
        template: "social-media".into(),
        size: 0.08,
    };
    set_sequence_overlay_text(&mut store, text.op, text_params.clone()).unwrap();
    // A picture has no text.
    assert!(set_sequence_overlay_text(&mut store, picture.op, text_params.clone()).is_err());
    let read = sequence_overlays(&sequence_operations(&store).unwrap()).unwrap();
    let picture = read
        .iter()
        .find(|overlay| overlay.op == picture.op)
        .unwrap();
    assert_eq!((picture.start_us, picture.end_us), (2_000_000, 12_000_000));
    assert_eq!(
        (picture.params.fade_in_ms, picture.params.fade_out_ms),
        (400, 10_000)
    );
    assert_eq!((picture.params.opacity, picture.params.layer), (0.8, 3));
    let text = read.iter().find(|overlay| overlay.op == text.op).unwrap();
    assert_eq!(text.params.text.as_ref(), Some(&text_params));

    // Each command is one step of the undo.
    store.undo().unwrap();
    let read = sequence_overlays(&sequence_operations(&store).unwrap()).unwrap();
    let text = read.iter().find(|overlay| overlay.op == text.op).unwrap();
    assert_eq!(
        text.params.text.as_ref().unwrap().content,
        "Título da sequência"
    );
    delete_sequence_overlay(&mut store, text.op).unwrap();
    assert_eq!(
        sequence_overlays(&sequence_operations(&store).unwrap())
            .unwrap()
            .len(),
        1
    );
    store.undo().unwrap();
    assert_eq!(
        sequence_overlays(&sequence_operations(&store).unwrap())
            .unwrap()
            .len(),
        2
    );
}
