//! The effects bus (S7-A4, the part measured on the samples): disabling,
//! replacing and deleting one effect shows in the mixed sound, and the FLAC
//! the export takes holds the same samples.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use ae_core::media::{MediaFlags, MediaInfo};
use ae_core::project::MediaAsset;
use ae_core::time::Micros;
use ae_core::words::{Word, WordId};
use ae_effects::bus::{encode_flac, render, Bank};
use ae_effects::project::{
    add_effect, delete_effect, project, replace_sound, set_enabled, Place, Projected,
};
use ae_effects::{ensure_builtin, Stereo};
use ae_store::{Change, NewAsset, ProjectStore, TranscriptInfo, TranscriptRecord};
use ae_tasks::CancelToken;

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("bus")
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn project_with_words(dir: &Path) -> (ProjectStore, MediaAsset) {
    let mut store = ProjectStore::create(&dir.join("ação.autoedit"), "Efeitos", "test").unwrap();
    let info = MediaInfo {
        container: "mp4".into(),
        duration: Micros(10_000_000),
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
            text: format!("p{index}"),
            heard: format!("p{index}"),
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

fn bank(dir: &Path) -> Bank {
    let sounds = ensure_builtin(&dir.join("library")).unwrap();
    let paths: HashMap<String, PathBuf> = sounds
        .into_iter()
        .map(|sound| (sound.id, sound.path))
        .collect();
    Bank::load(&paths).unwrap()
}

fn effects(store: &ProjectStore, asset: &MediaAsset, bank: &Bank) -> Vec<Projected> {
    let words = store.words(asset.id).unwrap();
    let operations = store.operations(Some(asset.id)).unwrap();
    project(&words, &operations, asset.probe.duration, &bank.durations()).unwrap()
}

/// Energy of the bus over `length` frames from `start`.
fn energy(bus: &Stereo, start: usize, length: usize) -> f64 {
    bus.left[start..start + length]
        .iter()
        .chain(&bus.right[start..start + length])
        .map(|v| f64::from(*v) * f64::from(*v))
        .sum()
}

/// Normalised correlation of the bus from `start` with `sound`.
fn likeness(bus: &Stereo, start: usize, sound: &Stereo) -> f64 {
    let length = sound.len().min(bus.len() - start);
    let mut dot = 0.0;
    let mut a = 0.0;
    let mut b = 0.0;
    for index in 0..length {
        for (x, y) in [
            (bus.left[start + index], sound.left[index]),
            (bus.right[start + index], sound.right[index]),
        ] {
            dot += f64::from(x) * f64::from(y);
            a += f64::from(x) * f64::from(x);
            b += f64::from(y) * f64::from(y);
        }
    }
    dot / (a.sqrt() * b.sqrt()).max(1e-12)
}

#[test]
fn disabling_replacing_and_deleting_one_effect_shows_in_the_bus() {
    let dir = scratch("single");
    let bank = bank(&dir);
    let (mut store, asset) = project_with_words(&dir);
    let words = store.words(asset.id).unwrap();
    for (index, sound) in [(1, "pop-1"), (4, "pop-2"), (7, "transition-1")] {
        add_effect(
            &mut store,
            &asset,
            Place::Word(words[index].id.0),
            sound,
            0.0,
        )
        .unwrap();
    }
    let total = 10 * 48_000;
    let before = render(&effects(&store, &asset, &bank), &bank, total);
    let pop1 = bank.get("pop-1").unwrap();
    let pop2 = bank.get("pop-2").unwrap();
    let whoosh = bank.get("whoosh-1").unwrap();
    let transition = bank.get("transition-1").unwrap();
    assert!(likeness(&before, 48_000, pop1) > 0.999);
    assert!(likeness(&before, 4 * 48_000, pop2) > 0.999);
    assert!(likeness(&before, 7 * 48_000, transition) > 0.999);

    let ids: Vec<_> = effects(&store, &asset, &bank)
        .iter()
        .map(|e| e.op)
        .collect();
    set_enabled(&mut store, &asset, ids[0], false).unwrap();
    replace_sound(&mut store, &asset, ids[1], "whoosh-1").unwrap();
    delete_effect(&mut store, &asset, ids[2]).unwrap();
    let after = render(&effects(&store, &asset, &bank), &bank, total);

    // The disabled effect and the deleted one are silent where they were.
    assert_eq!(energy(&after, 48_000, pop1.len()), 0.0);
    assert_eq!(
        energy(&after, 7 * 48_000, transition.len().min(3 * 48_000)),
        0.0
    );
    // The replaced one plays the new sound, not the old one.
    assert!(likeness(&after, 4 * 48_000, whoosh) > 0.999);
    assert!(likeness(&after, 4 * 48_000, pop2) < 0.5);
    // Nothing else is heard.
    let elsewhere = energy(&after, 0, 4 * 48_000)
        + energy(
            &after,
            4 * 48_000 + whoosh.len(),
            total - 4 * 48_000 - whoosh.len(),
        );
    assert_eq!(elsewhere, 0.0);
}

#[test]
fn the_flac_of_the_bus_holds_the_same_samples() {
    let dir = scratch("flac");
    let bank = bank(&dir);
    let (mut store, asset) = project_with_words(&dir);
    let words = store.words(asset.id).unwrap();
    add_effect(
        &mut store,
        &asset,
        Place::Word(words[2].id.0),
        "whoosh-3",
        -6.0,
    )
    .unwrap();
    add_effect(
        &mut store,
        &asset,
        Place::Word(words[6].id.0),
        "bass_hit-1",
        -14.0,
    )
    .unwrap();
    let effects = effects(&store, &asset, &bank);
    let flac = dir.join("efeitos ação.flac");
    encode_flac(
        Path::new("ffmpeg"),
        &effects,
        &bank,
        10_000_000,
        &flac,
        &CancelToken::new(),
    )
    .unwrap();
    let decoded = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(&flac)
        .args(["-f", "f32le", "-"])
        .output()
        .unwrap();
    assert!(decoded.status.success());
    let samples: Vec<f32> = decoded
        .stdout
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect();
    let bus = render(&effects, &bank, 10 * 48_000);
    assert_eq!(samples.len(), bus.len() * 2);
    let worst = samples
        .chunks_exact(2)
        .zip(bus.left.iter().zip(&bus.right))
        .map(|(pair, (l, r))| (pair[0] - l).abs().max((pair[1] - r).abs()))
        .fold(0.0f32, f32::max);
    // 24 bits: a step of 1.2e-7.
    assert!(worst < 1e-6, "{worst}");
}

#[test]
fn an_effect_whose_sound_is_gone_is_an_error_that_names_it() {
    let dir = scratch("som ausente");
    let (mut store, asset) = project_with_words(&dir);
    let words = store.words(asset.id).unwrap();
    add_effect(
        &mut store,
        &asset,
        Place::Word(words[1].id.0),
        "user-0123456789abcdef",
        0.0,
    )
    .unwrap();
    let operations = store.operations(Some(asset.id)).unwrap();
    let effects = project(&words, &operations, asset.probe.duration, &HashMap::new()).unwrap();
    assert_eq!(effects.len(), 1, "kept, to be shown");
    assert!(effects[0].missing);
    let bank = Bank::from_sounds(HashMap::new());
    let flac = dir.join("efeitos.flac");
    let error = encode_flac(
        Path::new("ffmpeg"),
        &effects,
        &bank,
        10_000_000,
        &flac,
        &CancelToken::new(),
    )
    .unwrap_err();
    assert!(
        error.to_string().contains("user-0123456789abcdef"),
        "{error}"
    );
    assert!(!flac.exists());

    // Disabled, it is not heard, and the bus is made.
    let id = operations[0].id;
    set_enabled(&mut store, &asset, id, false).unwrap();
    let operations = store.operations(Some(asset.id)).unwrap();
    let effects = project(&words, &operations, asset.probe.duration, &HashMap::new()).unwrap();
    encode_flac(
        Path::new("ffmpeg"),
        &effects,
        &bank,
        10_000_000,
        &flac,
        &CancelToken::new(),
    )
    .unwrap();
}
