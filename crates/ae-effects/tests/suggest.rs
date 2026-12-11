//! The run of the engine over a project: modes, refusals remembered, room
//! for the effects placed by hand, speech, and the anchors that follow the
//! cuts (ADR 0017, items 9 to 11).

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ae_core::media::{MediaFlags, MediaInfo};
use ae_core::ops::{Anchor, OpId, OpKind, OpState, Operation, Origin, SourceRange};
use ae_core::project::MediaAsset;
use ae_core::time::Micros;
use ae_core::timemap::TimeMap;
use ae_core::words::{Word, WordId};
use ae_effects::project::{
    add_effect, delete_effect, mark_word, project, set_state, EmphasisLevel, Place, SfxParams,
};
use ae_effects::suggest::{
    speech_in_output, suggest_effects, BlockEntry, Context, Mode, EFFECTS_MODULE,
};
use ae_effects::{sound_id, Category, Intensity, Sound, VARIANTS};
use ae_store::{Change, NewAsset, ProjectStore, TranscriptInfo, TranscriptRecord};

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("effects-suggest")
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

/// Every built-in sound, 300 ms long.
fn library() -> (Vec<Sound>, HashMap<String, i64>) {
    let sounds: Vec<Sound> = Category::ALL
        .iter()
        .flat_map(|&category| {
            (0..VARIANTS).map(move |variant| Sound {
                id: sound_id(category, variant),
                category,
                duration_us: 300_000,
            })
        })
        .collect();
    let durations = sounds
        .iter()
        .map(|sound| (sound.id.clone(), sound.duration_us))
        .collect();
    (sounds, durations)
}

fn effects(store: &ProjectStore, asset: &MediaAsset) -> Vec<(Operation, SfxParams)> {
    store
        .operations(Some(asset.id))
        .unwrap()
        .into_iter()
        .filter(|op| op.kind == OpKind::Sfx)
        .map(|op| {
            let params: SfxParams = serde_json::from_value(op.params.clone()).unwrap();
            (op, params)
        })
        .collect()
}

fn trigger(params: &SfxParams) -> &str {
    params.trigger.as_deref().unwrap_or("")
}

struct Run<'a> {
    scenes: &'a [Micros],
    speech: &'a [SourceRange],
    blocks: &'a [BlockEntry],
    mode: Mode,
}

fn run(store: &mut ProjectStore, asset: &MediaAsset, setup: &Run<'_>) {
    let (sounds, durations) = library();
    let context = Context {
        scenes: setup.scenes,
        speech: setup.speech,
        blocks: setup.blocks,
        animated_entry: false,
        library: &sounds,
        durations: &durations,
        intensity: Intensity::Medium,
        mode: setup.mode,
    };
    suggest_effects(store, asset, &context).unwrap();
}

fn s(seconds: f64) -> Micros {
    Micros((seconds * 1e6).round() as i64)
}

