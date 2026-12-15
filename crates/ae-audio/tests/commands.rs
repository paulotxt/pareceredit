//! The voice chain is one undoable manual operation per asset, on a real
//! project file.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use ae_audio::chain::{AudioPreset, VoiceChain};
use ae_audio::{chain_of, disable, set_chain, ChainError};
use ae_core::media::{AudioStream, MediaFlags, MediaInfo};
use ae_core::ops::{OpKind, Origin};
use ae_core::project::MediaAsset;
use ae_core::time::Micros;
use ae_store::{NewAsset, ProjectStore};

fn project(test: &str) -> (ProjectStore, MediaAsset) {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("audio-commands")
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = ProjectStore::create(&dir.join("áudio.autoedit"), "Áudio", "test").unwrap();
    let info = MediaInfo {
        container: "mp4".into(),
        duration: Micros::from_millis(10_000),
        start_time: Micros::ZERO,
        size_bytes: 1,
        video: None,
        audio: vec![AudioStream {
            index: 0,
            codec: "aac".into(),
            sample_rate: 48_000,
            channels: 1,
            language: None,
        }],
    };
    let asset = store
        .add_asset(NewAsset {
            original_path: "C:\\vídeos\\aula.mp4",
            fast_hash: "hash",
            probe: &info,
            flags: MediaFlags::default(),
        })
        .unwrap();
    (store, asset)
}

#[test]
fn the_chain_is_one_manual_operation_that_can_be_undone() {
    let (mut store, asset) = project("undo");
    assert_eq!(chain_of(&store, &asset).unwrap(), None);

    let podcast = VoiceChain {
        preset: AudioPreset::Podcast,
        ..VoiceChain::default()
    };
    set_chain(&mut store, &asset, &podcast).unwrap();
    assert_eq!(chain_of(&store, &asset).unwrap(), Some(podcast));
    let social = VoiceChain {
        target_lufs: Some(-14.0),
        denoise_db: 0,
        ..podcast
    };
    set_chain(&mut store, &asset, &social).unwrap();
    assert_eq!(chain_of(&store, &asset).unwrap(), Some(social));
    let ops: Vec<_> = store
        .operations(Some(asset.id))
        .unwrap()
        .into_iter()
        .filter(|op| op.kind == OpKind::AudioChain)
        .collect();
    assert_eq!(ops.len(), 1);
    assert_eq!(ops[0].origin, Origin::Manual);
    assert!(ops[0].pinned);

    store.undo().unwrap();
    assert_eq!(chain_of(&store, &asset).unwrap(), Some(podcast));
    disable(&mut store, &asset).unwrap();
    assert_eq!(chain_of(&store, &asset).unwrap(), None);
    store.undo().unwrap();
    assert_eq!(chain_of(&store, &asset).unwrap(), Some(podcast));
}

#[test]
fn out_of_range_settings_are_refused() {
    let (mut store, asset) = project("limits");
    let loud = VoiceChain {
        target_lufs: Some(0.0),
        ..VoiceChain::default()
    };
    assert!(matches!(
        set_chain(&mut store, &asset, &loud),
        Err(ChainError::Target(_))
    ));
    let strong = VoiceChain {
        denoise_db: 101,
        ..VoiceChain::default()
    };
    assert!(matches!(
        set_chain(&mut store, &asset, &strong),
        Err(ChainError::Denoise(101))
    ));
    assert_eq!(chain_of(&store, &asset).unwrap(), None);
}

#[test]
fn the_external_sound_is_one_manual_operation_that_can_be_undone() {
    use ae_audio::{external_of, remove_external, set_external, ExternalSound};

    let (mut store, asset) = project("external");
    assert_eq!(external_of(&store, &asset).unwrap(), None);
    let lapel = ExternalSound {
        path: "D:\\gravador\\lapela ação.wav".into(),
        stream: 0,
        offset_us: 2_500_000,
        peak: 0.75,
        ratio: 10.5,
    };
    set_external(&mut store, &asset, &lapel).unwrap();
    assert_eq!(external_of(&store, &asset).unwrap(), Some(lapel.clone()));
    let again = ExternalSound {
        offset_us: -1_250_000,
        ..lapel.clone()
    };
    set_external(&mut store, &asset, &again).unwrap();
    let ops: Vec<_> = store
        .operations(Some(asset.id))
        .unwrap()
        .into_iter()
        .filter(|op| op.kind == OpKind::ExternalAudio)
        .collect();
    assert_eq!(ops.len(), 1, "one external sound per asset");
    assert_eq!(ops[0].origin, Origin::Manual);
    assert_eq!(again.offset(), Micros(-1_250_000));

    remove_external(&mut store, &asset).unwrap();
    assert_eq!(external_of(&store, &asset).unwrap(), None);
    store.undo().unwrap();
    assert_eq!(external_of(&store, &asset).unwrap(), Some(again));
    store.undo().unwrap();
    assert_eq!(external_of(&store, &asset).unwrap(), Some(lapel));
}
