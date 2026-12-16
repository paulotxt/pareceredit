//! The export of a project carries its music (ADR 0019, items 3 to 6): in
//! the place the timeline gives it, whatever the cuts; a ducked piece needs
//! the voice activity; a file that is gone stops the export with its name;
//! and the export never writes over a music file.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use ae_batch::{describe, export_asset, BatchError, Environment};
use ae_core::ops::SourceRange;
use ae_core::project::MediaAsset;
use ae_core::time::Micros;
use ae_effects::Catalog;
use ae_export::{ExportPreset, ExportSettings};
use ae_media::{available_h264_encoders, classify, probe};
use ae_store::{fast_hash, NewAsset, ProjectStore};
use ae_tasks::CancelToken;
use ae_tracks::music::{add_music, clips, set_music_ducked};
use ae_transcribe::ModelStore;

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("lote com música")
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn require_h264() -> bool {
    if available_h264_encoders(Path::new("ffmpeg")).is_empty() {
        // The acceptance run sets it: there a skip would count as a pass.
        assert!(
            std::env::var_os("AE_REQUIRE_H264").is_none(),
            "no H.264 encoder available, and AE_REQUIRE_H264 asks for a real export"
        );
        eprintln!("skipped: no H.264 encoder available");
        return false;
    }
    true
}

fn ffmpeg(args: &[&str], output: &Path) {
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args(args)
        .arg(output)
        .status()
        .unwrap();
    assert!(status.success());
}

/// RMS level in dB of `[start, end)` seconds of the sound of `file`.
fn rms_db(file: &Path, start: f64, end: f64) -> f64 {
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-nostats", "-i"])
        .arg(file)
        .args([
            "-vn",
            "-af",
            &format!("atrim=start={start}:end={end},astats=measure_perchannel=none"),
            "-f",
            "null",
            "-",
        ])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stderr);
    text.lines()
        .find(|line| line.contains("RMS level dB:"))
        .and_then(|line| line.rsplit(':').next())
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(f64::NEG_INFINITY)
}

/// Four seconds of picture with a quiet tone, and a louder song of three
/// seconds put on the music track at 2 s.
fn project_with_music(dir: &Path) -> (ProjectStore, MediaAsset, PathBuf) {
    let source = dir.join("fonte ação.mp4");
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x240:rate=25",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000,volume=0.05",
            "-t",
            "4",
            "-c:v",
            "mpeg4",
            "-c:a",
            "aac",
        ],
        &source,
    );
    let song = dir.join("trilha ação.m4a");
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=1000:sample_rate=48000,volume=0.5",
            "-t",
            "3",
            "-c:a",
            "aac",
        ],
        &song,
    );
    let info = probe(Path::new("ffprobe"), &source).unwrap();
    let flags = classify(&info, &source);
    let mut store = ProjectStore::create(&dir.join("projeto.autoedit"), "Música", "test").unwrap();
    let asset = store
        .add_asset(NewAsset {
            original_path: &source.to_string_lossy(),
            fast_hash: &fast_hash(&source).unwrap(),
            probe: &info,
            flags,
        })
        .unwrap();
    let file = ae_tracks::probe_file(Path::new("ffprobe"), &song)
        .unwrap()
        .file;
    add_music(&mut store, &asset, file, None, 2_000_000).unwrap();
    (store, asset, song)
}

fn export(
    dir: &Path,
    store: &ProjectStore,
    asset: &MediaAsset,
    output: &Path,
) -> Result<PathBuf, BatchError> {
    let encoders = available_h264_encoders(Path::new("ffmpeg"));
    let models = ModelStore::new(dir.join("modelos"));
    let sounds = Catalog::load(&dir.join("biblioteca"), &dir.join("importados")).unwrap();
    let env = Environment {
        ffmpeg: Path::new("ffmpeg"),
        ffprobe: Path::new("ffprobe"),
        cache: &dir.join("cache"),
        models: &models,
        fonts: &[],
        encoders: &encoders,
        use_gpu: false,
        sounds: &sounds,
        luts: &dir.join("luts"),
    };
    export_asset(
        store,
        asset,
        output,
        ExportSettings {
            preset: ExportPreset::QuickTest,
            ..ExportSettings::default()
        },
        &env,
        &CancelToken::new(),
        |_| {},
    )?;
    Ok(output.to_path_buf())
}

