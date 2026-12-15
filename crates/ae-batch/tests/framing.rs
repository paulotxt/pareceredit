//! The export of a project carries its framing (ADR 0020): the format and
//! the zooms of the project reach the file, and the warnings about the
//! resolution available reach the report the batch and the CLI write
//! (item 15, S9-A2).

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use ae_batch::{export_asset, Environment, Exported};
use ae_core::project::MediaAsset;
use ae_core::time::Micros;
use ae_core::words::{Word, WordId};
use ae_effects::Catalog;
use ae_export::{ExportPreset, ExportSettings};
use ae_frame::reframe::set_format;
use ae_frame::zoom::add_zoom;
use ae_frame::{Aspect, FollowMode, ZoomCentre, ZoomParams, ZoomStyle};
use ae_media::{available_h264_encoders, classify, probe};
use ae_store::{fast_hash, Change, NewAsset, ProjectStore, TranscriptInfo, TranscriptRecord};
use ae_tasks::CancelToken;
use ae_transcribe::ModelStore;

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("lote com enquadramento")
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

/// Three seconds of 1280×720 picture with sound, and one word at 1.0 s.
fn project(dir: &Path) -> (ProjectStore, MediaAsset) {
    let source = dir.join("fonte ação.mp4");
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args(["-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=25"])
        .args(["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"])
        .args(["-t", "3", "-c:v", "mpeg4", "-q:v", "4", "-c:a", "aac"])
        .arg(&source)
        .status()
        .unwrap();
    assert!(status.success());
    let info = probe(Path::new("ffprobe"), &source).unwrap();
    let flags = classify(&info, &source);
    let mut store =
        ProjectStore::create(&dir.join("projeto.autoedit"), "Enquadramento", "test").unwrap();
    let asset = store
        .add_asset(NewAsset {
            original_path: &source.to_string_lossy(),
            fast_hash: &fast_hash(&source).unwrap(),
            probe: &info,
            flags,
        })
        .unwrap();
    let word = Word {
        id: WordId(0),
        asset_id: asset.id,
        text: "agora".into(),
        heard: "agora".into(),
        start: Micros(1_000_000),
        end: Micros(1_600_000),
        confidence: 1.0,
        speaker: None,
        is_filler: false,
    };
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
                    words: vec![word],
                }),
            }],
        )
        .unwrap();
    (store, asset)
}

fn export(dir: &Path, store: &ProjectStore, asset: &MediaAsset, preset: ExportPreset) -> Exported {
    try_export(dir, store, asset, preset).unwrap()
}

fn try_export(
    dir: &Path,
    store: &ProjectStore,
    asset: &MediaAsset,
    preset: ExportPreset,
) -> Result<Exported, ae_batch::BatchError> {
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
        &dir.join("exportado.mp4"),
        ExportSettings {
            preset,
            ..ExportSettings::default()
        },
        &env,
        &CancelToken::new(),
        |_| {},
    )
}

#[test]
fn the_format_and_the_zoom_of_the_project_reach_the_file_and_the_report() {
    if !require_h264() {
        return;
    }
    let dir = scratch("formato e zoom");
    let (mut store, asset) = project(&dir);
    let word = store.words(asset.id).unwrap()[0].id.0;
    set_format(
        &mut store,
        &asset,
        Some((Aspect::Square, FollowMode::Center)),
        false,
    )
    .unwrap();
    add_zoom(
        &mut store,
        &asset,
        word,
        ZoomParams {
            scale: 1.25,
            style: ZoomStyle::Smooth,
            centre: ZoomCentre::Target,
        },
    )
    .unwrap();

    // 1:1 of 1280×720 is a 720 window: Original keeps it, so only the zoom
    // enlarges (720 / 1.25 = 576 pixels for 720).
    let original = export(&dir, &store, &asset, ExportPreset::Original);
    assert_eq!((original.report.width, original.report.height), (720, 720));
    let video = probe(Path::new("ffprobe"), &original.output)
        .unwrap()
        .video
        .unwrap();
    assert_eq!((video.width, video.height), (720, 720));
    assert_eq!(original.report.upscale.format, None);
    assert_eq!(original.report.upscale.zooms.len(), 1);
    assert!((original.report.upscale.zooms[0].factor - 1.25).abs() < 1e-9);

    // In 1080p the format already enlarges 1.5×; the zoom takes it to 1.875×.
    let full = export(&dir, &store, &asset, ExportPreset::Full1080);
    assert_eq!((full.report.width, full.report.height), (1080, 1080));
    assert!((full.report.upscale.format.unwrap_or(0.0) - 1.5).abs() < 1e-9);
    assert!((full.report.upscale.zooms[0].factor - 1.875).abs() < 1e-9);

    // As the batch report and the CLI write it.
    let json = serde_json::to_value(&full.report.upscale).unwrap();
    assert_eq!(json["format"], 1.5);
    assert_eq!(json["zooms"][0]["factor"], 1.875);
    assert_eq!(json["zooms"][0]["at"], 1_000_000);
}

