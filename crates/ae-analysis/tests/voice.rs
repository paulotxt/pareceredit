//! The voice track of a media file with several audio tracks is the one with
//! the most speech (docs/ESPECIFICACAO.md section 8). Skipped when the
//! fixtures have not been generated (`cargo xtask fixtures`).

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use ae_analysis::{most_speech, speech_per_track, Sources};
use ae_core::time::Micros;
use ae_tasks::CancelToken;

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fala-duas-faixas.mp4")
}

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("voice")
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn speech_tracks(media: &Path, cache: &Path, fast_hash: &str) -> Vec<(u32, Micros)> {
    let sources = Sources {
        ffmpeg: Path::new("ffmpeg"),
        original: media,
        picture: media,
        duration: Micros::from_secs(45),
    };
    let mut reports = Vec::new();
    let totals = speech_per_track(cache, fast_hash, 2, &sources, &CancelToken::new(), |done| {
        reports.push(done);
    })
    .unwrap();
    // Progress goes up to the end and never back.
    assert!(reports.windows(2).all(|pair| pair[0] <= pair[1]));
    assert_eq!(reports.last(), Some(&1.0));
    totals
}

#[test]
fn the_track_with_the_most_speech_is_the_voice_wherever_it_is() {
    let media = fixture();
    if !media.is_file() {
        eprintln!("skipped: tests/fixtures is missing (run `cargo xtask fixtures`)");
        return;
    }
    let dir = scratch("tracks");
    // The fixture: speech first, a 220 Hz tone second.
    let totals = speech_tracks(&media, &dir.join("cache"), "fixture");
    assert_eq!(totals.len(), 2);
    assert!(totals[0].1 > Micros::from_secs(25), "{totals:?}");
    assert!(totals[1].1 < Micros::from_secs(1), "{totals:?}");
    assert_eq!(most_speech(&totals), Some(0));

    // The same file with the tracks the other way round.
    let swapped = dir.join("faixas trocadas.mp4");
    let status = Command::new("ffmpeg")
        .args(["-hide_banner", "-v", "error", "-nostdin", "-y", "-i"])
        .arg(&media)
        .args([
            "-map", "0:v", "-map", "0:a:1", "-map", "0:a:0", "-c", "copy",
        ])
        .arg(&swapped)
        .status()
        .unwrap();
    assert!(status.success());
    let totals = speech_tracks(&swapped, &dir.join("cache"), "swapped");
    assert_eq!(most_speech(&totals), Some(1));

    // Listening again finds every track in the cache: nothing runs.
    let cached = speech_tracks(&swapped, &dir.join("cache"), "swapped");
    assert_eq!(cached, totals);
}
