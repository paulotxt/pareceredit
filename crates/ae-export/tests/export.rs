//! Exports real files with the `ffmpeg` from PATH.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use ae_core::time::{Micros, Rational};
use ae_export::{export_unedited, validate_export, ExpectedOutput, ExportError, ExportRequest};
use ae_media::{available_h264_encoders, classify, probe, H264Encoder, MediaError, RunningFfmpeg};
use ae_tasks::CancelToken;

fn ffmpeg() -> &'static Path {
    Path::new("ffmpeg")
}

fn ffprobe() -> &'static Path {
    Path::new("ffprobe")
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("export")
        .join("ação e exportação");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn run(args: &[&OsStr]) {
    RunningFfmpeg::spawn(ffmpeg(), args)
        .unwrap()
        .wait(&CancelToken::new(), |_| {})
        .unwrap();
}

/// 3 s, 640x360 stored, displayed rotated, 25 fps, with audio.
fn source(name: &str) -> PathBuf {
    let upright = scratch(&format!("sem rotação {name}"));
    let media = scratch(name);
    let encode = [
        "-y",
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=640x360:rate=25",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:sample_rate=44100",
        "-t",
        "3",
        "-c:v",
        "mpeg4",
        "-q:v",
        "5",
        "-c:a",
        "aac",
    ];
    let mut args: Vec<&OsStr> = encode.iter().map(OsStr::new).collect();
    args.push(upright.as_os_str());
    run(&args);
    let rotate: [&OsStr; 8] = [
        "-y".as_ref(),
        "-display_rotation".as_ref(),
        "90".as_ref(),
        "-i".as_ref(),
        upright.as_os_str(),
        "-c".as_ref(),
        "copy".as_ref(),
        media.as_os_str(),
    ];
    run(&rotate);
    media
}

fn encoders() -> Option<Vec<H264Encoder>> {
    let encoders = available_h264_encoders(ffmpeg());
    if encoders.is_empty() {
        // Machines without any distributable H.264 encoder (some CI images).
        eprintln!("skipped: no H.264 encoder available");
        return None;
    }
    Some(encoders)
}

#[test]
fn exports_a_validated_upright_file() {
    let Some(encoders) = encoders() else { return };
    let input = source("fonte.mp4");
    let info = probe(ffprobe(), &input).unwrap();
    let flags = classify(&info, &input);
    let output = scratch("exportado.mp4");
    let _ = std::fs::remove_file(&output);
    let request = ExportRequest {
        ffmpeg: ffmpeg(),
        ffprobe: ffprobe(),
        input: &input,
        output: &output,
        info: &info,
        flags: &flags,
        voice_track: 0,
        encoders: &encoders,
    };
    let mut last = 0.0;
    let report =
        export_unedited(&request, &CancelToken::new(), |fraction| last = fraction).unwrap();

    assert_eq!((report.width, report.height), (360, 640));
    assert_eq!(report.frame_rate, Rational::new(25, 1).unwrap());
    assert!(last > 0.5, "last progress {last}");
    assert!(!scratch("exportado.mp4.part").exists());

    let exported = probe(ffprobe(), &output).unwrap();
    let video = exported.video.unwrap();
    assert_eq!(
        (
            video.codec.as_str(),
            video.width,
            video.height,
            video.rotation
        ),
        ("h264", 360, 640, 0)
    );
    assert_eq!(exported.audio.len(), 1);
    assert_eq!(exported.audio[0].sample_rate, 48_000);
    // The source is untouched.
    assert_eq!(probe(ffprobe(), &input).unwrap(), info);
}

