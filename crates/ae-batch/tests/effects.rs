//! The export of a project carries its sound effects: the bus is made next
//! to the output and removed after, and an effect whose sound is gone stops
//! the export with its name.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use ae_batch::{describe, export_asset, Environment};
use ae_core::time::Micros;
use ae_effects::project::{add_effect, Place};
use ae_effects::Catalog;
use ae_export::{ExportPreset, ExportSettings};
use ae_media::{available_h264_encoders, classify, probe};
use ae_store::{fast_hash, NewAsset, ProjectStore};
use ae_tasks::CancelToken;
use ae_transcribe::ModelStore;

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("lote com efeitos")
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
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

/// A project with three seconds of picture and a quiet tone, and one effect
/// named `sound` at 1 s.
fn project_with_effect(dir: &Path, sound: &str) -> (ProjectStore, ae_core::project::MediaAsset) {
    let source = dir.join("fonte ação.mp4");
    let status = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x240:rate=25",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000,volume=0.1",
            "-t",
            "3",
            "-c:v",
            "mpeg4",
            "-c:a",
            "aac",
        ])
        .arg(&source)
        .status()
        .unwrap();
    assert!(status.success());
    let info = probe(Path::new("ffprobe"), &source).unwrap();
    let flags = classify(&info, &source);
    let mut store = ProjectStore::create(&dir.join("projeto.autoedit"), "Efeitos", "test").unwrap();
    let asset = store
        .add_asset(NewAsset {
            original_path: &source.to_string_lossy(),
            fast_hash: &fast_hash(&source).unwrap(),
            probe: &info,
            flags,
        })
        .unwrap();
    add_effect(
        &mut store,
        &asset,
        Place::Source(Micros(1_000_000)),
        sound,
        0.0,
    )
    .unwrap();
    (store, asset)
}

fn export(
    dir: &Path,
    store: &ProjectStore,
    asset: &ae_core::project::MediaAsset,
    sounds: &Catalog,
) -> Result<PathBuf, ae_batch::BatchError> {
    let encoders = available_h264_encoders(Path::new("ffmpeg"));
    let models = ModelStore::new(dir.join("modelos"));
    let env = Environment {
        ffmpeg: Path::new("ffmpeg"),
        ffprobe: Path::new("ffprobe"),
        cache: &dir.join("cache"),
        models: &models,
        fonts: &[],
        encoders: &encoders,
        use_gpu: false,
        sounds,
        luts: &dir.join("luts"),
    };
    let output = dir.join("exportado.mp4");
    export_asset(
        store,
        asset,
        &output,
        ExportSettings {
            preset: ExportPreset::QuickTest,
            ..ExportSettings::default()
        },
        &env,
        &CancelToken::new(),
        |_| {},
    )?;
    Ok(output)
}

#[test]
fn an_exported_project_carries_its_effects() {
    if available_h264_encoders(Path::new("ffmpeg")).is_empty() {
        // The acceptance run sets it: there a skip would count as a pass.
        assert!(
            std::env::var_os("AE_REQUIRE_H264").is_none(),
            "no H.264 encoder available, and AE_REQUIRE_H264 asks for a real export"
        );
        eprintln!("skipped: no H.264 encoder available");
        return;
    }
    let dir = scratch("com efeito");
    let (store, asset) = project_with_effect(&dir, "impact-1");
    let sounds = Catalog::load(&dir.join("biblioteca"), &dir.join("importados")).unwrap();
    let output = export(&dir, &store, &asset, &sounds).unwrap();
    assert!(
        !dir.join("exportado.mp4.sfx.flac").exists(),
        "the bus is removed"
    );
    let before = rms_db(&output, 0.3, 0.8);
    let during = rms_db(&output, 1.0, 1.3);
    eprintln!("tone alone {before} dB, with the effect {during} dB");
    assert!(during > before + 6.0, "{during} against {before}");
}

#[test]
fn an_effect_whose_sound_is_gone_stops_the_export_with_its_name() {
    if available_h264_encoders(Path::new("ffmpeg")).is_empty() {
        // The acceptance run sets it: there a skip would count as a pass.
        assert!(
            std::env::var_os("AE_REQUIRE_H264").is_none(),
            "no H.264 encoder available, and AE_REQUIRE_H264 asks for a real export"
        );
        eprintln!("skipped: no H.264 encoder available");
        return;
    }
    let dir = scratch("som ausente");
    let (store, asset) = project_with_effect(&dir, "user-00000000deadbeef");
    let sounds = Catalog::load(&dir.join("biblioteca"), &dir.join("importados")).unwrap();
    let error = export(&dir, &store, &asset, &sounds).unwrap_err();
    let message = describe(&error);
    assert!(message.contains("user-00000000deadbeef"), "{message}");
    assert!(!dir.join("exportado.mp4").exists());
    assert!(!dir.join("exportado.mp4.sfx.flac").exists());
}
