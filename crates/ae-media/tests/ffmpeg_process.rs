//! Runs the real `ffmpeg` from PATH. Uses only lavfi sources, so it needs no
//! fixture files.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ae_core::time::Micros;
use ae_media::{decode_mono_f32, FfmpegErrorKind, MediaError, RunningFfmpeg};
use ae_tasks::CancelToken;

fn ffmpeg() -> &'static Path {
    Path::new("ffmpeg")
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("ffmpeg_process");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

#[test]
fn reports_progress_until_the_end() {
    let args = [
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=320x240:rate=30",
        "-t",
        "3",
        "-f",
        "null",
        "-",
    ];
    let mut reports = Vec::new();
    RunningFfmpeg::spawn(ffmpeg(), args)
        .unwrap()
        .wait(&CancelToken::new(), |progress| reports.push(progress))
        .unwrap();

    let last = reports.last().expect("at least one progress report");
    assert_eq!(last.frame, 90);
    assert!(
        last.out_time >= Micros(2_900_000) && last.out_time <= Micros(3_000_000),
        "{last:?}"
    );
    assert!(reports
        .windows(2)
        .all(|pair| pair[0].out_time <= pair[1].out_time));
}

#[test]
fn cancel_stops_ffmpeg_within_a_second() {
    let output = scratch("cancelled.mp4");
    let args = [
        "-y",
        "-re",
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=320x240:rate=30",
        "-t",
        "600",
        "-c:v",
        "mpeg4",
    ];
    let mut args: Vec<&std::ffi::OsStr> = args.iter().map(std::ffi::OsStr::new).collect();
    args.push(output.as_os_str());

    let cancel = CancelToken::new();
    let mut cancelled_at = None;
    let result = RunningFfmpeg::spawn(ffmpeg(), args)
        .unwrap()
        .wait(&cancel, |_| {
            if cancelled_at.is_none() {
                cancel.cancel();
                cancelled_at = Some(Instant::now());
            }
        });

    assert!(matches!(result, Err(MediaError::Cancelled)), "{result:?}");
    let elapsed = cancelled_at
        .expect("ffmpeg reported progress before the cancel")
        .elapsed();
    assert!(elapsed < Duration::from_secs(1), "cancel took {elapsed:?}");
    // The process is gone, so nothing holds the partial file open any more.
    std::fs::remove_file(&output).unwrap();
}

#[test]
fn missing_input_is_classified() {
    let missing = scratch("ação e vídeos não existe.mp4");
    let args = [
        "-i".as_ref(),
        missing.as_os_str(),
        "-f".as_ref(),
        "null".as_ref(),
        "-".as_ref(),
    ];
    let result = RunningFfmpeg::spawn(ffmpeg(), args)
        .unwrap()
        .wait(&CancelToken::new(), |_| {});
    match result {
        Err(MediaError::Ffmpeg { kind, .. }) => assert_eq!(kind, FfmpegErrorKind::InputNotFound),
        other => panic!("unexpected result: {other:?}"),
    }
}

#[test]
fn unknown_encoder_is_classified() {
    let args = [
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=320x240:rate=30",
        "-t",
        "1",
        "-c:v",
        "encoder_that_does_not_exist",
        "-f",
        "null",
        "-",
    ];
    let result = RunningFfmpeg::spawn(ffmpeg(), args)
        .unwrap()
        .wait(&CancelToken::new(), |_| {});
    match result {
        Err(MediaError::Ffmpeg { kind, .. }) => {
            assert_eq!(kind, FfmpegErrorKind::EncoderUnavailable)
        }
        other => panic!("unexpected result: {other:?}"),
    }
}

#[test]
fn missing_program_is_a_spawn_error() {
    let result = RunningFfmpeg::spawn(Path::new("ffmpeg-that-is-not-installed"), ["-version"]);
    assert!(matches!(result, Err(MediaError::Spawn { .. })));
}

#[test]
fn decodes_audio_from_a_path_with_accents_and_spaces() {
    let dir = scratch("ação e vídeos");
    std::fs::create_dir_all(&dir).unwrap();
    let media = dir.join("tom de teste.wav");
    let args = [
        "-y",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:sample_rate=48000:duration=2",
    ];
    let mut args: Vec<&std::ffi::OsStr> = args.iter().map(std::ffi::OsStr::new).collect();
    args.push(media.as_os_str());
    RunningFfmpeg::spawn(ffmpeg(), args)
        .unwrap()
        .wait(&CancelToken::new(), |_| {})
        .unwrap();

    let pcm = decode_mono_f32(ffmpeg(), &media, 0, 16_000).unwrap();
    assert_eq!(pcm.len(), 32_000);
    let peak = pcm.iter().fold(0f32, |peak, sample| peak.max(sample.abs()));
    assert!(peak > 0.05 && peak <= 1.0, "peak {peak}");
}

#[test]
fn decoding_a_missing_file_is_classified() {
    let result = decode_mono_f32(ffmpeg(), &scratch("não existe.wav"), 0, 16_000);
    match result {
        Err(MediaError::Ffmpeg { kind, .. }) => assert_eq!(kind, FfmpegErrorKind::InputNotFound),
        other => panic!("unexpected result: {other:?}"),
    }
}

#[test]
fn probes_a_generated_file_in_a_path_with_accents() {
    let dir = scratch("ação e vídeos");
    std::fs::create_dir_all(&dir).unwrap();
    let media = dir.join("sondagem ç.mp4");
    let args = [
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
        "-metadata:s:v:0",
        "rotate=90",
    ];
    let mut args: Vec<&std::ffi::OsStr> = args.iter().map(std::ffi::OsStr::new).collect();
    args.push(media.as_os_str());
    RunningFfmpeg::spawn(ffmpeg(), args)
        .unwrap()
        .wait(&CancelToken::new(), |_| {})
        .unwrap();

    let info = ae_media::probe(Path::new("ffprobe"), &media).unwrap();
    let video = info.video.as_ref().unwrap();
    assert_eq!((video.width, video.height), (320, 240));
    assert_eq!(video.frame_rate, ae_core::time::Rational::new(25, 1).ok());
    assert_eq!(info.audio.len(), 1);
    assert_eq!(info.audio[0].sample_rate, 48_000);
    assert!(
        (1_900_000..=2_100_000).contains(&info.duration.0),
        "{:?}",
        info.duration
    );

    let flags = ae_media::classify(&info, &media);
    assert!(!flags.vfr && flags.hdr.is_none() && !flags.multi_audio && !flags.cloud_only);
}

#[test]
fn probing_a_missing_file_is_classified() {
    let result = ae_media::probe(Path::new("ffprobe"), &scratch("não existe.mp4"));
    match result {
        Err(MediaError::Ffmpeg { kind, .. }) => assert_eq!(kind, FfmpegErrorKind::InputNotFound),
        other => panic!("unexpected result: {other:?}"),
    }
}
