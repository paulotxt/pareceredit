//! Editing by the text on a real project file (docs/ESPECIFICACAO.md section
//! 9.3): the transcript entering the project, words deleted and restored,
//! corrected and replaced. Criterion S3-A3, first half: deleting words makes
//! exactly the cuts of those words.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use ae_core::media::{AudioStream, MediaFlags, MediaInfo};
use ae_core::ops::{OpKind, OpState, Operation, Origin, SourceRange};
use ae_core::project::MediaAsset;
use ae_core::time::Micros;
use ae_core::words::{Word, WordId};
use ae_cuts::{
    adopt_transcript, correct_word, delete_words, remaining_text, removed_words, replace_text,
    restore_words, set_state, words_from, CutsError, FILLERS_MODULE, TAKES_MODULE,
};
use ae_store::{NewAsset, ProjectStore, TranscriptInfo};

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("cuts-text")
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("texto.autoedit")
}

fn ms(value: i64) -> Micros {
    Micros::from_millis(value)
}

fn range(start: i64, end: i64) -> SourceRange {
    SourceRange::new(ms(start), ms(end))
}

/// A project with one asset of 20 s.
fn project(test: &str) -> (ProjectStore, MediaAsset) {
    let store = ProjectStore::create(&scratch(test), "Texto", "test").unwrap();
    let info = MediaInfo {
        container: "mp4".into(),
        duration: ms(20_000),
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
            original_path: "C:\\vídeos\\fala.mp4",
            fast_hash: "hash",
            probe: &info,
            flags: MediaFlags::default(),
        })
        .unwrap();
    (store, asset)
}

/// "Olá, pessoal." / "É," / "Hoje vamos falar..." / "Hoje vamos falar de vídeo." / "Tchau."
const HEARD: [(&str, i64, i64); 13] = [
    ("Olá,", 1_000, 1_400),
    ("pessoal.", 1_400, 2_000),
    ("É,", 2_400, 2_600),
    ("Hoje", 3_000, 3_300),
    ("vamos", 3_300, 3_600),
    ("falar...", 3_600, 4_000),
    ("Hoje", 5_000, 5_300),
    ("vamos", 5_300, 5_600),
    ("falar", 5_600, 5_900),
    ("de", 5_900, 6_000),
    ("vídeo.", 6_000, 6_500),
    ("Tchau,", 8_000, 8_400),
    ("vídeo!", 8_400, 8_900),
];

fn speech() -> Vec<SourceRange> {
    vec![
        range(1_000, 2_000),
        range(2_400, 2_600),
        range(3_000, 4_000),
        range(5_000, 6_500),
        range(8_000, 8_900),
    ]
}

fn transcribed(test: &str) -> (ProjectStore, MediaAsset, Vec<Word>) {
    let (mut store, asset) = project(test);
    let words = words_from(
        &asset,
        HEARD
            .iter()
            .map(|&(text, start, end)| (text.to_owned(), ms(start), ms(end), 0.9)),
    );
    let info = TranscriptInfo {
        model: "small-q5_1".into(),
        language: "pt".into(),
        cache_key: "chave".into(),
    };
    adopt_transcript(&mut store, &asset, info, words, &speech()).unwrap();
    let stored = store.words(asset.id).unwrap();
    (store, asset, stored)
}

fn cuts(store: &ProjectStore, asset: &MediaAsset) -> Vec<Operation> {
    store
        .operations(Some(asset.id))
        .unwrap()
        .into_iter()
        .filter(|operation| operation.kind == OpKind::Cut)
        .collect()
}

fn module(operation: &Operation) -> Option<&str> {
    match &operation.origin {
        Origin::Auto { module, .. } => Some(module.as_str()),
        Origin::Manual => None,
    }
}

fn ids(words: &[Word], positions: &[usize]) -> Vec<WordId> {
    positions.iter().map(|&index| words[index].id).collect()
}

#[test]
fn a_transcript_enters_with_its_fillers_and_takes_as_one_step() {
    let (mut store, asset, words) = transcribed("adopt");
    assert_eq!(words.len(), HEARD.len());
    assert_eq!(
        words.iter().map(|word| word.id.0).collect::<Vec<_>>(),
        (1..=13).collect::<Vec<_>>()
    );
    // "É," alone between pauses is a filler; the verb would not be.
    assert!(words[2].is_filler);
    assert_eq!(words.iter().filter(|word| word.is_filler).count(), 1);

    let suggested = cuts(&store, &asset);
    let filler = suggested
        .iter()
        .find(|operation| module(operation) == Some(FILLERS_MODULE))
        .unwrap();
    assert_eq!(filler.range, range(2_400, 3_000));
    assert_eq!(filler.state, OpState::Suggested);
    let take = suggested
        .iter()
        .find(|operation| module(operation) == Some(TAKES_MODULE))
        .unwrap();
    // The broken take, up to the one said again.
    assert_eq!(take.range, range(3_000, 5_000));
    assert_eq!(suggested.len(), 2);
    // Nothing is removed until a suggestion is accepted.
    assert!(removed_words(&words, &suggested)
        .iter()
        .all(|removed| !removed));

    // One undo takes the transcript and its suggestions away.
    store.undo().unwrap();
    assert!(store.words(asset.id).unwrap().is_empty());
    assert!(store.transcript_info(asset.id).unwrap().is_none());
    assert!(cuts(&store, &asset).is_empty());
}