#[test]
fn the_mode_decides_the_state_and_manual_only_takes_pending_suggestions_away() {
    let (mut store, asset) = project_with_words("modos");
    let words = store.words(asset.id).unwrap();
    mark_word(
        &mut store,
        &asset,
        words[2].id.0,
        Some(EmphasisLevel::Impact),
    )
    .unwrap();
    let blocks = [BlockEntry {
        first_word: words[5].id.0,
        start_us: 5_000_000,
    }];
    let scenes = [s(20.0), s(40.0)];
    let mut setup = Run {
        scenes: &scenes,
        speech: &[],
        blocks: &blocks,
        mode: Mode::Suggestions,
    };

    run(&mut store, &asset, &setup);
    let found = effects(&store, &asset);
    let mut keys: Vec<&str> = found.iter().map(|(_, params)| trigger(params)).collect();
    keys.sort_unstable();
    let block = format!("block:{}", words[5].id.0);
    let word = format!("word:{}", words[2].id.0);
    assert_eq!(
        keys,
        [
            block.as_str(),
            "scene:20000000",
            "scene:40000000",
            word.as_str()
        ]
    );
    for (op, params) in &found {
        assert_eq!(op.state, OpState::Suggested);
        assert!(!op.pinned);
        assert!(matches!(&op.origin, Origin::Auto { module, .. } if module == EFFECTS_MODULE));
        let category = params.sound.rsplit_once('-').unwrap().0;
        match trigger(params) {
            key if key == word => {
                assert_eq!(category, "bass_hit");
                assert!(
                    matches!(op.anchor, Anchor::Word { word_id, .. } if word_id == words[2].id.0)
                );
            }
            key if key == block => {
                assert_eq!(category, "whoosh");
                assert!(
                    matches!(op.anchor, Anchor::Word { word_id, .. } if word_id == words[5].id.0)
                );
            }
            _ => {
                assert_eq!(category, "transition");
                assert!(matches!(op.anchor, Anchor::Source { .. }));
            }
        }
    }

    setup.mode = Mode::Automatic;
    run(&mut store, &asset, &setup);
    let found = effects(&store, &asset);
    assert_eq!(found.len(), 4, "the old results are replaced, not added to");
    assert!(found.iter().all(|(op, _)| op.state == OpState::Accepted));

    // Manual keeps what the automatic mode accepted.
    setup.mode = Mode::Manual;
    run(&mut store, &asset, &setup);
    assert_eq!(effects(&store, &asset).len(), 4);

    // What the automatic mode accepted is a result of the engine, not a
    // decision of the user: a run in Suggestions mode replaces it.
    setup.mode = Mode::Suggestions;
    run(&mut store, &asset, &setup);
    let found = effects(&store, &asset);
    assert_eq!(found.len(), 4);
    assert!(found.iter().all(|(op, _)| op.state == OpState::Suggested));
    // The user accepts one: it is pinned. Manual takes the pending ones away.
    let first = found[0].0.id;
    set_state(&mut store, &asset, first, OpState::Accepted).unwrap();
    setup.mode = Mode::Manual;
    run(&mut store, &asset, &setup);
    let left = effects(&store, &asset);
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].0.id, first);
    assert!(left[0].0.pinned);
    // One undo brings the run back.
    store.undo().unwrap();
    assert_eq!(effects(&store, &asset).len(), 4);
}

/// Audit of the sprint, cycle 2: the automatic mode can be run again with
/// another intensity, and its results really change. What the user
/// accepted survives it.
#[test]
fn the_automatic_mode_is_replaced_by_a_run_with_a_lower_intensity() {
    let (mut store, asset) = project_with_words("automatico");
    let scenes: Vec<Micros> = (1..12).map(|n| s(f64::from(n) * 5.0)).collect();
    let (sounds, durations) = library();
    let mut context = Context {
        scenes: &scenes,
        speech: &[],
        blocks: &[],
        animated_entry: false,
        library: &sounds,
        durations: &durations,
        intensity: Intensity::High,
        mode: Mode::Automatic,
    };
    suggest_effects(&mut store, &asset, &context).unwrap();
    let high = effects(&store, &asset);
    assert!(high.len() >= 4, "high intensity placed {}", high.len());
    assert!(high
        .iter()
        .all(|(op, _)| op.state == OpState::Accepted && !op.pinned));

    context.intensity = Intensity::Low;
    suggest_effects(&mut store, &asset, &context).unwrap();
    let low = effects(&store, &asset);
    assert!(
        !low.is_empty() && low.len() < high.len(),
        "low intensity left {} of {}",
        low.len(),
        high.len()
    );
    assert!(low
        .iter()
        .all(|(op, _)| high.iter().all(|(old, _)| old.id != op.id)));

    // One the user accepts is pinned and outlives the next run.
    let mine = low[0].0.id;
    set_state(&mut store, &asset, mine, OpState::Accepted).unwrap();
    suggest_effects(&mut store, &asset, &context).unwrap();
    let after = effects(&store, &asset);
    let (op, _) = after.iter().find(|(op, _)| op.id == mine).unwrap();
    assert!(op.pinned && op.state == OpState::Accepted);
}

