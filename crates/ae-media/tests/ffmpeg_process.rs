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
    // The process is gone, so it no longer holds the partial file open. A
    // scanner may still have it for a moment, as on the CI runner.
    ae_media::retry_while_busy(|| std::fs::remove_file(&output)).unwrap();
}

/// FFmpeg behind a launcher that runs it as its own child, as the
/// Chocolatey shim of `ffmpeg.exe` does: cancelling must end the real
/// FFmpeg too, not only the launcher, or it keeps writing the file.
#[cfg(windows)]
#[test]
fn cancel_stops_ffmpeg_behind_a_launcher() {
    // The full path: the PATH that cmd.exe sees may not be the one this
    // process searched.
    let Some(real) = std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .map(|dir| dir.join("ffmpeg.exe"))
            .find(|exe| exe.is_file())
    }) else {
        eprintln!("skipped: no ffmpeg.exe in PATH");
        return;
    };
    let launcher = scratch("launcher.cmd");
    std::fs::write(&launcher, format!("@\"{}\" %*\r\n", real.display())).unwrap();
    let output = scratch("behind-launcher.mp4");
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
    let result = RunningFfmpeg::spawn(&launcher, args)
        .unwrap()
        .wait(&cancel, |_| cancel.cancel());
    assert!(matches!(result, Err(MediaError::Cancelled)), "{result:?}");
    // The tree is gone when the cancel returns; a scanner may still hold the
    // file for a moment (the CI runner), hence the retry. A surviving FFmpeg
    // would hold it for the whole 600 s and write it again after removal.
    ae_media::retry_while_busy(|| std::fs::remove_file(&output)).unwrap();
    std::thread::sleep(Duration::from_secs(1));
    assert!(!output.exists(), "FFmpeg kept running after the cancel");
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

/// A track that starts one second into the file must be decoded one second
/// into the samples: analyses place what they find on the picture by time.
#[test]
fn decoded_audio_keeps_its_place_in_the_file() {
    let media = scratch("áudio atrasado.mp4");
    let args = [
        "-y",
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=160x120:rate=25:duration=3",
        "-itsoffset",
        "1",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:sample_rate=48000:duration=2",
        "-c:v",
        "mpeg4",
        "-c:a",
        "aac",
    ];
    let mut args: Vec<&std::ffi::OsStr> = args.iter().map(std::ffi::OsStr::new).collect();
    args.push(media.as_os_str());
    RunningFfmpeg::spawn(ffmpeg(), args)
        .unwrap()
        .wait(&CancelToken::new(), |_| {})
        .unwrap();

    let pcm = decode_mono_f32(ffmpeg(), &media, 0, 16_000).unwrap();
    // Three seconds in all, the first of them silent.
    assert!((pcm.len() as i64 - 48_000).abs() < 800, "{}", pcm.len());
    let first_loud = pcm.iter().position(|sample| sample.abs() > 0.01).unwrap();
    assert!(
        (first_loud as i64 - 16_000).abs() < 400,
        "the tone starts at sample {first_loud}"
    );
    assert!(pcm[..15_000].iter().all(|sample| sample.abs() < 0.001));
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

fn run_ffmpeg(args: &[&std::ffi::OsStr]) {
    RunningFfmpeg::spawn(ffmpeg(), args)
        .unwrap()
        .wait(&CancelToken::new(), |_| {})
        .unwrap();
}

/// A short rotated source with B-frames and 44.1 kHz audio, for the proxy tests.
fn proxy_source(name: &str, seconds: &str) -> PathBuf {
    let dir = scratch("ação e vídeos");
    std::fs::create_dir_all(&dir).unwrap();
    let upright = dir.join(format!("sem rotação {name}"));
    let media = dir.join(name);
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
        seconds,
        "-c:v",
        "mpeg4",
        "-q:v",
        "5",
        "-bf",
        "2",
        "-c:a",
        "aac",
    ];
    let mut args: Vec<&std::ffi::OsStr> = encode.iter().map(std::ffi::OsStr::new).collect();
    args.push(upright.as_os_str());
    run_ffmpeg(&args);
    // The rotation is an input option: it is added by a remux.
    let rotate: [&std::ffi::OsStr; 8] = [
        "-y".as_ref(),
        "-display_rotation".as_ref(),
        "90".as_ref(),
        "-i".as_ref(),
        upright.as_os_str(),
        "-c".as_ref(),
        "copy".as_ref(),
        media.as_os_str(),
    ];
    run_ffmpeg(&rotate);
    media
}
fn ffprobe_csv(media: &Path, entries: &str) -> String {
    let output = std::process::Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", entries, "-of", "csv=p=0"])
        .arg(media)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout)
        .replace("\r\n", "\n")
        .trim()
        .to_owned()
}

