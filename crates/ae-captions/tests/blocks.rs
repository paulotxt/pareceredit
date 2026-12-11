//! S4-A3: changing the cuts updates the subtitle blocks, and the blocks the
//! user edited (pinned) do not change. On a real project file.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use ae_captions::{
    captions, derive, disable, set_blocks, set_template, unpin, BlockEdit, Captions, CaptionsError,
};
use ae_core::media::{AudioStream, MediaFlags, MediaInfo};
use ae_core::ops::{OpKind, Operation};
use ae_core::project::MediaAsset;
use ae_core::time::Micros;
use ae_core::words::{Word, WordId};
use ae_cuts::{adopt_transcript, delete_words, suggest_speech_cuts, words_from};
use ae_store::{Change, NewAsset, ProjectStore, TranscriptInfo};
use ae_subtitles::{builtin_template, Rgba};

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("captions")
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("legendas.autoedit")
}

fn ms(value: i64) -> Micros {
    Micros::from_millis(value)
}

/// Three sentences, one block each with the traditional templates.
const HEARD: [(&str, i64, i64); 19] = [
    ("Hoje", 1_000, 1_300),
    ("vamos", 1_300, 1_700),
    ("falar", 1_700, 2_100),
    ("sobre", 2_100, 2_600),
    ("edição", 2_600, 3_200),
    ("de", 3_200, 3_350),
    ("vídeo.", 3_350, 4_000),
    ("Primeiro", 5_000, 5_500),
    ("você", 5_500, 5_800),
    ("grava", 5_800, 6_300),
    ("tudo", 6_300, 6_700),
    ("com", 6_700, 6_900),
    ("calma.", 6_900, 7_600),
    ("Depois", 9_000, 9_400),
    ("corta", 9_400, 9_800),
    ("as", 9_800, 9_900),
    ("pausas", 9_900, 10_400),
    ("mais", 10_400, 10_700),
    ("longas.", 10_700, 11_400),
];

