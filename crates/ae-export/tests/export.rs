//! Exports real files with the `ffmpeg` from PATH.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use ae_core::ops::SourceRange;
use ae_core::time::{Micros, Rational};
use ae_core::timemap::TimeMap;
use ae_export::{
    export_edited, export_unedited, validate_export, Edits, ExpectedOutput, ExportError,
    ExportRequest,
};
use ae_media::{
    available_h264_encoders, classify, decode_mono_f32, probe, H264Encoder, MediaError,
    RunningFfmpeg,
};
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

fn ms(start: i64, end: i64) -> SourceRange {
    SourceRange::new(Micros::from_millis(start), Micros::from_millis(end))
}

/// Root mean square of `[start, end)` milliseconds of 16 kHz audio.
fn rms(samples: &[f32], start: usize, end: usize) -> f32 {
    let piece = &samples[start * 16..end * 16];
    (piece.iter().map(|sample| sample * sample).sum::<f32>() / piece.len() as f32).sqrt()
}

#[test]
fn exports_with_cuts_and_gains() {
    let Some(encoders) = encoders() else { return };
    let input = source("fonte com cortes.mp4");
    let info = probe(ffprobe(), &input).unwrap();
    let flags = classify(&info, &input);
    let output = scratch("exportado com cortes.mp4");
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

    // 3 s at 25 fps. Cut 0.4-1.0 s and 2.0-2.4 s: frames 0-10, 25-50 and
    // 60-75 stay, 50 frames, exactly 2 s. Turn 1.2-1.5 s down by 20 dB.
    let cuts = TimeMap::from_cuts(Micros::from_millis(3000), &[ms(400, 1000), ms(2000, 2400)]);
    let gains = [(ms(1200, 1500), -2000)];
    let mut last = 0.0;
    let report = export_edited(
        &request,
        &Edits {
            cuts: &cuts,
            gains: &gains,
        },
        &CancelToken::new(),
        |fraction| last = fraction,
    )
    .unwrap();
    assert_eq!(report.duration, Micros::from_millis(2000));
    assert_eq!((report.width, report.height), (360, 640));
    assert!(last > 0.5, "last progress {last}");
    // Neither the temporary file nor the graph is left behind.
    assert!(!scratch("exportado com cortes.mp4.part").exists());
    assert!(!scratch("exportado com cortes.mp4.graph.txt").exists());

    let exported = probe(ffprobe(), &output).unwrap();
    let video = exported.video.unwrap();
    assert_eq!(
        (video.codec.as_str(), video.width, video.height),
        ("h264", 360, 640)
    );
    let frame = 40_000;
    assert!(
        (video.duration.unwrap() - Micros::from_millis(2000))
            .0
            .abs()
            <= frame
    );
    assert!((exported.duration - Micros::from_millis(2000)).0.abs() <= frame);
    assert_eq!(exported.audio.len(), 1);

    // The sound: the tone plays at full level, except where the gain applies.
    // Source 1.2-1.5 s is output 0.6-0.9 s (0.6 s were cut before it).
    let samples = decode_mono_f32(ffmpeg(), &output, 0, 16_000).unwrap();
    assert!(
        (samples.len() as i64 - 32_000).abs() <= 700,
        "{}",
        samples.len()
    );
    let full = rms(&samples, 100, 300);
    let quiet = rms(&samples, 650, 850);
    let after = rms(&samples, 1000, 1300);
    assert!(full > 0.05, "{full}");
    assert!((after / full - 1.0).abs() < 0.1, "{after} against {full}");
    // -20 dB is a tenth of the amplitude.
    assert!((quiet / full - 0.1).abs() < 0.03, "{quiet} against {full}");
    // The source is untouched.
    assert_eq!(probe(ffprobe(), &input).unwrap(), info);
}