#[test]
fn deleting_words_cuts_exactly_them() {
    let (mut store, asset, words) = transcribed("delete");
    let before = cuts(&store, &asset);
    // "vamos falar" inside a phrase, and the whole phrase "Tchau, vídeo!".
    delete_words(&mut store, &asset, &ids(&words, &[7, 8, 11, 12])).unwrap();
    let added: Vec<Operation> = cuts(&store, &asset)
        .into_iter()
        .filter(|operation| !before.contains(operation))
        .collect();
    assert_eq!(added.len(), 2);
    for cut in &added {
        assert_eq!(cut.origin, Origin::Manual);
        assert!(cut.pinned);
        assert_eq!(cut.state, OpState::Accepted);
    }
    // Inside a phrase: from the first word to the end of the last.
    assert_eq!(added[0].range, range(5_300, 5_900));
    // A phrase of its own, after a pause: it runs to the next sound, here the
    // end of the media, so no second pause is left.
    assert_eq!(added[1].range, range(8_000, 20_000));

    let now = store.operations(Some(asset.id)).unwrap();
    let removed = removed_words(&words, &now);
    let gone: Vec<usize> = (0..words.len()).filter(|&index| removed[index]).collect();
    assert_eq!(gone, [7, 8, 11, 12]);
    assert_eq!(
        remaining_text(&words, &now),
        "Olá, pessoal. É, Hoje vamos falar... Hoje de vídeo."
    );

    // Deleting them again makes no second cut.
    let again = delete_words(&mut store, &asset, &ids(&words, &[7, 8])).unwrap();
    assert!(again.changes.is_empty());
    // A word that is not in the transcript is refused.
    assert!(matches!(
        delete_words(&mut store, &asset, &[WordId(999)]),
        Err(CutsError::UnknownWord)
    ));
}

#[test]
fn restoring_words_shrinks_or_removes_the_cut_and_refuses_suggestions_over_them() {
    let (mut store, asset, words) = transcribed("restore");
    delete_words(&mut store, &asset, &ids(&words, &[6, 7, 8])).unwrap();
    // Bring back the middle word: the cut splits around it.
    restore_words(&mut store, &asset, &ids(&words, &[7])).unwrap();
    let text_cuts: Vec<SourceRange> = cuts(&store, &asset)
        .iter()
        .filter(|operation| operation.origin == Origin::Manual)
        .map(|operation| operation.range)
        .collect();
    assert_eq!(text_cuts, [range(5_000, 5_300), range(5_600, 5_900)]);
    // Bring back the rest: no cut of the text is left.
    restore_words(&mut store, &asset, &ids(&words, &[6, 8])).unwrap();
    assert!(cuts(&store, &asset)
        .iter()
        .all(|operation| operation.origin != Origin::Manual));

    // A filler accepted, and the word brought back: the suggestion is refused.
    let filler = cuts(&store, &asset)
        .into_iter()
        .find(|operation| module(operation) == Some(FILLERS_MODULE))
        .unwrap();
    set_state(&mut store, filler.id, OpState::Accepted).unwrap();
    assert!(removed_words(&words, &store.operations(Some(asset.id)).unwrap())[2]);
    restore_words(&mut store, &asset, &ids(&words, &[2])).unwrap();
    let after = store
        .operations(Some(asset.id))
        .unwrap()
        .into_iter()
        .find(|operation| operation.id == filler.id)
        .unwrap();
    assert_eq!(after.state, OpState::Rejected);
    assert!(!removed_words(&words, &store.operations(Some(asset.id)).unwrap())[2]);
}

#[test]
fn correcting_and_replacing_change_the_text_and_never_a_cut() {
    let (mut store, asset, words) = transcribed("correct");
    delete_words(&mut store, &asset, &ids(&words, &[9])).unwrap();
    let cuts_before = cuts(&store, &asset);

    correct_word(&mut store, &asset, words[0].id, "Oi,").unwrap();
    let corrected = store.words(asset.id).unwrap().remove(0);
    assert_eq!(corrected.text, "Oi,");
    assert_eq!(corrected.heard, "Olá,");
    assert_eq!(corrected.confidence, 1.0);
    assert_eq!(
        (corrected.start, corrected.end),
        (words[0].start, words[0].end)
    );

    // Every "vídeo", whatever the case and the punctuation around it.
    let (_, replaced) = replace_text(&mut store, &asset, "VÍDEO", "filme").unwrap();
    assert_eq!(replaced, 2);
    let texts: Vec<String> = store
        .words(asset.id)
        .unwrap()
        .into_iter()
        .map(|word| word.text)
        .collect();
    assert_eq!(texts[10], "filme.");
    assert_eq!(texts[12], "filme!");
    assert_eq!(cuts(&store, &asset), cuts_before);
    // The replacement is one step back.
    store.undo().unwrap();
    assert_eq!(store.words(asset.id).unwrap()[10].text, "vídeo.");
    assert_eq!(store.words(asset.id).unwrap()[12].text, "vídeo!");

    // Confirming a word is correcting it with the same text.
    let confirmed = correct_word(&mut store, &asset, words[3].id, "Hoje").unwrap();
    assert_eq!(confirmed.changes.len(), 1);
    assert_eq!(store.words(asset.id).unwrap()[3].confidence, 1.0);
    // Confirmed already: nothing to do.
    assert!(correct_word(&mut store, &asset, words[3].id, "Hoje")
        .unwrap()
        .changes
        .is_empty());

    assert!(matches!(
        correct_word(&mut store, &asset, words[0].id, "duas palavras"),
        Err(CutsError::InvalidText)
    ));
    assert!(matches!(
        correct_word(&mut store, &asset, words[0].id, "  "),
        Err(CutsError::InvalidText)
    ));
    assert!(matches!(
        correct_word(&mut store, &asset, WordId(999), "x"),
        Err(CutsError::UnknownWord)
    ));
    assert!(matches!(
        replace_text(&mut store, &asset, "duas palavras", "x"),
        Err(CutsError::InvalidText)
    ));
}