/// A refusal that cannot be read stops the run: its trigger would come back.
#[test]
fn an_unreadable_refusal_stops_the_run() {
    let (mut store, asset) = project_with_words("recusa-corrompida");
    let scenes = [s(20.0)];
    run_at(&mut store, &asset, &scenes, Intensity::Medium);
    let (op, _) = effects(&store, &asset).remove(0);
    delete_effect(&mut store, &asset, op.id).unwrap();
    let (before, _) = effects(&store, &asset).remove(0);
    assert_eq!(before.state, OpState::Rejected);
    let mut after = before.clone();
    after.params = serde_json::json!({ "trigger": 3 });
    store
        .apply("test.corrupt", vec![Change::Update { before, after }])
        .unwrap();
    let (sounds, durations) = library();
    let context = Context {
        scenes: &scenes,
        speech: &[],
        blocks: &[],
        animated_entry: false,
        library: &sounds,
        durations: &durations,
        intensity: Intensity::Medium,
        mode: Mode::Suggestions,
    };
    let revision = store.revision().unwrap();
    assert!(suggest_effects(&mut store, &asset, &context).is_err());
    assert_eq!(store.revision().unwrap(), revision);
}

#[test]
fn a_refusal_is_remembered_and_an_accepted_suggestion_stays_accepted() {
    let (mut store, asset) = project_with_words("recusa");
    let words = store.words(asset.id).unwrap();
    let blocks = [BlockEntry {
        first_word: words[5].id.0,
        start_us: 5_000_000,
    }];
    let scenes = [s(20.0), s(40.0)];
    let setup = Run {
        scenes: &scenes,
        speech: &[],
        blocks: &blocks,
        mode: Mode::Suggestions,
    };
    run(&mut store, &asset, &setup);
    let found = effects(&store, &asset);
    let id_of = |key: &str| {
        found
            .iter()
            .find(|(_, params)| trigger(params) == key)
            .unwrap()
            .0
            .id
    };
    delete_effect(&mut store, &asset, id_of("scene:20000000")).unwrap();
    set_state(
        &mut store,
        &asset,
        id_of("scene:40000000"),
        OpState::Accepted,
    )
    .unwrap();

    run(&mut store, &asset, &setup);
    let found = effects(&store, &asset);
    let states: Vec<(&str, OpState)> = {
        let mut states: Vec<_> = found
            .iter()
            .map(|(op, params)| (trigger(params), op.state))
            .collect();
        states.sort_unstable_by_key(|(key, state)| (key.to_string(), *state as u8));
        states
    };
    let block = format!("block:{}", words[5].id.0);
    assert_eq!(
        states,
        [
            (block.as_str(), OpState::Suggested),
            ("scene:20000000", OpState::Rejected),
            ("scene:40000000", OpState::Accepted),
        ]
    );
}

#[test]
fn effects_placed_by_hand_are_room_the_engine_keeps() {
    let (mut store, asset) = project_with_words("manual");
    let words = store.words(asset.id).unwrap();
    add_effect(&mut store, &asset, Place::Word(words[3].id.0), "pop-1", 0.0).unwrap();
    // 4 s is 1 s after the effect at 3 s: under the 3 s of the medium
    // intensity.
    let scenes = [s(4.0), s(20.0)];
    run(
        &mut store,
        &asset,
        &Run {
            scenes: &scenes,
            speech: &[],
            blocks: &[],
            mode: Mode::Suggestions,
        },
    );
    let found = effects(&store, &asset);
    let keys: Vec<&str> = found.iter().map(|(_, params)| trigger(params)).collect();
    assert_eq!(keys, ["", "scene:20000000"]);
    assert_eq!(found[0].0.origin, Origin::Manual);
}

#[test]
fn speech_moves_or_ducks_a_scene_effect_and_the_move_is_kept_as_an_offset() {
    let (mut store, asset) = project_with_words("fala");
    // 20 s: speech all around, no pause near enough: ducked in place.
    // 30 s: speech until 30.1 s: moved 100 ms to the pause.
    // 40 s: no speech: in place at the usual volume.
    let speech = [
        SourceRange::new(s(19.5), s(21.0)),
        SourceRange::new(s(29.9), s(30.1)),
    ];
    let scenes = [s(20.0), s(30.0), s(40.0)];
    run(
        &mut store,
        &asset,
        &Run {
            scenes: &scenes,
            speech: &speech,
            blocks: &[],
            mode: Mode::Suggestions,
        },
    );
    let found = effects(&store, &asset);
    let by_key = |key: &str| {
        found
            .iter()
            .find(|(_, params)| trigger(params) == key)
            .unwrap()
            .1
            .clone()
    };
    let ducked = by_key("scene:20000000");
    assert_eq!((ducked.offset_us, ducked.volume_db), (0, -14.0));
    let moved = by_key("scene:30000000");
    assert_eq!((moved.offset_us, moved.volume_db), (100_000, -6.0));
    let clear = by_key("scene:40000000");
    assert_eq!((clear.offset_us, clear.volume_db), (0, -6.0));

    let (_, durations) = library();
    let operations = store.operations(Some(asset.id)).unwrap();
    let words = store.words(asset.id).unwrap();
    let starts: Vec<i64> = project(&words, &operations, asset.probe.duration, &durations)
        .unwrap()
        .iter()
        .map(|effect| effect.start_us)
        .collect();
    assert_eq!(starts, [20_000_000, 30_100_000, 40_000_000]);
}