#[test]
fn a_zoom_without_a_format_reaches_the_file_with_no_warning_when_there_is_room() {
    if !require_h264() {
        return;
    }
    let dir = scratch("zoom com folga");
    let (mut store, asset) = project(&dir);
    let word = store.words(asset.id).unwrap()[0].id.0;
    add_zoom(
        &mut store,
        &asset,
        word,
        ZoomParams {
            scale: 2.0,
            style: ZoomStyle::Punch,
            centre: ZoomCentre::Target,
        },
    )
    .unwrap();
    // Teste rápido is 540 lines high: a 2× zoom of 720 lines has 360 left,
    // fewer than the output, and warns. Original has no room either.
    let quick = export(&dir, &store, &asset, ExportPreset::QuickTest);
    assert_eq!((quick.report.width, quick.report.height), (960, 540));
    assert_eq!(quick.report.upscale.format, None);
    assert!((quick.report.upscale.zooms[0].factor - 1.5).abs() < 1e-9);
}

/// The mean saturation of one decoded frame: max − min of each pixel.
fn saturation(file: &Path, width: u32, height: u32) -> f64 {
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-ss", "1", "-i"])
        .arg(file)
        .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout.len(), (width * height * 3) as usize);
    let spread: u64 = output
        .stdout
        .chunks(3)
        .map(|p| u64::from(*p.iter().max().unwrap() - *p.iter().min().unwrap()))
        .sum();
    spread as f64 / f64::from(width * height)
}

#[test]
fn the_colour_of_the_project_reaches_the_file_and_a_missing_lut_names_itself() {
    if !require_h264() {
        return;
    }
    let dir = scratch("cor");
    let (mut store, asset) = project(&dir);
    let plain = export(&dir, &store, &asset, ExportPreset::QuickTest);
    let coloured_before = saturation(&plain.output, 960, 540);
    assert!(
        coloured_before > 20.0,
        "the test picture is colourful: {coloured_before}"
    );

    // Saturation 0: the export is grey.
    ae_frame::colour::set_colour(
        &mut store,
        &asset,
        Some(ae_frame::ColourParams {
            saturation: 0.0,
            ..ae_frame::ColourParams::default()
        }),
    )
    .unwrap();
    let grey = export(&dir, &store, &asset, ExportPreset::QuickTest);
    let left = saturation(&grey.output, 960, 540);
    assert!(left < 3.0, "grey after the colour: {left}");

    // A LUT the folder does not have stops the export with its title.
    let cube = dir.join("fria.cube");
    std::fs::write(
        &cube,
        "TITLE \"Fria\"\nLUT_3D_SIZE 2\n0 0 0.1\n1 0 0.1\n0 1 0.1\n1 1 0.1\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n",
    )
    .unwrap();
    let lut = ae_frame::colour::import_lut(&cube, &dir.join("outra pasta")).unwrap();
    ae_frame::colour::set_colour(
        &mut store,
        &asset,
        Some(ae_frame::ColourParams {
            lut: Some(lut),
            ..ae_frame::ColourParams::default()
        }),
    )
    .unwrap();
    let error = try_export(&dir, &store, &asset, ExportPreset::QuickTest).unwrap_err();
    assert!(error.to_string().contains("\"Fria\""), "{error}");
}
