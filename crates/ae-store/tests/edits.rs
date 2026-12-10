//! Operations, undo and redo, and analysis records in the project file.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use ae_core::analysis::{AnalysisKind, AnalysisRecord, AnalysisStatus};
use ae_core::media::{MediaFlags, MediaInfo};
use ae_core::ops::{Anchor, OpId, OpKind, OpState, Operation, Origin, SourceRange};
use ae_core::project::AssetId;
use ae_core::time::Micros;
use ae_core::words::{Word, WordId};
use ae_store::{Change, NewAsset, ProjectStore, StoreError, TranscriptInfo, TranscriptRecord};
use proptest::prelude::*;
use proptest::test_runner::{Config, TestRunner};

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("edits")
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("ação e edições.autoedit")
}

fn remove(path: &Path) {
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

/// A project with one asset, which the operations refer to.
fn project(test: &str) -> (PathBuf, ProjectStore, AssetId) {
    let path = scratch(test);
    let store = ProjectStore::create(&path, "Edições", "0.1.0").unwrap();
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
    (path, store, asset.id)
}

fn cut(asset: AssetId, start: i64, end: i64) -> Operation {
    Operation {
        id: OpId(0),
        kind: OpKind::Cut,
        anchor: Anchor::Source {
            asset_id: asset,
            at: Micros(start),
        },
        range: SourceRange::new(Micros(start), Micros(end)),
        params: serde_json::json!({ "reason": "silence" }),
        origin: Origin::Auto {
            run_id: 1,
            module: "cuts".into(),
        },
        state: OpState::Suggested,
        pinned: false,
        confidence: Some(0.75),
        revision: 0,
    }
}

/// Everything the project stores about its operations, as text.
fn dump(store: &ProjectStore) -> String {
    serde_json::to_string(&store.operations(None).unwrap()).unwrap()
}

/// The rows of the operations table exactly as SQLite holds them, read
/// through a connection of its own: every column of every row, byte for byte.
fn raw_rows(path: &Path) -> String {
    let conn = rusqlite::Connection::open(path).unwrap();
    let mut statement = conn
        .prepare(
            "SELECT quote(id) || '|' || quote(asset_id) || '|' || quote(kind) || '|' ||
                    quote(anchor) || '|' || quote(start_us) || '|' || quote(end_us) || '|' ||
                    quote(params) || '|' || quote(origin) || '|' || quote(state) || '|' ||
                    quote(pinned) || '|' || quote(confidence) || '|' || quote(revision)
             FROM operation ORDER BY id",
        )
        .unwrap();
    let rows: Vec<String> = statement
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    rows.join("\n")
}

#[test]
fn a_command_assigns_ids_and_revisions() {
    let (path, mut store, asset) = project("ids");
    assert_eq!(store.revision().unwrap(), 0);
    let applied = store
        .apply(
            "cuts.suggest",
            vec![
                Change::Insert {
                    op: cut(asset, 5_000_000, 6_000_000),
                },
                Change::Insert {
                    op: cut(asset, 1_000_000, 2_000_000),
                },
            ],
        )
        .unwrap();
    assert_eq!(applied.revision, 1);
    let ops = store.operations(Some(asset)).unwrap();
    // Ordered by start time; ids in insertion order; both carry the revision.
    assert_eq!(
        ops.iter()
            .map(|op| (op.id.0, op.range.start.0, op.revision))
            .collect::<Vec<_>>(),
        [(2, 1_000_000, 1), (1, 5_000_000, 1)]
    );
    assert_eq!(ops[0].confidence, Some(0.75));
    assert!(store.operations(Some(AssetId(99))).unwrap().is_empty());

    // An empty command stores nothing.
    assert_eq!(store.apply("noop", Vec::new()).unwrap().revision, 1);
    assert_eq!(
        store.undo_state().unwrap().undo.unwrap().kind,
        "cuts.suggest"
    );
    remove(&path);
}

#[test]
fn a_stale_edit_is_refused_and_changes_nothing() {
    let (path, mut store, asset) = project("conflict");
    store
        .apply(
            "cuts.suggest",
            vec![Change::Insert {
                op: cut(asset, 1_000_000, 2_000_000),
            }],
        )
        .unwrap();
    let seen = store.operations(None).unwrap().remove(0);
    let accepted = Operation {
        state: OpState::Accepted,
        ..seen.clone()
    };
    store
        .apply(
            "cuts.accept",
            vec![Change::Update {
                before: seen.clone(),
                after: accepted,
            }],
        )
        .unwrap();
    let before = dump(&store);

    // Prepared from the view before the acceptance: must not overwrite it.
    let stale = store.apply(
        "cuts.reject",
        vec![
            Change::Insert {
                op: cut(asset, 8_000_000, 9_000_000),
            },
            Change::Update {
                before: seen.clone(),
                after: Operation {
                    state: OpState::Rejected,
                    ..seen
                },
            },
        ],
    );
    assert!(matches!(stale, Err(StoreError::Conflict(_))), "{stale:?}");
    // Not even the insert that came first in the same command.
    assert_eq!(dump(&store), before);
    assert_eq!(store.revision().unwrap(), 2);
    remove(&path);
}

#[test]
fn the_undo_stack_survives_closing_the_project() {
    let (path, mut store, asset) = project("restart");
    for (kind, start) in [
        ("first", 1_000_000),
        ("second", 3_000_000),
        ("third", 5_000_000),
    ] {
        store
            .apply(
                kind,
                vec![Change::Insert {
                    op: cut(asset, start, start + 500_000),
                }],
            )
            .unwrap();
    }
    let full = dump(&store);
    assert_eq!(store.undo().unwrap().unwrap().kind, "third");
    assert_eq!(store.undo().unwrap().unwrap().kind, "second");
    let one_left = dump(&store);
    drop(store);

    let mut store = ProjectStore::open(&path).unwrap();
    assert_eq!(dump(&store), one_left);
    let state = store.undo_state().unwrap();
    assert_eq!(state.undo.unwrap().kind, "first");
    assert_eq!(state.redo.unwrap().kind, "second");
    assert_eq!(store.redo().unwrap().unwrap().kind, "second");
    assert_eq!(store.redo().unwrap().unwrap().kind, "third");
    assert_eq!(store.redo().unwrap(), None);
    assert_eq!(dump(&store), full);

    // A new command after an undo discards what could be redone.
    store.undo().unwrap();
    store
        .apply(
            "fourth",
            vec![Change::Insert {
                op: cut(asset, 9_000_000, 9_500_000),
            }],
        )
        .unwrap();
    assert_eq!(store.undo_state().unwrap().redo, None);
    assert_eq!(store.undo().unwrap().unwrap().kind, "fourth");
    assert_eq!(store.undo().unwrap().unwrap().kind, "second");
    assert_eq!(store.undo().unwrap().unwrap().kind, "first");
    assert_eq!(store.undo().unwrap(), None);
    assert_eq!(dump(&store), "[]");
    remove(&path);
}

#[test]
fn the_history_lists_the_commands_newest_first() {
    let (path, mut store, asset) = project("history");
    assert!(store.history(10).unwrap().is_empty());
    let started = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    for (kind, start) in [
        ("first", 1_000_000),
        ("second", 3_000_000),
        ("third", 5_000_000),
    ] {
        store
            .apply(
                kind,
                vec![Change::Insert {
                    op: cut(asset, start, start + 500_000),
                }],
            )
            .unwrap();
    }
    store.undo().unwrap();

    let listed = |store: &ProjectStore, limit: usize| -> Vec<(String, bool)> {
        store
            .history(limit)
            .unwrap()
            .into_iter()
            .map(|entry| (entry.command.kind, entry.undone))
            .collect()
    };
    let name = |kind: &str, undone: bool| (kind.to_owned(), undone);
    assert_eq!(
        listed(&store, 10),
        [
            name("third", true),
            name("second", false),
            name("first", false)
        ]
    );
    // Only the newest ones when there are more than asked for.
    assert_eq!(listed(&store, 1), [name("third", true)]);
    assert!(listed(&store, 0).is_empty());
    let entries = store.history(10).unwrap();
    assert!(entries
        .iter()
        .all(|entry| entry.created_at_ms >= started && entry.created_at_ms < started + 60_000));
    assert_eq!(
        entries
            .iter()
            .map(|entry| entry.command.revision)
            .collect::<Vec<_>>(),
        [3, 2, 1]
    );

    // A new command takes the place of what had been undone.
    store
        .apply(
            "fourth",
            vec![Change::Insert {
                op: cut(asset, 9_000_000, 9_500_000),
            }],
        )
        .unwrap();
    assert_eq!(
        listed(&store, 10),
        [
            name("fourth", false),
            name("second", false),
            name("first", false)
        ]
    );
    remove(&path);
}

#[test]
fn analysis_records_are_replaced_by_kind() {
    let (path, store, asset) = project("analysis");
    let record = |kind, algo_version, status| AnalysisRecord {
        asset_id: asset,
        kind,
        algo_version,
        params_hash: "p".into(),
        cache_key: format!("key-{algo_version}"),
        status,
    };
    store
        .set_analysis(&record(AnalysisKind::Vad, 1, AnalysisStatus::Failed))
        .unwrap();
    store
        .set_analysis(&record(AnalysisKind::Waveform, 1, AnalysisStatus::Done))
        .unwrap();
    store
        .set_analysis(&record(AnalysisKind::Vad, 2, AnalysisStatus::Done))
        .unwrap();
    assert_eq!(
        store.analyses(asset).unwrap(),
        [
            record(AnalysisKind::Vad, 2, AnalysisStatus::Done),
            record(AnalysisKind::Waveform, 1, AnalysisStatus::Done),
        ]
    );
    remove(&path);
}

/// One user action, chosen at random. `pick` selects among the operations
/// that exist when the action runs.
#[derive(Debug, Clone)]
enum Step {
    Suggest { starts: Vec<i64> },
    SetState { pick: usize, state: OpState },
    MoveEdge { pick: usize, shift: i64 },
    Delete { pick: usize },
    AcceptAll,
}

fn any_step() -> impl Strategy<Value = Step> {
    let state = prop_oneof![
        Just(OpState::Suggested),
        Just(OpState::Accepted),
        Just(OpState::Rejected)
    ];
    prop_oneof![
        proptest::collection::vec(0i64..50_000_000, 1..4)
            .prop_map(|starts| Step::Suggest { starts }),
        (any::<usize>(), state).prop_map(|(pick, state)| Step::SetState { pick, state }),
        (any::<usize>(), -400_000i64..400_000)
            .prop_map(|(pick, shift)| Step::MoveEdge { pick, shift }),
        any::<usize>().prop_map(|pick| Step::Delete { pick }),
        Just(Step::AcceptAll),
    ]
}

/// Turns a step into the changes of one command, given the current operations.
fn changes(step: &Step, asset: AssetId, ops: &[Operation]) -> Vec<Change> {
    let chosen = |pick: usize| (!ops.is_empty()).then(|| ops[pick % ops.len()].clone());
    match step {
        Step::Suggest { starts } => starts
            .iter()
            .map(|&start| Change::Insert {
                op: cut(asset, start, start + 700_000),
            })
            .collect(),
        Step::SetState { pick, state } => chosen(*pick)
            .filter(|op| op.state != *state)
            .map(|before| Change::Update {
                after: Operation {
                    state: *state,
                    ..before.clone()
                },
                before,
            })
            .into_iter()
            .collect(),
        Step::MoveEdge { pick, shift } => chosen(*pick)
            .filter(|_| *shift != 0)
            .map(|before| Change::Update {
                after: Operation {
                    range: SourceRange::new(before.range.start, before.range.end + Micros(*shift)),
                    origin: Origin::Manual,
                    pinned: true,
                    ..before.clone()
                },
                before,
            })
            .into_iter()
            .collect(),
        Step::Delete { pick } => chosen(*pick)
            .map(|op| Change::Delete { op })
            .into_iter()
            .collect(),
        Step::AcceptAll => ops
            .iter()
            .filter(|op| op.state == OpState::Suggested)
            .map(|before| Change::Update {
                after: Operation {
                    state: OpState::Accepted,
                    ..before.clone()
                },
                before: before.clone(),
            })
            .collect(),
    }
}

/// A project that already has two edits, as one command named `seed`.
fn seeded(test: &str) -> (PathBuf, ProjectStore, AssetId) {
    let (path, mut store, asset) = project(test);
    store
        .apply(
            "seed",
            vec![
                Change::Insert {
                    op: cut(asset, 2_000_000, 2_600_000),
                },
                Change::Insert {
                    op: cut(asset, 7_000_000, 7_900_000),
                },
            ],
        )
        .unwrap();
    (path, store, asset)
}

/// Criterion S2-A4: 200 random command sequences; undoing everything gives
/// back the initial state byte for byte, and redoing everything the final
/// one. The state compared is the table of operations as stored.
#[test]
fn undoing_everything_restores_the_start_and_redoing_the_end() {
    let case = std::cell::Cell::new(0u32);
    let mut runner = TestRunner::new(Config {
        cases: 200,
        // Every case works on a real project file.
        max_shrink_iters: 200,
        ..Config::default()
    });
    runner
        .run(&proptest::collection::vec(any_step(), 1..12), |steps| {
            case.set(case.get() + 1);
            let (path, mut store, asset) = seeded(&format!("proptest-{}", case.get()));
            let initial = raw_rows(&path);
            let mut commands = 0;
            for step in &steps {
                let ops = store.operations(None).unwrap();
                let applied = store.apply("step", changes(step, asset, &ops)).unwrap();
                commands += usize::from(!applied.changes.is_empty());
            }
            let last = raw_rows(&path);

            for _ in 0..commands {
                prop_assert!(store.undo().unwrap().is_some());
            }
            prop_assert_eq!(&raw_rows(&path), &initial);
            // Only the seed is left to undo.
            let next = store.undo_state().unwrap().undo.map(|info| info.kind);
            prop_assert_eq!(next, Some("seed".into()));

            for _ in 0..commands {
                prop_assert!(store.redo().unwrap().is_some());
            }
            prop_assert_eq!(store.redo().unwrap(), None);
            prop_assert_eq!(&raw_rows(&path), &last);
            drop(store);
            remove(&path);
            Ok(())
        })
        .unwrap();
}

fn heard_words(asset: AssetId, texts: &[&str]) -> Vec<Word> {
    texts
        .iter()
        .enumerate()
        .map(|(index, &text)| Word {
            id: WordId(0),
            asset_id: asset,
            text: text.into(),
            heard: text.into(),
            start: Micros(index as i64 * 500_000),
            end: Micros(index as i64 * 500_000 + 400_000),
            confidence: 0.5 + index as f32 / 10.0,
            speaker: None,
            is_filler: text == "é",
        })
        .collect()
}

fn info(model: &str) -> TranscriptInfo {
    TranscriptInfo {
        model: model.into(),
        language: "pt".into(),
        cache_key: format!("key-{model}"),
    }
}

#[test]
fn a_transcript_enters_as_a_command_and_can_be_undone() {
    let (path, mut store, asset) = project("transcript");
    assert_eq!(store.transcript(asset).unwrap(), None);
    assert_eq!(store.next_word_id().unwrap(), 1);

    let first = heard_words(asset, &["Olá", "é", "pessoal"]);
    let applied = store
        .apply(
            "transcript.set",
            vec![Change::Transcript {
                asset_id: asset,
                before: None,
                after: Some(TranscriptRecord {
                    info: info("small"),
                    words: first,
                }),
            }],
        )
        .unwrap();
    // Words without ids get them, in order.
    let stored = store.words(asset).unwrap();
    assert_eq!(
        stored.iter().map(|word| word.id.0).collect::<Vec<_>>(),
        [1, 2, 3]
    );
    assert!(stored[1].is_filler);
    assert!((stored[2].confidence - 0.7).abs() < 1e-6);
    assert_eq!(store.transcript_info(asset).unwrap(), Some(info("small")));
    assert_eq!(applied.revision, 1);
    assert_eq!(store.next_word_id().unwrap(), 4);

    // A second transcription replaces the first, as one more command.
    let before = store.transcript(asset).unwrap();
    let second = heard_words(asset, &["Olá", "pessoal", "tudo", "bem"]);
    store
        .apply(
            "transcript.set",
            vec![Change::Transcript {
                asset_id: asset,
                before: before.clone(),
                after: Some(TranscriptRecord {
                    info: info("base"),
                    words: second,
                }),
            }],
        )
        .unwrap();
    assert_eq!(store.words(asset).unwrap().len(), 4);
    // The new words have ids of their own.
    assert_eq!(store.words(asset).unwrap()[0].id, WordId(4));

    // Undo brings back the first transcript exactly, ids included.
    store.undo().unwrap();
    assert_eq!(store.transcript(asset).unwrap(), before);
    store.undo().unwrap();
    assert_eq!(store.transcript(asset).unwrap(), None);
    assert!(store.words(asset).unwrap().is_empty());
    store.redo().unwrap();
    assert_eq!(store.transcript(asset).unwrap(), before);
    drop(store);

    // All of it survives closing the project.
    let mut store = ProjectStore::open(&path).unwrap();
    assert_eq!(store.transcript(asset).unwrap(), before);
    assert_eq!(store.redo().unwrap().unwrap().kind, "transcript.set");
    assert_eq!(store.transcript_info(asset).unwrap(), Some(info("base")));
    remove(&path);
}

#[test]
fn a_transcript_prepared_from_an_old_view_is_refused() {
    let (path, mut store, asset) = project("transcript_conflict");
    let record = TranscriptRecord {
        info: info("small"),
        words: heard_words(asset, &["um", "dois"]),
    };
    store
        .apply(
            "transcript.set",
            vec![Change::Transcript {
                asset_id: asset,
                before: None,
                after: Some(record),
            }],
        )
        .unwrap();
    // Made while thinking the asset had no transcript.
    let stale = store.apply(
        "transcript.set",
        vec![Change::Transcript {
            asset_id: asset,
            before: None,
            after: Some(TranscriptRecord {
                info: info("base"),
                words: heard_words(asset, &["três"]),
            }),
        }],
    );
    assert!(matches!(stale, Err(StoreError::Conflict(_))), "{stale:?}");
    assert_eq!(store.words(asset).unwrap().len(), 2);
    remove(&path);
}

#[test]
fn correcting_a_word_is_a_command_that_keeps_its_time() {
    let (path, mut store, asset) = project("correct");
    store
        .apply(
            "transcript.set",
            vec![Change::Transcript {
                asset_id: asset,
                before: None,
                after: Some(TranscriptRecord {
                    info: info("small"),
                    words: heard_words(asset, &["edisão", "de", "vídeo"]),
                }),
            }],
        )
        .unwrap();
    let before = store.words(asset).unwrap().remove(0);
    let after = Word {
        text: "edição".into(),
        confidence: 1.0,
        ..before.clone()
    };
    store
        .apply(
            "text.correct",
            vec![Change::Word {
                before: before.clone(),
                after: after.clone(),
            }],
        )
        .unwrap();
    let now = store.words(asset).unwrap().remove(0);
    assert_eq!(now, after);
    // What the model heard stays, for comparison.
    assert_eq!(now.heard, "edisão");

    // A correction prepared from the old text is refused.
    let stale = store.apply(
        "text.correct",
        vec![Change::Word {
            before: before.clone(),
            after: Word {
                text: "edicão".into(),
                ..before.clone()
            },
        }],
    );
    assert!(matches!(stale, Err(StoreError::Conflict(_))), "{stale:?}");

    store.undo().unwrap();
    assert_eq!(store.words(asset).unwrap().remove(0), before);
    store.redo().unwrap();
    assert_eq!(store.words(asset).unwrap().remove(0), after);
    remove(&path);
}

#[test]
fn settings_of_the_project_are_kept_outside_the_undo_stack() {
    let (path, store, _) = project("settings");
    assert_eq!(store.setting("glossary").unwrap(), None);
    store
        .set_setting("glossary", &serde_json::json!(["ParecerEdit", "Insta 4K"]))
        .unwrap();
    store
        .set_setting("glossary", &serde_json::json!(["ParecerEdit"]))
        .unwrap();
    assert_eq!(
        store.setting("glossary").unwrap(),
        Some(serde_json::json!(["ParecerEdit"]))
    );
    assert_eq!(store.revision().unwrap(), 0);
    assert_eq!(store.undo_state().unwrap().undo, None);
    drop(store);
    let store = ProjectStore::open(&path).unwrap();
    assert_eq!(
        store.setting("glossary").unwrap(),
        Some(serde_json::json!(["ParecerEdit"]))
    );
    remove(&path);
}