#[test]
fn never_overwrites_the_source() {
    let input = source("fonte protegida.mp4");
    let before = std::fs::read(&input).unwrap();
    let info = probe(ffprobe(), &input).unwrap();
    let flags = classify(&info, &input);
    // Same file through a different spelling of the path.
    let output = input
        .parent()
        .unwrap()
        .join(".")
        .join("FONTE PROTEGIDA.mp4");
    let request = ExportRequest {
        ffmpeg: ffmpeg(),
        ffprobe: ffprobe(),
        input: &input,
        output: &output,
        info: &info,
        flags: &flags,
        voice_track: 0,
        encoders: &[H264Encoder::MediaFoundation],
    };
    let result = export_unedited(&request, &CancelToken::new(), |_| {});
    if cfg!(windows) {
        assert!(
            matches!(result, Err(ExportError::WouldOverwriteSource)),
            "{result:?}"
        );
    }
    assert_eq!(std::fs::read(&input).unwrap(), before);
}

#[test]
fn a_failed_export_leaves_no_file() {
    let input = source("fonte sem encoder.mp4");
    let info = probe(ffprobe(), &input).unwrap();
    let flags = classify(&info, &input);
    let output = scratch("não deve existir.mp4");
    let request = ExportRequest {
        ffmpeg: ffmpeg(),
        ffprobe: ffprobe(),
        input: &input,
        output: &output,
        info: &info,
        flags: &flags,
        voice_track: 0,
        encoders: &[],
    };
    let result = export_unedited(&request, &CancelToken::new(), |_| {});
    assert!(
        matches!(result, Err(ExportError::Media(MediaError::NoEncoder))),
        "{result:?}"
    );
    assert!(!output.exists());
}

#[test]
fn validation_rejects_wrong_files() {
    let file = scratch("para validar.mp4");
    let make = [
        "-y",
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=320x240:rate=25",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:sample_rate=48000",
        "-t",
        "2",
        "-c:v",
        "mpeg4",
        "-c:a",
        "aac",
    ];
    let mut args: Vec<&OsStr> = make.iter().map(OsStr::new).collect();
    args.push(file.as_os_str());
    run(&args);

    let expected = ExpectedOutput {
        width: 320,
        height: 240,
        frame_rate: Rational::new(25, 1).unwrap(),
        duration: Micros(2_000_000),
        video_duration: Some(Micros(2_000_000)),
        has_audio: true,
    };
    let check =
        |expected: ExpectedOutput| match validate_export(ffmpeg(), ffprobe(), &file, &expected) {
            Err(ExportError::Validation(message)) => message,
            other => panic!("expected a validation error, got {other:?}"),
        };
    // The file is MPEG-4 Part 2, not H.264.
    assert!(check(expected).contains("codec"));

    // An H.264 copy passes with the right expectations and fails with each wrong one.
    let Some(encoders) = encoders() else { return };
    let good = scratch("validado.mp4");
    let h264: Vec<&OsStr> = [
        OsStr::new("-y"),
        OsStr::new("-i"),
        file.as_os_str(),
        OsStr::new("-c:v"),
        OsStr::new(encoders[0].ffmpeg_name()),
        OsStr::new("-b:v"),
        OsStr::new("500k"),
        OsStr::new("-c:a"),
        OsStr::new("copy"),
        good.as_os_str(),
    ]
    .to_vec();
    run(&h264);
    validate_export(ffmpeg(), ffprobe(), &good, &expected).unwrap();
    let wrong =
        |expected: ExpectedOutput| match validate_export(ffmpeg(), ffprobe(), &good, &expected) {
            Err(ExportError::Validation(message)) => message,
            other => panic!("expected a validation error, got {other:?}"),
        };
    assert!(wrong(ExpectedOutput {
        width: 640,
        ..expected
    })
    .contains("picture"));
    assert!(wrong(ExpectedOutput {
        frame_rate: Rational::new(30, 1).unwrap(),
        ..expected
    })
    .contains("frame rate"));
    assert!(wrong(ExpectedOutput {
        duration: Micros(2_500_000),
        ..expected
    })
    .contains("duration"));
    // The whole file has the right length, the picture alone does not.
    assert!(wrong(ExpectedOutput {
        video_duration: Some(Micros(1_500_000)),
        ..expected
    })
    .contains("video duration"));
    assert!(wrong(ExpectedOutput {
        has_audio: false,
        ..expected
    })
    .contains("audio"));
}