fn project(test: &str) -> (ProjectStore, MediaAsset, Vec<Word>) {
    let mut store = ProjectStore::create(&scratch(test), "Legendas", "test").unwrap();
    let info = MediaInfo {
        container: "mp4".into(),
        duration: ms(15_000),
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
    adopt_transcript(&mut store, &asset, info, words, &[]).unwrap();
    let words = store.words(asset.id).unwrap();
    (store, asset, words)
}

fn now(store: &ProjectStore, asset: &MediaAsset) -> Captions {
    captions(store, asset).unwrap().expect("subtitles are on")
}

fn texts(captions: &Captions) -> Vec<String> {
    captions
        .blocks
        .iter()
        .map(|block| block.caption.text())
        .collect()
}

fn id(words: &[Word], text: &str) -> i64 {
    words.iter().find(|word| word.text == text).unwrap().id.0
}

fn ids(words: &[Word], texts: &[&str]) -> Vec<i64> {
    texts.iter().map(|text| id(words, text)).collect()
}

#[test]
fn subtitles_are_off_until_a_template_is_chosen() {
    let (mut store, asset, _) = project("off");
    assert!(captions(&store, &asset).unwrap().is_none());
    set_template(&mut store, &asset, builtin_template("minimalista").unwrap()).unwrap();
    let on = now(&store, &asset);
    assert_eq!(
        texts(&on),
        [
            "Hoje vamos falar sobre edição de vídeo.",
            "Primeiro você grava tudo com calma.",
            "Depois corta as pausas mais longas."
        ]
    );
    // Choosing another template changes the one operation, not a second one.
    set_template(
        &mut store,
        &asset,
        builtin_template("social-media").unwrap(),
    )
    .unwrap();
    let styles = store
        .operations(Some(asset.id))
        .unwrap()
        .into_iter()
        .filter(|op| op.kind == OpKind::CaptionStyle)
        .count();
    assert_eq!(styles, 1);
    assert_eq!(now(&store, &asset).template.id, "social-media");
    disable(&mut store, &asset).unwrap();
    assert!(captions(&store, &asset).unwrap().is_none());
}

#[test]
fn cuts_update_the_blocks_and_pinned_blocks_keep_their_words_lines_and_style() {
    let (mut store, asset, words) = project("s4-a3");
    set_template(&mut store, &asset, builtin_template("minimalista").unwrap()).unwrap();

    // The user edits the second block: two lines and a red colour.
    let mut red = builtin_template("minimalista").unwrap().style;
    red.color = Rgba(255, 0, 0, 255);
    let top = ids(&words, &["Primeiro", "você", "grava"]);
    let bottom = ids(&words, &["tudo", "com", "calma."]);
    set_blocks(
        &mut store,
        &asset,
        vec![BlockEdit {
            lines: vec![top.clone(), bottom.clone()],
            style: Some(red.clone()),
            hidden: false,
        }],
    )
    .unwrap();
    let pinned = now(&store, &asset);
    let pinned_block = pinned.blocks[1].clone();
    assert!(pinned_block.pinned.is_some());
    assert_eq!(pinned_block.lines, [top.clone(), bottom.clone()]);
    assert_eq!(pinned_block.caption.style.as_ref(), Some(&red));

    // A cut in the middle of the first block: the picture jumps there, so
    // that sentence becomes two blocks without the word, and everything
    // after it moves earlier by the length of the cut.
    delete_words(&mut store, &asset, &[WordId(id(&words, "sobre"))]).unwrap();
    let cut = now(&store, &asset);
    assert_eq!(
        texts(&cut),
        [
            "Hoje vamos falar",
            "edição de vídeo.",
            "Primeiro você grava\ntudo com calma.",
            "Depois corta as pausas mais longas."
        ]
    );
    let removed = ms(2_600).0 - ms(2_100).0;
    let after = &cut.blocks[2];
    assert_eq!(after.pinned, pinned_block.pinned);
    assert_eq!(after.lines, pinned_block.lines);
    assert_eq!(after.caption.style, pinned_block.caption.style);
    assert_eq!(
        after.caption.start_us,
        pinned_block.caption.start_us - removed
    );
    assert_eq!(
        cut.blocks[3].caption.start_us,
        pinned.blocks[2].caption.start_us - removed
    );

    // A cut through the pinned block removes only the word it cuts.
    delete_words(&mut store, &asset, &[WordId(id(&words, "grava"))]).unwrap();
    let through = now(&store, &asset);
    assert_eq!(
        through.blocks[2].caption.text(),
        "Primeiro você\ntudo com calma."
    );
    assert_eq!(through.blocks[2].pinned, pinned_block.pinned);
    assert_eq!(through.blocks[2].caption.style.as_ref(), Some(&red));

    // Undoing both cuts gives back exactly the earlier blocks.
    store.undo().unwrap();
    store.undo().unwrap();
    assert_eq!(now(&store, &asset), pinned);
}

#[test]
fn a_pinned_block_with_every_word_cut_hides_and_comes_back_on_undo() {
    let (mut store, asset, words) = project("hidden");
    set_template(&mut store, &asset, builtin_template("podcast").unwrap()).unwrap();
    let last = ids(
        &words,
        &["Depois", "corta", "as", "pausas", "mais", "longas."],
    );
    set_blocks(
        &mut store,
        &asset,
        vec![BlockEdit {
            lines: vec![last.clone()],
            style: None,
            hidden: false,
        }],
    )
    .unwrap();
    let before = now(&store, &asset);
    let all: Vec<WordId> = last.iter().map(|&id| WordId(id)).collect();
    delete_words(&mut store, &asset, &all).unwrap();
    let hidden = now(&store, &asset);
    assert_eq!(hidden.blocks.len(), 2);
    // The edit is still in the project.
    assert!(store
        .operations(Some(asset.id))
        .unwrap()
        .iter()
        .any(|op| op.kind == OpKind::CaptionBlock));
    store.undo().unwrap();
    assert_eq!(now(&store, &asset), before);
}

#[test]
fn splitting_a_block_is_one_command_and_unpinning_gives_it_back() {
    let (mut store, asset, words) = project("split");
    set_template(&mut store, &asset, builtin_template("minimalista").unwrap()).unwrap();
    let derived = now(&store, &asset);
    set_blocks(
        &mut store,
        &asset,
        vec![
            BlockEdit {
                lines: vec![ids(&words, &["Hoje", "vamos", "falar"])],
                style: None,
                hidden: false,
            },
            BlockEdit {
                lines: vec![ids(&words, &["sobre", "edição", "de", "vídeo."])],
                style: None,
                hidden: false,
            },
        ],
    )
    .unwrap();
    let split = now(&store, &asset);
    assert_eq!(
        texts(&split)[..2],
        ["Hoje vamos falar", "sobre edição de vídeo."]
    );
    // Blocks never overlap.
    for pair in split.blocks.windows(2) {
        assert!(pair[0].caption.end_us <= pair[1].caption.start_us);
    }
    // Merging them back replaces both edited blocks in one command.
    set_blocks(
        &mut store,
        &asset,
        vec![BlockEdit {
            lines: vec![ids(
                &words,
                &["Hoje", "vamos", "falar", "sobre", "edição", "de", "vídeo."],
            )],
            style: None,
            hidden: false,
        }],
    )
    .unwrap();
    let merged = now(&store, &asset);
    assert_eq!(
        merged.blocks.iter().filter(|b| b.pinned.is_some()).count(),
        1
    );
    store.undo().unwrap();
    assert_eq!(now(&store, &asset), split);
    store.redo().unwrap();
    let op = merged.blocks[0].pinned.unwrap();
    unpin(&mut store, &asset, op).unwrap();
    assert_eq!(now(&store, &asset).blocks, derived.blocks);
}

/// Delete on the timeline (ADR 0019, item 16): the block stays, with its
/// words, but nothing draws it; undo brings it back.
#[test]
fn a_hidden_block_is_listed_but_not_drawn_and_undo_shows_it_again() {
    let (mut store, asset, words) = project("oculto");
    set_template(&mut store, &asset, builtin_template("minimalista").unwrap()).unwrap();
    let second = ids(
        &words,
        &["Primeiro", "você", "grava", "tudo", "com", "calma."],
    );
    set_blocks(
        &mut store,
        &asset,
        vec![BlockEdit {
            lines: vec![second.clone()],
            style: None,
            hidden: true,
        }],
    )
    .unwrap();
    let hidden = now(&store, &asset);
    assert_eq!(hidden.blocks.len(), 3);
    assert!(hidden.blocks[1].hidden && hidden.blocks[1].pinned.is_some());
    assert_eq!(hidden.blocks[1].lines, [second]);
    let scene = hidden.scene();
    assert_eq!(scene.captions.len(), 2);
    assert!(scene.captions.iter().all(|caption| !caption
        .lines
        .iter()
        .flatten()
        .any(|word| word.text == "Primeiro")));
    store.undo().unwrap();
    let back = now(&store, &asset);
    assert!(back.blocks.iter().all(|block| !block.hidden));
    assert_eq!(back.scene().captions.len(), 3);
}

#[test]
fn edits_are_checked() {
    let (mut store, asset, words) = project("checks");
    let one = id(&words, "Hoje");
    assert!(matches!(
        set_blocks(
            &mut store,
            &asset,
            vec![BlockEdit {
                lines: vec![vec![999]],
                style: None,
                hidden: false,
            }]
        ),
        Err(CaptionsError::UnknownWord(999))
    ));
    assert!(matches!(
        set_blocks(
            &mut store,
            &asset,
            vec![
                BlockEdit {
                    lines: vec![vec![one]],
                    style: None,
                    hidden: false,
                },
                BlockEdit {
                    lines: vec![vec![one]],
                    style: None,
                    hidden: false,
                }
            ]
        ),
        Err(CaptionsError::SharedWord(_))
    ));
    assert!(matches!(
        set_blocks(
            &mut store,
            &asset,
            vec![BlockEdit {
                lines: vec![vec![]],
                style: None,
                hidden: false,
            }]
        ),
        Err(CaptionsError::EmptyBlock)
    ));
    let mut bad = builtin_template("minimalista").unwrap();
    bad.style.font_size = 3.0;
    assert!(matches!(
        set_template(&mut store, &asset, bad),
        Err(CaptionsError::Template(_))
    ));
}

#[test]
fn a_stored_template_that_cannot_be_read_is_an_error_not_a_default() {
    let (mut store, asset, _) = project("broken");
    set_template(&mut store, &asset, builtin_template("minimalista").unwrap()).unwrap();
    let before: Operation = store
        .operations(Some(asset.id))
        .unwrap()
        .into_iter()
        .find(|op| op.kind == OpKind::CaptionStyle)
        .unwrap();
    let mut after = before.clone();
    after.params["template"]["version"] = serde_json::json!(99);
    store
        .apply("test.break", vec![Change::Update { before, after }])
        .unwrap();
    assert!(matches!(
        captions(&store, &asset),
        Err(CaptionsError::Template(_))
    ));
}

#[test]
fn suggesting_cuts_again_leaves_the_subtitles_alone() {
    let (mut store, asset, words) = project("reprocess");
    set_template(&mut store, &asset, builtin_template("minimalista").unwrap()).unwrap();
    set_blocks(
        &mut store,
        &asset,
        vec![BlockEdit {
            lines: vec![ids(&words, &["Hoje", "vamos"])],
            style: None,
            hidden: false,
        }],
    )
    .unwrap();
    let caption_ops = |store: &ProjectStore| -> Vec<Operation> {
        store
            .operations(Some(asset.id))
            .unwrap()
            .into_iter()
            .filter(|op| matches!(op.kind, OpKind::CaptionStyle | OpKind::CaptionBlock))
            .collect()
    };
    let before = caption_ops(&store);
    suggest_speech_cuts(&mut store, &asset, &[]).unwrap();
    assert_eq!(caption_ops(&store), before);
    // The cut commands do not know caption operations.
    let style = before[0].id;
    assert!(ae_cuts::set_state(&mut store, style, ae_core::ops::OpState::Rejected).is_err());
}

#[test]
fn derivation_is_pure_and_matches_the_store() {
    let (mut store, asset, words) = project("pure");
    set_template(&mut store, &asset, builtin_template("highlight").unwrap()).unwrap();
    let operations = store.operations(Some(asset.id)).unwrap();
    let pure = derive(&words, &operations, asset.probe.duration)
        .unwrap()
        .unwrap();
    assert_eq!(pure, now(&store, &asset));
    // Dynamic template: short blocks of at most four words.
    assert!(pure.blocks.iter().all(|b| b.caption.words().count() <= 4));
}
