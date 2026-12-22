//! S8-A2, the test of the two anchors (ADR 0019, item 20): a B-roll
//! anchored on the timeline stays in place when the cuts change, while a
//! subtitle anchored on the speech moves with its word. Checked in the
//! model and in a real export.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use ae_batch::{export_asset, Environment};
use ae_captions::{captions, set_template};
use ae_core::ops::SourceRange;
use ae_core::project::MediaAsset;
use ae_core::time::Micros;
use ae_core::words::{Word, WordId};
use ae_effects::Catalog;
use ae_export::{ExportPreset, ExportSettings};
use ae_media::{available_h264_encoders, classify, probe};
use ae_store::{fast_hash, Change, NewAsset, ProjectStore, TranscriptInfo, TranscriptRecord};
use ae_tasks::CancelToken;
use ae_tracks::overlay::{add_overlay, overlays};
use ae_transcribe::ModelStore;

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("âncoras ação")
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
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

/// The colour of the pixel at fractions `x`, `y` of the frame of `file` at
/// `at_ms`.
fn colour_at(file: &Path, at_ms: i64, x: f32, y: f32) -> [u8; 3] {
    let info = probe(Path::new("ffprobe"), file).unwrap();
    let (width, height) = info.video.unwrap().display_size();
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-ss"])
        .arg(format!("{}.{:03}", at_ms / 1000, at_ms % 1000))
        .arg("-i")
        .arg(file)
        .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let (px, py) = ((x * width as f32) as usize, (y * height as f32) as usize);
    let i = (py * width as usize + px) * 3;
    [output.stdout[i], output.stdout[i + 1], output.stdout[i + 2]]
}

fn is_blue(colour: [u8; 3]) -> bool {
    colour[2] > 200 && colour[0] < 60 && colour[1] < 60
}

/// A project on 14 s of picture with one word a second ("p0" to "p13"),
/// subtitles on, and a blue B-roll of 3 s on the timeline at 10 s.
fn project(dir: &Path) -> (ProjectStore, MediaAsset) {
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
            "14",
            "-c:v",
            "mpeg4",
            "-c:a",
            "aac",
        ],
        &source,
    );
    let broll = dir.join("b-roll azul.mp4");
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "color=c=blue:s=320x240:r=25",
            "-t",
            "3",
            "-c:v",
            "mpeg4",
        ],
        &broll,
    );
    let info = probe(Path::new("ffprobe"), &source).unwrap();
    let flags = classify(&info, &source);
    let mut store = ProjectStore::create(&dir.join("projeto.autoedit"), "Âncoras", "test").unwrap();
    let asset = store
        .add_asset(NewAsset {
            original_path: &source.to_string_lossy(),
            fast_hash: &fast_hash(&source).unwrap(),
            probe: &info,
            flags,
        })
        .unwrap();
    let words: Vec<Word> = (0..14)
        .map(|index| Word {
            id: WordId(0),
            asset_id: asset.id,
            text: format!("p{index}."),
            heard: format!("p{index}."),
            start: Micros(index * 1_000_000 + 100_000),
            end: Micros(index * 1_000_000 + 700_000),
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
    set_template(
        &mut store,
        &asset,
        ae_subtitles::builtin_template("minimalista").unwrap(),
    )
    .unwrap();
    let file = ae_tracks::probe_file(Path::new("ffprobe"), &broll)
        .unwrap()
        .file;
    add_overlay(&mut store, &asset, file, 10_000_000).unwrap();
    (store, asset)
}

/// Where the B-roll starts and where the subtitle of the word "p12." starts,
/// in output time.
fn places(store: &ProjectStore, asset: &MediaAsset) -> (i64, i64) {
    let broll = overlays(&store.operations(Some(asset.id)).unwrap()).unwrap()[0].start_us;
    let scene = captions(store, asset).unwrap().unwrap().scene();
    let subtitle = scene
        .captions
        .iter()
        .find(|caption| {
            caption
                .lines
                .iter()
                .flatten()
                .any(|word| word.text == "p12.")
        })
        .unwrap();
    (broll, subtitle.start_us)
}

#[test]
fn a_b_roll_stays_on_the_timeline_while_a_subtitle_moves_with_its_word() {
    let dir = scratch("s8-a2");
    let (mut store, asset) = project(&dir);
    let (broll, subtitle) = places(&store, &asset);
    assert_eq!(broll, 10_000_000);
    assert_eq!(subtitle, 12_100_000);

    // Three seconds of the source cut before both.
    ae_cuts::cut_range(
        &mut store,
        &asset,
        SourceRange::new(Micros(2_000_000), Micros(5_000_000)),
    )
    .unwrap();
    let (broll, subtitle) = places(&store, &asset);
    assert_eq!(broll, 10_000_000, "the B-roll stays at 10 s");
    assert_eq!(subtitle, 9_100_000, "the subtitle comes 3 s earlier");

    if available_h264_encoders(Path::new("ffmpeg")).is_empty() {
        // The acceptance run sets it: there a skip would count as a pass.
        assert!(
            std::env::var_os("AE_REQUIRE_H264").is_none(),
            "no H.264 encoder available, and AE_REQUIRE_H264 asks for a real export"
        );
        eprintln!("skipped the export: no H.264 encoder available");
        return;
    }
    let encoders = available_h264_encoders(Path::new("ffmpeg"));
    let models = ModelStore::new(dir.join("modelos"));
    let sounds = Catalog::load(&dir.join("biblioteca"), &dir.join("importados")).unwrap();
    let fonts = ae_subtitles::builtin_fonts();
    let env = Environment {
        ffmpeg: Path::new("ffmpeg"),
        ffprobe: Path::new("ffprobe"),
        cache: &dir.join("cache"),
        models: &models,
        fonts: &fonts,
        encoders: &encoders,
        use_gpu: false,
        sounds: &sounds,
        luts: &dir.join("luts"),
    };
    let output = dir.join("exportado.mp4");
    export_asset(
        &store,
        &asset,
        &output,
        ExportSettings {
            preset: ExportPreset::QuickTest,
            ..ExportSettings::default()
        },
        &env,
        &CancelToken::new(),
        |_| {},
    )
    .unwrap();
    // Above the subtitles, which sit low in the picture. Before the B-roll
    // the point shows the source, whose bar there is yellow at 12.5 s of
    // the source; the middle of the picture is blue in the source itself
    // (ADR 0032, S18-T04 note on items 3 and 4).
    assert!(is_blue(colour_at(&output, 10_500, 0.5, 0.3)), "10.5 s");
    assert!(!is_blue(colour_at(&output, 9_500, 0.4, 0.3)), "9.5 s");
    assert!(is_blue(colour_at(&output, 10_900, 0.2, 0.2)), "10.9 s");
}