#[test]
fn suggested_effects_follow_later_cuts() {
    let (mut store, asset) = project_with_words("cortes");
    let words = store.words(asset.id).unwrap();
    let blocks = [BlockEntry {
        first_word: words[5].id.0,
        start_us: 5_000_000,
    }];
    let scenes = [s(20.0)];
    run(
        &mut store,
        &asset,
        &Run {
            scenes: &scenes,
            speech: &[],
            blocks: &blocks,
            mode: Mode::Automatic,
        },
    );
    // Cut 4.9-6 s, which takes word 5 and its block: its effect goes; the
    // scene comes 1.1 s earlier.
    cut(&mut store, &asset, 4_900_000, 6_000_000);
    let (_, durations) = library();
    let operations = store.operations(Some(asset.id)).unwrap();
    let words = store.words(asset.id).unwrap();
    let starts: Vec<i64> = project(&words, &operations, asset.probe.duration, &durations)
        .unwrap()
        .iter()
        .map(|effect| effect.start_us)
        .collect();
    assert_eq!(starts, [18_900_000]);
}

#[test]
fn speech_is_taken_to_the_output_through_the_cuts() {
    let map = TimeMap::from_cuts(s(60.0), &[SourceRange::new(s(10.0), s(15.0))]);
    let speech = [
        SourceRange::new(s(8.0), s(12.0)),
        SourceRange::new(s(14.0), s(17.0)),
        SourceRange::new(s(30.0), s(31.0)),
    ];
    assert_eq!(
        speech_in_output(&map, &speech),
        [(8_000_000, 12_000_000), (25_000_000, 26_000_000)]
    );
}

#[test]
fn a_block_that_appears_before_its_word_is_heard_keeps_its_place() {
    let (mut store, asset) = project_with_words("bloco antes");
    let words = store.words(asset.id).unwrap();
    // The block appears 200 ms before word 5 (at 5 s) is heard.
    let blocks = [BlockEntry {
        first_word: words[5].id.0,
        start_us: 4_800_000,
    }];
    run(
        &mut store,
        &asset,
        &Run {
            scenes: &[],
            speech: &[],
            blocks: &blocks,
            mode: Mode::Automatic,
        },
    );
    let (_, durations) = library();
    let operations = store.operations(Some(asset.id)).unwrap();
    let starts: Vec<i64> = project(&words, &operations, asset.probe.duration, &durations)
        .unwrap()
        .iter()
        .map(|effect| effect.start_us)
        .collect();
    assert_eq!(starts, [4_800_000]);
}

