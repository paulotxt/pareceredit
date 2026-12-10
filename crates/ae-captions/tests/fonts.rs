//! Importing fonts for the subtitles.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use ae_captions::{all_fonts, import_font, imported_fonts, FontsError};
use ae_subtitles::fonts::Embedding;

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("fontes")
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn repo_font(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/fonts")
        .join(name)
}

#[test]
fn a_font_is_copied_with_its_licence_and_the_original_is_untouched() {
    let dir = scratch("importar");
    // A copy outside the repository, in a folder with accents and spaces.
    let source = dir.join("minhas fontes à mão").join("Anton Regular.TTF");
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::copy(repo_font("Anton-Regular.ttf"), &source).unwrap();
    let before = std::fs::read(&source).unwrap();
    let folder = dir.join("fonts");

    let imported = import_font(&source, &folder).unwrap();
    assert_eq!(imported.path, folder.join("Anton Regular.ttf"));
    let face = &imported.faces[0];
    assert_eq!(face.family, "Anton");
    assert_eq!(face.embedding, Embedding::Installable);
    assert!(face
        .license
        .as_deref()
        .unwrap()
        .contains("Open Font License"));
    assert_eq!(std::fs::read(&source).unwrap(), before);

    // The same file again: nothing new. Another file with that name: beside it.
    assert_eq!(import_font(&source, &folder).unwrap().path, imported.path);
    let other = dir.join("outra").join("Anton Regular.ttf");
    std::fs::create_dir_all(other.parent().unwrap()).unwrap();
    std::fs::copy(repo_font("DMSerifDisplay-Regular.ttf"), &other).unwrap();
    let second = import_font(&other, &folder).unwrap();
    assert_eq!(second.path, folder.join("Anton Regular (2).ttf"));
    assert_eq!(second.faces[0].family, "DM Serif Display");

    assert_eq!(imported_fonts(&folder).unwrap().len(), 2);
    assert_eq!(all_fonts(&folder).unwrap().len(), 6 + 2);
}

#[test]
fn other_files_are_refused() {
    let dir = scratch("recusar");
    let folder = dir.join("fonts");
    let text = dir.join("leia-me.txt");
    std::fs::write(&text, "texto").unwrap();
    assert!(matches!(
        import_font(&text, &folder),
        Err(FontsError::Extension(_))
    ));
    let fake = dir.join("falsa.otf");
    std::fs::write(&fake, "isto não é uma fonte").unwrap();
    assert!(matches!(
        import_font(&fake, &folder),
        Err(FontsError::Invalid { .. })
    ));
    assert!(!folder.join("falsa.otf").exists());
    // No folder yet: no imported fonts, only the ones that ship.
    assert!(imported_fonts(&folder).unwrap().is_empty());
    assert_eq!(all_fonts(&folder).unwrap().len(), 6);
}
