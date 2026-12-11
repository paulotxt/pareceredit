//! Effects as operations of a project: where they land as the cuts change
//! (S7-A2), and the commands that change one effect.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ae_core::media::{MediaFlags, MediaInfo};
use ae_core::ops::{Anchor, OpId, OpKind, OpState, Operation, Origin, SourceRange};
use ae_core::project::MediaAsset;
use ae_core::time::Micros;
use ae_core::words::{Word, WordId};
use ae_effects::project::{
    add_effect, delete_effect, mark_word, marks, project, replace_sound, set_enabled,
    EmphasisLevel, Place, Projected,
};
use ae_store::{Change, NewAsset, ProjectStore, TranscriptInfo, TranscriptRecord};

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("effects")
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("ação e efeitos.autoedit")
}

/// A minute of media with ten words, one a second, each 600 ms long.
fn project_with_words(test: &str) -> (ProjectStore, MediaAsset) {
    let mut store = ProjectStore::create(&scratch(test), "Efeitos", "test").unwrap();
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

fn cut(store: &mut ProjectStore, asset: &MediaAsset, start: i64, end: i64) {
    let op = Operation {
        id: OpId(0),
        kind: OpKind::Cut,
        anchor: Anchor::Source {
            asset_id: asset.id,
            at: Micros(start),
        },
        range: SourceRange::new(Micros(start), Micros(end)),
        params: serde_json::json!({ "reason": "range" }),
        origin: Origin::Manual,
        state: OpState::Accepted,
        pinned: true,
        confidence: None,
        revision: 0,
    };
    store
        .apply("cuts.range", vec![Change::Insert { op }])
        .unwrap();
}

fn durations() -> HashMap<String, i64> {
    HashMap::from([
        ("pop-1".to_owned(), 600_000),
        ("pop-2".to_owned(), 600_000),
        ("transition-1".to_owned(), 1_200_000),
    ])
}

fn now(store: &ProjectStore, asset: &MediaAsset) -> Vec<Projected> {
    let words = store.words(asset.id).unwrap();
    let operations = store.operations(Some(asset.id)).unwrap();
    project(&words, &operations, asset.probe.duration, &durations()).unwrap()
}

fn starts(effects: &[Projected]) -> Vec<(String, i64)> {
    effects
        .iter()
        .map(|effect| (effect.sound.clone(), effect.start_us))
        .collect()
}

/// S7-A2: an effect on a word follows the cuts before the word, and goes
/// away when the word itself is cut; undoing the cut brings it back.
#[test]
fn effects_on_words_follow_the_cuts_and_go_with_their_word() {
    let (mut store, asset) = project_with_words("follow");
    let words = store.words(asset.id).unwrap();
    let fifth = words[5].id.0;
    add_effect(&mut store, &asset, Place::Word(fifth), "pop-1", -6.0).unwrap();
    add_effect(
        &mut store,
        &asset,
        Place::Source(Micros(20_000_000)),
        "transition-1",
        -6.0,
    )
    .unwrap();
    assert_eq!(
        starts(&now(&store, &asset)),
        [
            ("pop-1".to_owned(), 5_000_000),
            ("transition-1".to_owned(), 20_000_000)
        ]
    );

    // Two seconds cut before the word: both effects move with the content.
    cut(&mut store, &asset, 1_000_000, 3_000_000);
    assert_eq!(
        starts(&now(&store, &asset)),
        [
            ("pop-1".to_owned(), 3_000_000),
            ("transition-1".to_owned(), 18_000_000)
        ]
    );

    // The word itself cut: its effect goes, the other moves on.
    cut(&mut store, &asset, 4_900_000, 5_800_000);
    assert_eq!(
        starts(&now(&store, &asset)),
        [("transition-1".to_owned(), 17_100_000)]
    );
    // It is still in the project, and comes back with an undo.
    assert_eq!(
        store
            .operations(Some(asset.id))
            .unwrap()
            .iter()
            .filter(|op| op.kind == OpKind::Sfx)
            .count(),
        2
    );
    store.undo().unwrap();
    assert_eq!(
        starts(&now(&store, &asset)),
        [
            ("pop-1".to_owned(), 3_000_000),
            ("transition-1".to_owned(), 18_000_000)
        ]
    );

    // A cut over a moment of the media takes the effect there away too.
    cut(&mut store, &asset, 19_000_000, 21_000_000);
    assert_eq!(
        starts(&now(&store, &asset)),
        [("pop-1".to_owned(), 3_000_000)]
    );
}

#[test]
fn one_effect_is_disabled_replaced_or_deleted_on_its_own() {
    let (mut store, asset) = project_with_words("single");
    let words = store.words(asset.id).unwrap();
    for index in [1, 4, 7] {
        add_effect(
            &mut store,
            &asset,
            Place::Word(words[index].id.0),
            "pop-1",
            -6.0,
        )
        .unwrap();
    }
    let ids: Vec<OpId> = now(&store, &asset).iter().map(|effect| effect.op).collect();
    set_enabled(&mut store, &asset, ids[0], false).unwrap();
    replace_sound(&mut store, &asset, ids[1], "pop-2").unwrap();
    delete_effect(&mut store, &asset, ids[2]).unwrap();
    let effects = now(&store, &asset);
    assert_eq!(effects.len(), 2);
    assert!(!effects[0].enabled);
    assert_eq!(effects[1].sound, "pop-2");
    assert!(effects[1].enabled);
    // Each change is its own command.
    store.undo().unwrap();
    assert_eq!(now(&store, &asset).len(), 3);
}

#[test]
fn words_are_marked_changed_and_cleared() {
    let (mut store, asset) = project_with_words("marks");
    let word = store.words(asset.id).unwrap()[2].id.0;
    mark_word(&mut store, &asset, word, Some(EmphasisLevel::Highlight)).unwrap();
    mark_word(&mut store, &asset, word, Some(EmphasisLevel::Impact)).unwrap();
    let operations = store.operations(Some(asset.id)).unwrap();
    assert_eq!(marks(&operations).unwrap(), [(word, EmphasisLevel::Impact)]);
    mark_word(&mut store, &asset, word, None).unwrap();
    assert!(marks(&store.operations(Some(asset.id)).unwrap())
        .unwrap()
        .is_empty());
    assert!(mark_word(&mut store, &asset, 999, Some(EmphasisLevel::Highlight)).is_err());
}

/// A mark that cannot be read is an error, not a mark lost in silence.
#[test]
fn an_unreadable_mark_is_an_error() {
    let (mut store, asset) = project_with_words("marca-corrompida");
    let words = store.words(asset.id).unwrap();
    mark_word(
        &mut store,
        &asset,
        words[2].id.0,
        Some(EmphasisLevel::Highlight),
    )
    .unwrap();
    let before = store
        .operations(Some(asset.id))
        .unwrap()
        .into_iter()
        .find(|op| op.kind == OpKind::Emphasis)
        .unwrap();
    let mut after = before.clone();
    after.params = serde_json::json!({ "level": "loud" });
    store
        .apply("test.corrupt", vec![Change::Update { before, after }])
        .unwrap();
    let error = marks(&store.operations(Some(asset.id)).unwrap()).unwrap_err();
    assert!(error.to_string().contains("mark"), "{error}");
}
