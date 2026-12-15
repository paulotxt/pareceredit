//! S7-A4 through a real export: effects placed on words, one disabled, one
//! replaced, one deleted, a cut before them; the exported sound is measured
//! with FFmpeg's `astats` in the window of each effect.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use ae_core::ops::SourceRange;
use ae_core::time::Micros;
use ae_core::words::{Word, WordId};
use ae_cuts::accepted_cuts;
use ae_effects::bus::{encode_flac, Bank};
use ae_effects::ensure_builtin;
use ae_effects::project::{add_effect, delete_effect, project, replace_sound, set_enabled, Place};
use ae_export::{export_edited, Edits, ExportRequest, ExportSettings};
use ae_media::{available_h264_encoders, classify, probe};
use ae_store::{Change, NewAsset, ProjectStore, TranscriptInfo, TranscriptRecord};
use ae_tasks::CancelToken;

fn dir() -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("effects-export")
        .join("ação e efeitos");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// RMS level in dBFS of `[start, end)` seconds of the sound of `file`.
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
    let line = text
        .lines()
        .find(|line| line.contains("RMS level dB:"))
        .unwrap_or_else(|| panic!("no astats in {text}"));
    let value = line.rsplit(':').next().unwrap().trim();
    if value == "-inf" {
        f64::NEG_INFINITY
    } else {
        value.parse().unwrap()
    }
}

#[test]
fn a_disabled_a_replaced_and_a_deleted_effect_in_a_real_export() {
    let encoders = available_h264_encoders(Path::new("ffmpeg"));
    if encoders.is_empty() {
        // The acceptance run sets it: there a skip would count as a pass.
        assert!(
            std::env::var_os("AE_REQUIRE_H264").is_none(),
            "no H.264 encoder available, and AE_REQUIRE_H264 asks for a real export"
        );
        eprintln!("skipped: no H.264 encoder available");
        return;
    }
    let dir = dir();
    // Ten seconds of picture with a silent sound track.
    let source = dir.join("fonte silenciosa.mp4");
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
            "anullsrc=r=48000:cl=stereo",
            "-t",
            "10",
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
            fast_hash: "hash",
            probe: &info,
            flags,
        })
        .unwrap();
    let words: Vec<Word> = (0..10)
        .map(|index| Word {
            id: WordId(0),
            asset_id: asset.id,
            text: format!("p{index}"),
            heard: format!("p{index}"),
            start: Micros(index * 1_000_000),
            end: Micros(index * 1_000_000 + 600_000),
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
    let words = store.words(asset.id).unwrap();
    for (index, sound) in [(1, "pop-1"), (5, "pop-2"), (8, "transition-1")] {
        add_effect(
            &mut store,
            &asset,
            Place::Word(words[index].id.0),
            sound,
            0.0,
        )
        .unwrap();
    }
    let ids: Vec<_> = store
        .operations(Some(asset.id))
        .unwrap()
        .iter()
        .map(|op| op.id)
        .collect();
    set_enabled(&mut store, &asset, ids[0], false).unwrap();
    replace_sound(&mut store, &asset, ids[1], "whoosh-1").unwrap();
    delete_effect(&mut store, &asset, ids[2]).unwrap();
    // A second cut out before the effects: they move one second earlier.
    store
        .apply(
            "cuts.range",
            vec![Change::Insert {
                op: ae_core::ops::Operation {
                    id: ae_core::ops::OpId(0),
                    kind: ae_core::ops::OpKind::Cut,
                    anchor: ae_core::ops::Anchor::Source {
                        asset_id: asset.id,
                        at: Micros(200_000),
                    },
                    range: SourceRange::new(Micros(200_000), Micros(800_000)),
                    params: serde_json::json!({ "reason": "range" }),
                    origin: ae_core::ops::Origin::Manual,
                    state: ae_core::ops::OpState::Accepted,
                    pinned: true,
                    confidence: None,
                    revision: 0,
                },
            }],
        )
        .unwrap();

    let library: HashMap<String, PathBuf> = ensure_builtin(&dir.join("biblioteca"))
        .unwrap()
        .into_iter()
        .map(|sound| (sound.id, sound.path))
        .collect();
    let bank = Bank::load(&library).unwrap();
    let operations = store.operations(Some(asset.id)).unwrap();
    let effects = project(
        &store.words(asset.id).unwrap(),
        &operations,
        info.duration,
        &bank.durations(),
    )
    .unwrap();
    let cuts = accepted_cuts(&operations, info.duration);
    let bus = dir.join("efeitos.flac");
    encode_flac(
        Path::new("ffmpeg"),
        &effects,
        &bank,
        cuts.output_duration().0,
        &bus,
        &CancelToken::new(),
    )
    .unwrap();

    let output = dir.join("exportado com efeitos.mp4");
    let request = ExportRequest {
        ffmpeg: Path::new("ffmpeg"),
        ffprobe: Path::new("ffprobe"),
        input: &source,
        output: &output,
        info: &info,
        flags: &flags,
        voice_track: 0,
        encoders: &encoders,
        settings: ExportSettings::default(),
    };
    let edits = Edits {
        framing: None,
        cuts: &cuts,
        gains: &[],
        subtitles: None,
        sound: None,
        voice: None,
        effects: Some(&bus),
        overlays: &[],
        bumpers: Default::default(),
    };
    export_edited(&request, &edits, &CancelToken::new(), |_| {}).unwrap();

    // Word 1 (disabled) is at 0.4 s of the output, word 5 (replaced) at
    // 4.4 s, word 8 (deleted) at 7.4 s.
    let whoosh = bank.durations()["whoosh-1"] as f64 / 1e6;
    let disabled = rms_db(&output, 0.4, 1.0);
    let replaced = rms_db(&output, 4.4, 4.4 + whoosh);
    let deleted = rms_db(&output, 7.4, 8.4);
    eprintln!("disabled {disabled} dB, replaced {replaced} dB, deleted {deleted} dB");
    assert!(disabled < -80.0, "{disabled}");
    assert!(deleted < -80.0, "{deleted}");
    // The library is at -18 LUFS; its RMS over the sound is near that.
    assert!(replaced > -30.0, "{replaced}");
}