#[test]
fn edits_that_change_nothing_or_remove_everything() {
    let Some(encoders) = encoders() else { return };
    let input = source("fonte sem edição.mp4");
    let info = probe(ffprobe(), &input).unwrap();
    let flags = classify(&info, &input);
    let output = scratch("sem edição.mp4");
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

    // No cuts, no gains: the plain export, with the length of the source.
    let whole = TimeMap::identity(info.duration);
    let report = export_edited(
        &request,
        &Edits {
            cuts: &whole,
            gains: &[],
        },
        &CancelToken::new(),
        |_| {},
    )
    .unwrap();
    assert_eq!(report.duration, info.duration);
    assert!(output.is_file());
    std::fs::remove_file(&output).unwrap();

    // Everything cut: an error, and no file.
    let nothing = TimeMap::from_cuts(
        info.duration,
        &[SourceRange::new(Micros::ZERO, info.duration)],
    );
    let result = export_edited(
        &request,
        &Edits {
            cuts: &nothing,
            gains: &[],
        },
        &CancelToken::new(),
        |_| {},
    );
    assert!(
        matches!(result, Err(ExportError::NothingToExport)),
        "{result:?}"
    );
    assert!(!output.exists());
}

/// A file whose picture really stops before its sound: the whole file has
/// the expected length, and only the check of the video stream tells.
#[test]
fn a_picture_cut_short_is_rejected() {
    let Some(encoders) = encoders() else { return };
    let truncated = scratch("vídeo truncado.mp4");
    let make: Vec<&OsStr> = [
        OsStr::new("-y"),
        OsStr::new("-f"),
        OsStr::new("lavfi"),
        OsStr::new("-t"),
        OsStr::new("1.5"),
        OsStr::new("-i"),
        OsStr::new("testsrc2=size=320x240:rate=25"),
        OsStr::new("-f"),
        OsStr::new("lavfi"),
        OsStr::new("-t"),
        OsStr::new("2"),
        OsStr::new("-i"),
        OsStr::new("sine=frequency=440:sample_rate=48000"),
        OsStr::new("-c:v"),
        OsStr::new(encoders[0].ffmpeg_name()),
        OsStr::new("-b:v"),
        OsStr::new("500k"),
        OsStr::new("-c:a"),
        OsStr::new("aac"),
        truncated.as_os_str(),
    ]
    .to_vec();
    run(&make);

    let expected = ExpectedOutput {
        width: 320,
        height: 240,
        frame_rate: Rational::new(25, 1).unwrap(),
        duration: Micros(2_000_000),
        video_duration: Some(Micros(2_000_000)),
        has_audio: true,
    };
    match validate_export(ffmpeg(), ffprobe(), &truncated, &expected) {
        Err(ExportError::Validation(message)) => {
            assert!(message.contains("video duration"), "{message}");
        }
        other => panic!("expected a validation error, got {other:?}"),
    }
}

/// Matroska records the length of each stream in a tag, not in the field
/// most containers use: an export from such a source is checked all the same.
#[test]
fn a_matroska_source_has_its_video_length_checked() {
    let source = scratch("fonte.mkv");
    let make: Vec<&OsStr> = [
        OsStr::new("-y"),
        OsStr::new("-f"),
        OsStr::new("lavfi"),
        OsStr::new("-i"),
        OsStr::new("testsrc2=size=320x240:rate=25:duration=2"),
        OsStr::new("-f"),
        OsStr::new("lavfi"),
        OsStr::new("-i"),
        OsStr::new("sine=frequency=440:sample_rate=48000:duration=3"),
        OsStr::new("-c:v"),
        OsStr::new("ffv1"),
        OsStr::new("-c:a"),
        OsStr::new("pcm_s16le"),
        source.as_os_str(),
    ]
    .to_vec();
    run(&make);
    let info = probe(ffprobe(), &source).unwrap();
    // Two seconds of picture in a file of three.
    assert_eq!(info.video.unwrap().duration, Some(Micros(2_000_000)));
    assert!((info.duration - Micros(3_000_000)).0.abs() < 50_000);
}
