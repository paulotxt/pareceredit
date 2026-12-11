//! Importing the user's sounds: a normalised copy with its license, the
//! chosen file only read, and the sounds that cannot be effects refused.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use ae_effects::{import_sound, imported, Category, ImportError, TARGET_LUFS};
use ae_tasks::CancelToken;

fn dir(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("effects-import")
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Makes `name` in `dir` from a lavfi source.
fn make(dir: &Path, name: &str, source: &str, seconds: f64) -> PathBuf {
    let path = dir.join(name);
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", source, "-t"])
        .arg(seconds.to_string())
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success(), "{source}");
    path
}

/// Integrated loudness of `file` by FFmpeg's ebur128.
fn ebur128(file: &Path) -> f64 {
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-nostats", "-i"])
        .arg(file)
        .args(["-af", "ebur128", "-f", "null", "-"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stderr);
    let summary = &text[text.rfind("Summary:").unwrap()..];
    let line = summary
        .lines()
        .find(|line| line.trim_start().starts_with("I:"))
        .unwrap();
    line.split_whitespace().nth(1).unwrap().parse().unwrap()
}

fn import(
    file: &Path,
    into: &Path,
    license: &str,
) -> Result<ae_effects::ImportedSound, ImportError> {
    import_sound(
        Path::new("ffmpeg"),
        file,
        into,
        "",
        Category::Impact,
        license,
        &CancelToken::new(),
    )
}

#[test]
fn an_imported_sound_is_a_normalised_copy_with_its_license() {
    let root = dir("cópia");
    let sources = root.join("meus sons ação");
    std::fs::create_dir_all(&sources).unwrap();
    // A short, quiet mono tone: padded to 0.6 s and raised to -18 LUFS.
    let file = make(
        &sources,
        "batida curta.wav",
        "sine=frequency=220:sample_rate=44100,volume=0.05",
        0.25,
    );
    let before = std::fs::read(&file).unwrap();
    let library = root.join("efeitos importados");

    let sound = import(&file, &library, "  gravação própria ").unwrap();
    assert!(sound.id.starts_with("user-"));
    assert_eq!(sound.name, "batida curta");
    assert_eq!(sound.license, "gravação própria");
    assert_eq!(sound.duration_us, 600_000);
    assert!((sound.lufs - TARGET_LUFS).abs() <= 0.1, "{}", sound.lufs);
    assert!(sound.path.starts_with(&library));
    assert_eq!(
        std::fs::read(&file).unwrap(),
        before,
        "the chosen file is only read"
    );
    let measured = ebur128(&sound.path);
    assert!((measured - TARGET_LUFS).abs() <= 1.0, "ebur128 {measured}");

    // The list keeps it; importing the file again keeps its id.
    assert_eq!(imported(&library).unwrap(), std::slice::from_ref(&sound));
    let again = import_sound(
        Path::new("ffmpeg"),
        &file,
        &library,
        "Batida",
        Category::BassHit,
        "CC0",
        &CancelToken::new(),
    )
    .unwrap();
    assert_eq!(again.id, sound.id);
    let list = imported(&library).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(
        (list[0].name.as_str(), list[0].license.as_str()),
        ("Batida", "CC0")
    );
}

#[test]
fn sounds_that_cannot_be_effects_are_refused() {
    let root = dir("recusas");
    let library = root.join("efeitos");
    let tone = make(&root, "tom.wav", "sine=frequency=440", 1.0);
    assert!(matches!(
        import(&tone, &library, "   "),
        Err(ImportError::NoLicense)
    ));
    let silence = make(&root, "silêncio.wav", "anullsrc=r=48000:cl=stereo", 2.0);
    assert!(matches!(
        import(&silence, &library, "CC0"),
        Err(ImportError::Silent)
    ));
    let long = make(&root, "longo.flac", "sine=frequency=440", 31.0);
    assert!(matches!(
        import(&long, &library, "CC0"),
        Err(ImportError::TooLong)
    ));
    let picture = make(&root, "só imagem.mp4", "testsrc2=size=64x64:rate=5", 1.0);
    assert!(import(&picture, &library, "CC0").is_err());
    assert!(imported(&library).unwrap().is_empty());
}
