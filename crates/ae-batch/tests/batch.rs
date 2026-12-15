//! S5-A3 in small: a recipe applied to a folder exports every good file,
//! validated, and a damaged file fails alone, with a useful message.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use ae_audio::chain::{AudioPreset, VoiceChain};
use ae_batch::{run_batch, Environment, FileStatus, Recipe, Steps};
use ae_export::{ExportPreset, ExportSettings};
use ae_media::{available_h264_encoders, RunningFfmpeg};
use ae_tasks::CancelToken;
use ae_transcribe::ModelStore;

fn ffmpeg() -> &'static Path {
    Path::new("ffmpeg")
}

fn scratch() -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("lote");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("vídeos de entrada")).unwrap();
    dir
}

/// 2 s of picture and a tone, with the index at the front of the file.
fn source(path: &Path, hz: u32) {
    let tone = format!("sine=frequency={hz}:sample_rate=48000");
    let fixed = [
        "-y",
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=320x240:rate=25",
        "-f",
        "lavfi",
        "-i",
        tone.as_str(),
        "-t",
        "2",
        "-c:v",
        "mpeg4",
        "-q:v",
        "5",
        "-c:a",
        "aac",
        "-movflags",
        "+faststart",
    ];
    let args: Vec<&OsStr> = fixed
        .iter()
        .map(OsStr::new)
        .chain([path.as_os_str()])
        .collect();
    RunningFfmpeg::spawn(ffmpeg(), args)
        .unwrap()
        .wait(&CancelToken::new(), |_| {})
        .unwrap();
}

#[test]
fn a_damaged_file_fails_alone() {
    let encoders = available_h264_encoders(ffmpeg());
    if encoders.is_empty() {
        eprintln!("skipped: no H.264 encoder available");
        return;
    }
    let dir = scratch();
    let inputs = dir.join("vídeos de entrada");
    source(&inputs.join("primeiro.mp4"), 440);
    source(&inputs.join("segundo com acentuação.mp4"), 660);
    // Same name as the first, in a folder inside: its own export.
    std::fs::create_dir_all(inputs.join("mais")).unwrap();
    source(&inputs.join("mais").join("primeiro.mp4"), 330);
    source(&dir.join("inteiro.mp4"), 550);
    // Cut short: the header says 2 s, the data stops early.
    let whole = std::fs::read(dir.join("inteiro.mp4")).unwrap();
    std::fs::write(inputs.join("cortado.mp4"), &whole[..whole.len() / 4]).unwrap();

    let recipe = Recipe::new(
        "Voz natural",
        Steps {
            audio: Some(VoiceChain {
                preset: AudioPreset::NaturalVoice,
                denoise_db: 0,
                target_lufs: None,
            }),
            ..Steps::default()
        },
        ExportSettings {
            preset: ExportPreset::QuickTest,
            ..ExportSettings::default()
        },
    )
    .unwrap();
    let models = ModelStore::new(dir.join("modelos"));
    let env = Environment {
        ffmpeg: ffmpeg(),
        ffprobe: Path::new("ffprobe"),
        cache: &dir.join("cache"),
        models: &models,
        fonts: &[],
        encoders: &encoders,
        use_gpu: false,
        sounds: &ae_effects::Catalog::default(),
        luts: &dir.join("luts"),
    };
    let output = inputs.join("editados");
    let mut heard = Vec::new();
    let report = run_batch(
        std::slice::from_ref(&inputs),
        &recipe,
        &output,
        &env,
        &CancelToken::new(),
        |index, total, file| heard.push((index, total, file.status)),
    )
    .unwrap();

    assert_eq!((report.done, report.failed, report.cancelled), (3, 1, 0));
    assert_eq!(heard.len(), 4);
    let mut outputs: Vec<_> = report
        .files
        .iter()
        .filter_map(|file| file.output.clone())
        .collect();
    outputs.sort();
    outputs.dedup();
    assert_eq!(outputs.len(), 3, "{outputs:?}");
    let failed = report
        .files
        .iter()
        .find(|file| file.status == FileStatus::Failed)
        .unwrap();
    assert!(failed.input.ends_with("cortado.mp4"));
    let message = failed.error.as_deref().unwrap();
    assert!(message.contains("cut short or damaged"), "{message}");
    assert_eq!(failed.failure, Some(ae_batch::Failure::Truncated));
    for file in report
        .files
        .iter()
        .filter(|file| file.status == FileStatus::Done)
    {
        let exported = file.output.as_ref().unwrap();
        assert!(exported.is_file());
        assert!(exported.starts_with(&output));
    }
    assert!(report.report.is_file());
    assert!(report.project.is_file());

    // A second run reuses the project and leaves the exports alone.
    let again = run_batch(
        &[inputs],
        &recipe,
        &output,
        &env,
        &CancelToken::new(),
        |_, _, _| {},
    )
    .unwrap();
    assert_eq!(again.files.len(), 4);
    assert_eq!(again.done, 3);
}

#[test]
fn a_cancelled_batch_reports_the_files_it_did_not_finish() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("lote-cancelado");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    source(&dir.join("um.mp4"), 440);
    source(&dir.join("dois.mp4"), 660);
    let recipe = Recipe::new(
        "Qualquer",
        Steps {
            audio: Some(VoiceChain::default()),
            ..Steps::default()
        },
        ExportSettings::default(),
    )
    .unwrap();
    let models = ModelStore::new(dir.join("modelos"));
    let env = Environment {
        ffmpeg: ffmpeg(),
        ffprobe: Path::new("ffprobe"),
        cache: &dir.join("cache"),
        models: &models,
        fonts: &[],
        encoders: &[],
        use_gpu: false,
        sounds: &ae_effects::Catalog::default(),
        luts: &dir.join("luts"),
    };
    let cancel = CancelToken::new();
    cancel.cancel();
    let report = run_batch(
        std::slice::from_ref(&dir),
        &recipe,
        &dir.join("saída"),
        &env,
        &cancel,
        |_, _, _| {},
    )
    .unwrap();
    assert_eq!((report.done, report.failed, report.cancelled), (0, 0, 2));
}
