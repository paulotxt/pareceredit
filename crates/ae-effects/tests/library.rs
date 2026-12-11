//! The built-in library written to disk.

use std::path::Path;

use ae_effects::{ensure_builtin, Category, VARIANTS};

#[test]
fn the_library_is_written_once_and_listed_again() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("library");
    let _ = std::fs::remove_dir_all(&root);
    let first = ensure_builtin(&root).unwrap();
    assert_eq!(first.len(), Category::ALL.len() * VARIANTS as usize);
    for sound in &first {
        let bytes = std::fs::read(&sound.path).unwrap();
        assert_eq!(&bytes[0..4], b"RIFF");
        assert!(sound.duration_us >= 600_000, "{}", sound.id);
    }
    let modified = std::fs::metadata(&first[0].path)
        .unwrap()
        .modified()
        .unwrap();
    let again = ensure_builtin(&root).unwrap();
    let names = |sounds: &[ae_effects::BuiltinSound]| {
        sounds
            .iter()
            .map(|sound| (sound.id.clone(), sound.path.clone(), sound.duration_us))
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&first), names(&again));
    let still = std::fs::metadata(&first[0].path)
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(modified, still);
}