fn first_piece(store: &ProjectStore, asset: &MediaAsset) -> ae_core::ops::OpId {
    clips(&store.operations(Some(asset.id)).unwrap()).unwrap()[0].op
}

#[test]
fn the_music_plays_where_the_timeline_puts_it_whatever_the_cuts() {
    if !require_h264() {
        return;
    }
    let dir = scratch("no lugar");
    let (mut store, asset, _) = project_with_music(&dir);
    let piece = first_piece(&store, &asset);
    // Not ducked: this video has no voice activity in its cache.
    set_music_ducked(&mut store, &asset, piece, false).unwrap();
    // Half a second of the source cut before the music: the music stays at
    // 2 s of the output.
    ae_cuts::cut_range(
        &mut store,
        &asset,
        SourceRange::new(Micros(500_000), Micros(1_000_000)),
    )
    .unwrap();
    let output = export(&dir, &store, &asset, &dir.join("exportado.mp4")).unwrap();
    assert!(
        !dir.join("exportado.mp4.sfx.flac").exists(),
        "the bus is removed"
    );
    let before = rms_db(&output, 1.0, 1.9);
    let during = rms_db(&output, 2.1, 3.3);
    eprintln!("tone alone {before} dB, with the music {during} dB");
    assert!(during > before + 12.0, "{during} against {before}");
}

/// Found by the Sprint 11 profile: the check that the output is none of
/// the sources resolved the folder of the output before anything made it,
/// so `ae process --export <new folder>` failed with "file not found".
#[test]
fn the_music_exports_into_a_folder_that_does_not_exist_yet() {
    if !require_h264() {
        return;
    }
    let dir = scratch("pasta nova");
    let (mut store, asset, _) = project_with_music(&dir);
    let piece = first_piece(&store, &asset);
    set_music_ducked(&mut store, &asset, piece, false).unwrap();
    let target = dir.join("ainda não existe").join("exportado.mp4");
    let output = export(&dir, &store, &asset, &target).unwrap();
    assert!(output.is_file(), "{}", output.display());
}

#[test]
fn a_ducked_piece_needs_the_voice_activity_of_the_video() {
    if !require_h264() {
        return;
    }
    let dir = scratch("sem vad");
    let (store, asset, _) = project_with_music(&dir);
    let error = export(&dir, &store, &asset, &dir.join("exportado.mp4")).unwrap_err();
    let message = describe(&error);
    assert!(message.contains("voice activity"), "{message}");
    assert!(!dir.join("exportado.mp4").exists());
}

#[test]
fn a_music_file_that_is_gone_stops_the_export_with_its_name() {
    if !require_h264() {
        return;
    }
    let dir = scratch("trilha ausente");
    let (mut store, asset, song) = project_with_music(&dir);
    let piece = first_piece(&store, &asset);
    set_music_ducked(&mut store, &asset, piece, false).unwrap();
    std::fs::remove_file(&song).unwrap();
    let error = export(&dir, &store, &asset, &dir.join("exportado.mp4")).unwrap_err();
    let message = describe(&error);
    assert!(message.contains("trilha ação.m4a"), "{message}");
    assert!(!dir.join("exportado.mp4").exists());
    assert!(!dir.join("exportado.mp4.sfx.flac").exists());
}

#[test]
fn the_export_never_writes_over_a_music_file() {
    if !require_h264() {
        return;
    }
    let dir = scratch("por cima");
    let (mut store, asset, song) = project_with_music(&dir);
    let piece = first_piece(&store, &asset);
    set_music_ducked(&mut store, &asset, piece, false).unwrap();
    let before = std::fs::read(&song).unwrap();
    let error = export(&dir, &store, &asset, &song).unwrap_err();
    assert!(
        matches!(
            &error,
            BatchError::Export(ae_export::ExportError::WouldOverwriteSource)
        ),
        "{error}"
    );
    assert_eq!(std::fs::read(&song).unwrap(), before);
}