#[test]
fn generates_an_upright_constant_rate_proxy() {
    let encoders = ae_media::available_h264_encoders(ffmpeg());
    if encoders.is_empty() {
        // Machines without any distributable H.264 encoder (some CI images).
        eprintln!("skipped: no H.264 encoder available");
        return;
    }
    let source = proxy_source("fonte do proxy.mp4", "4");
    let info = ae_media::probe(Path::new("ffprobe"), &source).unwrap();
    let flags = ae_media::classify(&info, &source);
    // ffmpeg's `-display_rotation 90` is counterclockwise: 270 clockwise.
    assert_eq!(flags.rotation, 270);
    let output = scratch("ação e vídeos").join("proxy pronto.mp4");
    let _ = std::fs::remove_file(&output);

    let request = ae_media::ProxyRequest {
        ffmpeg: ffmpeg(),
        input: &source,
        output: &output,
        info: &info,
        flags: &flags,
        voice_track: 0,
        encoders: &encoders,
        max_height: 720,
    };
    let mut fractions = Vec::new();
    let plan =
        ae_media::generate_proxy(&request, &CancelToken::new(), |f| fractions.push(f)).unwrap();

    // Displayed 360x640: already under 720, so not scaled.
    assert_eq!((plan.width, plan.height), (360, 640));
    assert!(!fractions.is_empty() && fractions.iter().all(|f| (0.0..=1.0).contains(f)));
    assert!(output.is_file());
    assert!(!output.with_file_name("proxy pronto.mp4.part").exists());

    let video = ffprobe_csv(
        &output,
        "stream=codec_name,width,height,pix_fmt,r_frame_rate,avg_frame_rate,has_b_frames,sample_rate",
    );
    // ffprobe prints the fields in its own order: codec, size, B-frames,
    // pixel format, nominal and average rate.
    let lines: Vec<&str> = video.lines().collect();
    assert_eq!(lines[0], "h264,360,640,0,yuv420p,25/1,25/1", "{video}");
    assert_eq!(lines[1], "aac,48000,0/0,0/0", "{video}");
    assert_eq!(ffprobe_csv(&output, "stream_side_data=rotation"), "");

    let proxy = ae_media::probe(Path::new("ffprobe"), &output).unwrap();
    assert!(
        (3_900_000..=4_100_000).contains(&proxy.duration.0),
        "{:?}",
        proxy.duration
    );
}

#[test]
fn a_cancelled_proxy_leaves_no_file_behind() {
    let encoders = ae_media::available_h264_encoders(ffmpeg());
    if encoders.is_empty() {
        eprintln!("skipped: no H.264 encoder available");
        return;
    }
    let source = proxy_source("fonte cancelada.mp4", "60");
    let info = ae_media::probe(Path::new("ffprobe"), &source).unwrap();
    let flags = ae_media::classify(&info, &source);
    let output = scratch("ação e vídeos").join("proxy cancelado.mp4");
    let _ = std::fs::remove_file(&output);
    let request = ae_media::ProxyRequest {
        ffmpeg: ffmpeg(),
        input: &source,
        output: &output,
        info: &info,
        flags: &flags,
        voice_track: 0,
        encoders: &encoders,
        max_height: 720,
    };
    let cancel = CancelToken::new();
    let result = ae_media::generate_proxy(&request, &cancel, |_| cancel.cancel());
    assert!(matches!(result, Err(MediaError::Cancelled)), "{result:?}");
    assert!(!output.exists());
    assert!(!output.with_file_name("proxy cancelado.mp4.part").exists());
}

#[test]
fn a_proxy_without_encoders_fails_cleanly() {
    let source = proxy_source("fonte sem encoder.mp4", "1");
    let info = ae_media::probe(Path::new("ffprobe"), &source).unwrap();
    let flags = ae_media::classify(&info, &source);
    let output = scratch("ação e vídeos").join("proxy sem encoder.mp4");
    let request = ae_media::ProxyRequest {
        ffmpeg: ffmpeg(),
        input: &source,
        output: &output,
        info: &info,
        flags: &flags,
        voice_track: 0,
        encoders: &[],
        max_height: 720,
    };
    let result = ae_media::generate_proxy(&request, &CancelToken::new(), |_| {});
    assert!(matches!(result, Err(MediaError::NoEncoder)), "{result:?}");
    assert!(!output.exists());
}

#[test]
fn generates_a_thumbnail_sprite() {
    let source = proxy_source("fonte das miniaturas.mp4", "7");
    let layout = ae_media::plan_sprite(Micros(7_000_000), 360, 640).unwrap();
    assert_eq!((layout.count, layout.columns, layout.rows), (4, 10, 1));
    let output = scratch("ação e vídeos").join("miniaturas.jpg");
    let _ = std::fs::remove_file(&output);
    ae_media::generate_sprite(ffmpeg(), &source, &output, &layout, &CancelToken::new()).unwrap();

    let size = ffprobe_csv(&output, "stream=codec_name,width,height");
    assert_eq!(
        size,
        format!("mjpeg,{},{}", layout.tile_width * 10, layout.tile_height),
        "{size}"
    );
    assert!(!output.with_file_name("miniaturas.jpg.part").exists());
}
