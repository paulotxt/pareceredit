//! Recipes are kept as JSON files that the app and the CLI share.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use ae_audio::chain::{AudioPreset, VoiceChain};
use ae_batch::{Recipe, RecipeError, RecipeStore, Steps};
use ae_cuts::Intensity;
use ae_export::{ExportPreset, ExportSettings};

fn folder(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("receitas")
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn reels() -> Recipe {
    Recipe::new(
        "Reels: rápido",
        Steps {
            cuts: Some(Intensity::Dynamic),
            transcribe: true,
            model: None,
            captions: ae_subtitles::builtin_template("social-media"),
            audio: Some(VoiceChain {
                preset: AudioPreset::Podcast,
                denoise_db: 20,
                target_lufs: Some(-14.0),
            }),
        },
        ExportSettings {
            preset: ExportPreset::Vertical,
            ..ExportSettings::default()
        },
    )
    .unwrap()
}

#[test]
fn a_recipe_is_saved_listed_loaded_and_deleted() {
    let store = RecipeStore::new(folder("ciclo"));
    assert!(store.list().unwrap().recipes.is_empty());
    let recipe = reels();
    store.save(&recipe, false).unwrap();
    assert!(store.folder().join("Reels_ rápido.json").is_file());
    assert_eq!(store.load("Reels: rápido").unwrap(), recipe);
    assert!(matches!(
        store.save(&recipe, false),
        Err(RecipeError::Exists(_))
    ));
    let changed = Recipe {
        export: ExportSettings::default(),
        ..recipe.clone()
    };
    store.save(&changed, true).unwrap();
    assert_eq!(store.list().unwrap().recipes, vec![changed]);
    store.delete("Reels: rápido").unwrap();
    assert!(matches!(
        store.load("Reels: rápido"),
        Err(RecipeError::NotFound(_))
    ));
    assert!(matches!(
        store.delete("Reels: rápido"),
        Err(RecipeError::NotFound(_))
    ));
}

#[test]
fn a_broken_file_is_reported_without_hiding_the_others() {
    let store = RecipeStore::new(folder("quebrada"));
    store.save(&reels(), false).unwrap();
    std::fs::write(store.folder().join("estragada.json"), "{ not json").unwrap();
    std::fs::write(
        store.folder().join("futura.json"),
        r#"{"name": "Futura", "version": 99}"#,
    )
    .unwrap();
    let listed = store.list().unwrap();
    assert_eq!(listed.recipes.len(), 1);
    assert_eq!(listed.broken.len(), 2);
    assert!(listed
        .broken
        .iter()
        .any(|error| matches!(error, RecipeError::TooNew { version: 99, .. })));
}

#[test]
fn empty_or_unnamed_recipes_are_refused() {
    let store = RecipeStore::new(folder("vazias"));
    assert!(matches!(
        Recipe::new("  ", Steps::default(), ExportSettings::default()),
        Err(RecipeError::InvalidName)
    ));
    let nothing = Recipe::new("Nada", Steps::default(), ExportSettings::default()).unwrap();
    assert!(matches!(
        store.save(&nothing, false),
        Err(RecipeError::Empty)
    ));
}