/// Sprint 7, item 7: a pop on a highlighted word, a bass hit on an impact, a
/// whoosh on the entry of a caption block, and a click when the template
/// animates that entry.
#[test]
fn captions_and_marked_words_choose_the_sound_of_their_effect() {
    let categories = |animated_entry: bool| -> Vec<(String, String)> {
        let (mut store, asset) = project_with_words(if animated_entry {
            "legendas-animadas"
        } else {
            "legendas"
        });
        let words = store.words(asset.id).unwrap();
        mark_word(
            &mut store,
            &asset,
            words[1].id.0,
            Some(EmphasisLevel::Highlight),
        )
        .unwrap();
        mark_word(
            &mut store,
            &asset,
            words[4].id.0,
            Some(EmphasisLevel::Impact),
        )
        .unwrap();
        let blocks = [BlockEntry {
            first_word: words[7].id.0,
            start_us: words[7].start.0,
        }];
        let (sounds, durations) = library();
        let context = Context {
            scenes: &[],
            speech: &[],
            blocks: &blocks,
            animated_entry,
            library: &sounds,
            durations: &durations,
            intensity: Intensity::High,
            mode: Mode::Suggestions,
        };
        suggest_effects(&mut store, &asset, &context).unwrap();
        let mut found: Vec<(String, String)> = effects(&store, &asset)
            .iter()
            .map(|(_, params)| {
                let key = trigger(params).split(':').next().unwrap().to_owned();
                let category = params.sound.rsplit_once('-').unwrap().0.to_owned();
                let level = if key == "word" {
                    // Which mark: the anchor word tells.
                    if trigger(params) == format!("word:{}", words[1].id.0) {
                        "highlight"
                    } else {
                        "impact"
                    }
                } else {
                    "entry"
                };
                (level.to_owned(), category)
            })
            .collect();
        found.sort();
        found
    };
    let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    assert_eq!(
        categories(false),
        [
            pair("entry", "whoosh"),
            pair("highlight", "pop"),
            pair("impact", "bass_hit")
        ]
    );
    assert_eq!(
        categories(true),
        [
            pair("entry", "click"),
            pair("highlight", "pop"),
            pair("impact", "bass_hit")
        ]
    );
}

fn run_at(store: &mut ProjectStore, asset: &MediaAsset, scenes: &[Micros], intensity: Intensity) {
    let (sounds, durations) = library();
    let context = Context {
        scenes,
        speech: &[],
        blocks: &[],
        animated_entry: false,
        library: &sounds,
        durations: &durations,
        intensity,
        mode: Mode::Suggestions,
    };
    suggest_effects(store, asset, &context).unwrap();
}

/// Sprint 7 audit, cycle 1: accepting is a decision of the user. A run with
/// a lower intensity, which has room for fewer effects, keeps every accepted
/// effect as it is and counts it against its budget.
#[test]
fn accepted_effects_outlive_a_run_with_a_lower_intensity() {
    let (mut store, asset) = project_with_words("aceitos-ficam");
    let scenes: Vec<Micros> = (1..12).map(|n| s(f64::from(n) * 5.0)).collect();
    run_at(&mut store, &asset, &scenes, Intensity::High);
    let first = effects(&store, &asset);
    assert!(first.len() >= 4, "high intensity placed {}", first.len());
    let accepted: Vec<OpId> = first.iter().map(|(op, _)| op.id).collect();
    for id in &accepted {
        set_state(&mut store, &asset, *id, OpState::Accepted).unwrap();
    }

    run_at(&mut store, &asset, &scenes, Intensity::Low);
    let after = effects(&store, &asset);
    for id in &accepted {
        let (op, _) = after.iter().find(|(op, _)| op.id == *id).unwrap();
        assert_eq!(op.state, OpState::Accepted);
    }
    // Low intensity allows 2 a minute: the accepted ones already use it all.
    assert!(after.iter().all(|(op, _)| op.state == OpState::Accepted));
    assert_eq!(after.len(), accepted.len());
}

/// An effect that stays but cannot be read stops the run before anything is
/// written: placing around a missing effect would break the rules.
#[test]
fn an_unreadable_effect_stops_the_run_and_writes_nothing() {
    let (mut store, asset) = project_with_words("corrompido");
    let words = store.words(asset.id).unwrap();
    add_effect(&mut store, &asset, Place::Word(words[3].id.0), "pop-1", 0.0).unwrap();
    let (before, _) = effects(&store, &asset).remove(0);
    let mut after = before.clone();
    after.params = serde_json::json!({ "sound": 7 });
    store
        .apply("test.corrupt", vec![Change::Update { before, after }])
        .unwrap();
    let revision = store.revision().unwrap();

    let (sounds, durations) = library();
    let scenes = [s(20.0)];
    let context = Context {
        scenes: &scenes,
        speech: &[],
        blocks: &[],
        animated_entry: false,
        library: &sounds,
        durations: &durations,
        intensity: Intensity::Medium,
        mode: Mode::Suggestions,
    };
    let error = suggest_effects(&mut store, &asset, &context).unwrap_err();
    assert!(error.to_string().contains("effect"), "{error}");
    assert_eq!(store.revision().unwrap(), revision);
}
