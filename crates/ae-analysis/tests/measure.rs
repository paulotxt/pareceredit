//! Loudness and scene detection against media made on the spot.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use ae_analysis::{detect_scenes, measure_loudness};
use ae_core::time::Micros;
use ae_media::MediaError;
use ae_tasks::CancelToken;

fn ffmpeg() -> &'static Path {
    Path::new("ffmpeg")
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "pareceredit-measure-{}/ação e análises",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn make(args: &[&str], output: &Path) {
    let status = Command::new(ffmpeg())
        .args(["-hide_banner", "-v", "error", "-nostdin", "-y"])
        .args(args)
        .arg(output)
        .status()
        .unwrap();
    assert!(status.success(), "could not make {}", output.display());
}

#[test]
fn a_tone_has_the_expected_loudness() {
    let tone = scratch("tom.wav");
    // A 1 kHz sine of amplitude 0.125 (-18.06 dBFS peak) for 5 seconds. For a
    // mono 1 kHz sine, LUFS = peak dBFS - 3.01.
    make(
        &[
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=1000:sample_rate=48000:duration=5",
            "-ac",
            "1",
        ],
        &tone,
    );
    let loudness = measure_loudness(ffmpeg(), &tone, 0, &CancelToken::new()).unwrap();
    let integrated = loudness.integrated_mlufs.unwrap();
    assert!((integrated + 21_070).abs() <= 300, "{integrated} mLUFS");
    let peak = loudness.true_peak_mdbtp.unwrap();
    assert!((peak + 18_060).abs() <= 300, "{peak} mdBTP");
    // A steady tone has no range.
    assert!(loudness.range_mlu <= 500, "{} mLU", loudness.range_mlu);
}

#[test]
fn silence_and_missing_tracks_are_told_apart() {
    let silence = scratch("silêncio.wav");
    make(
        &["-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono", "-t", "3"],
        &silence,
    );
    let loudness = measure_loudness(ffmpeg(), &silence, 0, &CancelToken::new()).unwrap();
    assert_eq!(loudness.integrated_mlufs, None);
    assert_eq!(loudness.true_peak_mdbtp, None);

    // There is no second audio track.
    let missing = measure_loudness(ffmpeg(), &silence, 1, &CancelToken::new());
    assert!(
        matches!(missing, Err(MediaError::Ffmpeg { .. })),
        "{missing:?}"
    );

    let cancelled = CancelToken::new();
    cancelled.cancel();
    assert!(matches!(
        measure_loudness(ffmpeg(), &silence, 0, &cancelled),
        Err(MediaError::Cancelled)
    ));
}

#[test]
fn a_change_of_picture_is_a_scene() {
    let clip = scratch("duas cenas.mkv");
    // Two seconds of one test pattern, then two of a very different one.
    make(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=640x360:rate=30:duration=2",
            "-f",
            "lavfi",
            "-i",
            "mandelbrot=size=640x360:rate=30",
            "-filter_complex",
            "[1:v]trim=duration=2,setpts=PTS-STARTPTS[b];[0:v][b]concat=n=2:v=1[v]",
            "-map",
            "[v]",
            "-c:v",
            "ffv1",
        ],
        &clip,
    );
    let scenes = detect_scenes(ffmpeg(), &clip, &CancelToken::new()).unwrap();
    assert_eq!(scenes.len(), 1, "{scenes:?}");
    // Within one frame of the join.
    assert!(
        (scenes[0] - Micros(2_000_000)).0.abs() <= 34_000,
        "{scenes:?}"
    );
}
