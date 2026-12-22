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
    ExportRequest, Overlay, Subtitles,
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
        // The acceptance run sets it: there a skip would count as a pass.
        assert!(
            std::env::var_os("AE_REQUIRE_H264").is_none(),
            "no H.264 encoder available, and AE_REQUIRE_H264 asks for a real export"
        );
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
        settings: ae_export::ExportSettings::default(),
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
        settings: ae_export::ExportSettings::default(),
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
        settings: ae_export::ExportSettings::default(),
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
        loudness: None,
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
        settings: ae_export::ExportSettings::default(),
    };

    // 3 s at 25 fps. Cut 0.4-1.0 s and 2.0-2.4 s: frames 0-10, 25-50 and
    // 60-75 stay, 50 frames, exactly 2 s. Turn 1.2-1.5 s down by 20 dB.
    let cuts = TimeMap::from_cuts(Micros::from_millis(3000), &[ms(400, 1000), ms(2000, 2400)]);
    let gains = [(ms(1200, 1500), -2000)];
    let mut last = 0.0;
    let report = export_edited(
        &request,
        &Edits {
            framing: None,
            cuts: &cuts,
            gains: &gains,
            subtitles: None,
            sound: None,
            voice: None,
            effects: None,
            overlays: &[],
            bumpers: Default::default(),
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
        settings: ae_export::ExportSettings::default(),
    };

    // No cuts, no gains: the plain export, with the length of the source.
    let whole = TimeMap::identity(info.duration);
    let report = export_edited(
        &request,
        &Edits {
            framing: None,
            cuts: &whole,
            gains: &[],
            subtitles: None,
            sound: None,
            voice: None,
            effects: None,
            overlays: &[],
            bumpers: Default::default(),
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
            framing: None,
            cuts: &nothing,
            gains: &[],
            subtitles: None,
            sound: None,
            voice: None,
            effects: None,
            overlays: &[],
            bumpers: Default::default(),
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
        loudness: None,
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

/// A scene with one block from 0.2 s to 1.2 s of output: a solid box with
/// text, no animation, so every one of its frames is the same.
fn boxed_scene(font_family: &str) -> ae_subtitles::Scene {
    let mut template = ae_subtitles::builtin_template("institucional").unwrap();
    template.style.font_family = font_family.into();
    template.style.background = Some(ae_subtitles::template::Background {
        shape: ae_subtitles::template::BackgroundShape::Box,
        color: ae_subtitles::Rgba(20, 200, 40, 255),
        padding: 0.4,
    });
    template.style.font_size = 0.06;
    template.animation.enter = ae_subtitles::template::Effect::None;
    template.animation.exit = ae_subtitles::template::Effect::None;
    ae_subtitles::Scene {
        template,
        captions: vec![ae_subtitles::Caption {
            start_us: 200_000,
            end_us: 1_200_000,
            lines: vec![vec![ae_subtitles::CaptionWord {
                text: "Legenda".into(),
                start_us: 200_000,
                end_us: 1_200_000,
            }]],
            style: None,
        }],
    }
}

/// One frame of `file` at `at_ms`, as RGBA.
fn frame_at(file: &Path, at_ms: i64, width: u32, height: u32) -> Vec<u8> {
    let output = std::process::Command::new(ffmpeg())
        .args(["-v", "error", "-nostdin", "-ss"])
        .arg(format!("{}.{:03}", at_ms / 1000, at_ms % 1000))
        .arg("-i")
        .arg(file)
        .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout.len(), (width * height * 4) as usize);
    output.stdout
}

/// Of the pixels the native engine draws opaque, away from any colour edge,
/// the fraction whose colour the decoded frame has (within the loss of H.264).
///
/// A pixel counts only when every pixel within 2 of it is drawn opaque with
/// the same colour: 4:2:0 shares one chroma sample among 2x2 pixels and the
/// upsampling blends the neighbours, so at an edge between the text and its
/// box the decoded colour depends on the encoder and not on where or when
/// the block was burned, which is what this checks. With every opaque pixel,
/// Media Foundation scored 0.9496 and NVENC 0.9549 on the same frame.
fn matching(native: &ae_subtitles::Canvas, decoded: &[u8], width: u32, height: u32) -> f64 {
    const RADIUS: i64 = 2;
    let (w, h) = (i64::from(width), i64::from(height));
    let drawn = native.pixels();
    let at = |x: i64, y: i64| {
        let i = ((y * w + x) * 4) as usize;
        &drawn[i..i + 4]
    };
    let mut interior = 0usize;
    let mut close = 0usize;
    for y in RADIUS..h - RADIUS {
        for x in RADIUS..w - RADIUS {
            let pixel = at(x, y);
            if pixel[3] != 255 {
                continue;
            }
            let uniform = (-RADIUS..=RADIUS)
                .all(|dy| (-RADIUS..=RADIUS).all(|dx| at(x + dx, y + dy) == pixel));
            if !uniform {
                continue;
            }
            interior += 1;
            let i = ((y * w + x) * 4) as usize;
            let seen = &decoded[i..i + 4];
            if (0..3).all(|c| pixel[c].abs_diff(seen[c]) <= 48) {
                close += 1;
            }
        }
    }
    assert!(interior > 1000, "only {interior} interior opaque pixels");
    close as f64 / interior as f64
}

#[test]
fn burns_the_subtitles_in_output_time_through_the_cuts() {
    let Some(encoders) = encoders() else { return };
    // Each encoder on its own: the CI has only the software ones.
    for encoder in encoders {
        burn_with(encoder);
    }
}

fn burn_with(encoder: H264Encoder) {
    let encoders = [encoder];
    let input = source("fonte com legenda.mp4");
    let info = probe(ffprobe(), &input).unwrap();
    let flags = classify(&info, &input);
    let output = scratch("exportado com legenda.mp4");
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
        settings: ae_export::ExportSettings::default(),
    };
    // 0.4-1.0 s of the source cut: 2.4 s of output.
    let cuts = TimeMap::from_cuts(Micros::from_millis(3000), &[ms(400, 1000)]);
    let scene = boxed_scene("Poppins");
    let fonts = ae_subtitles::builtin_fonts();
    let report = export_edited(
        &request,
        &Edits {
            framing: None,
            cuts: &cuts,
            gains: &[],
            subtitles: Some(Subtitles {
                scene: &scene,
                fonts: &fonts,
            }),
            sound: None,
            voice: None,
            effects: None,
            overlays: &[],
            bumpers: Default::default(),
        },
        &CancelToken::new(),
        |_| {},
    )
    .unwrap();
    assert_eq!(report.duration, Micros::from_millis(2400));
    let (width, height) = (report.width, report.height);
    assert!(!scratch("exportado com legenda.mp4.graph.txt").exists());

    let mut engine = ae_subtitles::Engine::new(fonts.clone());
    let mut native = ae_subtitles::Canvas::new(width, height);
    engine.render_scene(&scene, 700_000, &mut native);
    // Output 0.7 s (source 1.3 s, after the cut): the block is there.
    let shown = matching(
        &native,
        &frame_at(&output, 700, width, height),
        width,
        height,
    );
    // Output 1.6 s: the block ended at 1.2 s.
    let gone = matching(
        &native,
        &frame_at(&output, 1600, width, height),
        width,
        height,
    );
    eprintln!("{encoder:?}: shown {shown}, gone {gone}");
    assert!(shown > 0.95, "{encoder:?}: {shown}");
    assert!(gone < 0.2, "{encoder:?}: {gone}");
    assert_eq!(probe(ffprobe(), &input).unwrap(), info);
}

/// The colour of the pixel at fractions `x`, `y` of a decoded frame.
fn colour(frame: &[u8], width: u32, height: u32, x: f32, y: f32) -> [u8; 3] {
    let (px, py) = ((x * width as f32) as usize, (y * height as f32) as usize);
    let i = (py * width as usize + px) * 4;
    [frame[i], frame[i + 1], frame[i + 2]]
}

/// Step 3 of the fixed order (ADR 0019, item 12): overlays are laid over
/// the cut picture in output time, and the subtitles over them.
#[test]
fn overlays_sit_in_output_time_over_the_picture_and_under_the_subtitles() {
    let Some(encoders) = encoders() else { return };
    let encoders = [encoders[0]];
    let input = source("fonte com sobreposição.mp4");
    let info = probe(ffprobe(), &input).unwrap();
    let flags = classify(&info, &input);
    // A red still picture over the whole frame, and a small blue video.
    let red = scratch("b-roll vermelho ação.png");
    let blue = scratch("logo azul ação.mp4");
    for (target, args) in [
        (
            &red,
            vec![
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=c=red:s=320x180",
                "-frames:v",
                "1",
            ],
        ),
        (
            &blue,
            vec![
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=c=blue:s=160x160:r=25",
                "-t",
                "2",
                "-c:v",
                "mpeg4",
            ],
        ),
    ] {
        let mut args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        args.push(target.as_os_str());
        run(&args);
    }
    let output = scratch("exportado com sobreposição.mp4");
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
        settings: ae_export::ExportSettings::default(),
    };
    let cuts = TimeMap::from_cuts(Micros::from_millis(3000), &[ms(400, 1000)]);
    let scene = boxed_scene("Poppins");
    let fonts = ae_subtitles::builtin_fonts();
    let overlays = [
        Overlay {
            path: &red,
            image: true,
            trim_us: 0,
            start_us: 0,
            end_us: 1_500_000,
            x: 0.5,
            y: 0.5,
            width: 1.0,
            opacity: 1.0,
            colour: None,
        },
        Overlay {
            path: &blue,
            image: false,
            trim_us: 500_000,
            start_us: 1_600_000,
            end_us: 2_200_000,
            x: 0.2,
            y: 0.3,
            width: 0.25,
            opacity: 1.0,
            colour: Some(ae_media::file_colour(
                &ae_media::probe(ffprobe(), &blue).unwrap().video.unwrap(),
            )),
        },
    ];
    let report = export_edited(
        &request,
        &Edits {
            framing: None,
            cuts: &cuts,
            gains: &[],
            subtitles: Some(Subtitles {
                scene: &scene,
                fonts: &fonts,
            }),
            sound: None,
            voice: None,
            effects: None,
            overlays: &overlays,
            bumpers: Default::default(),
        },
        &CancelToken::new(),
        |_| {},
    )
    .unwrap();
    assert_eq!(report.duration, Micros::from_millis(2400));
    let (width, height) = (report.width, report.height);
    assert!(!scratch("exportado com sobreposição.mp4.graph.txt").exists());

    // Output 0.7 s: the red picture is there, the subtitle is on it. The
    // output is upright and portrait: the 16:9 picture, as wide as the
    // frame, is a band across its middle.
    let frame = frame_at(&output, 700, width, height);
    let mut engine = ae_subtitles::Engine::new(fonts.clone());
    let mut native = ae_subtitles::Canvas::new(width, height);
    engine.render_scene(&scene, 700_000, &mut native);
    let shown = matching(&native, &frame, width, height);
    assert!(shown > 0.95, "the subtitle is under the overlay: {shown}");
    let band = colour(&frame, width, height, 0.3, 0.5);
    assert!(band[0] > 200 && band[1] < 60 && band[2] < 60, "{band:?}");

    // Output 1.9 s: no red; the blue video where it was placed, the
    // picture of the source around it.
    let frame = frame_at(&output, 1900, width, height);
    let logo = colour(&frame, width, height, 0.2, 0.3);
    assert!(logo[2] > 200 && logo[0] < 60 && logo[1] < 60, "{logo:?}");
    let around = colour(&frame, width, height, 0.8, 0.8);
    assert!(
        !(around[2] > 200 && around[0] < 60 && around[1] < 60),
        "{around:?}"
    );
    let band = colour(&frame, width, height, 0.7, 0.5);
    assert!(!(band[0] > 200 && band[1] < 60 && band[2] < 60), "{band:?}");
    // Nothing the export read was changed.
    assert_eq!(probe(ffprobe(), &input).unwrap(), info);
}

#[test]
fn a_missing_subtitle_font_is_an_error_before_encoding() {
    let Some(encoders) = encoders() else { return };
    let input = source("fonte sem fonte.mp4");
    let info = probe(ffprobe(), &input).unwrap();
    let flags = classify(&info, &input);
    let output = scratch("sem a fonte.mp4");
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
        settings: ae_export::ExportSettings::default(),
    };
    let scene = boxed_scene("Fonte Que Não Existe");
    let fonts = ae_subtitles::builtin_fonts();
    let whole = TimeMap::identity(info.duration);
    let result = export_edited(
        &request,
        &Edits {
            framing: None,
            cuts: &whole,
            gains: &[],
            subtitles: Some(Subtitles {
                scene: &scene,
                fonts: &fonts,
            }),
            sound: None,
            voice: None,
            effects: None,
            overlays: &[],
            bumpers: Default::default(),
        },
        &CancelToken::new(),
        |_| {},
    );
    assert!(
        matches!(&result, Err(ExportError::MissingFont(family)) if family == "Fonte Que Não Existe"),
        "{result:?}"
    );
    assert!(!output.exists());
}

#[test]
fn cancelling_an_export_with_subtitles_stops_the_frame_writer() {
    let Some(encoders) = encoders() else { return };
    let input = source("fonte cancelada.mp4");
    let info = probe(ffprobe(), &input).unwrap();
    let flags = classify(&info, &input);
    let output = scratch("cancelada.mp4");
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
        settings: ae_export::ExportSettings::default(),
    };
    let scene = boxed_scene("Poppins");
    let fonts = ae_subtitles::builtin_fonts();
    let whole = TimeMap::identity(info.duration);
    let cancel = CancelToken::new();
    cancel.cancel();
    let started = std::time::Instant::now();
    let result = export_edited(
        &request,
        &Edits {
            framing: None,
            cuts: &whole,
            gains: &[],
            subtitles: Some(Subtitles {
                scene: &scene,
                fonts: &fonts,
            }),
            sound: None,
            voice: None,
            effects: None,
            overlays: &[],
            bumpers: Default::default(),
        },
        &cancel,
        |_| {},
    );
    assert!(
        matches!(result, Err(ExportError::Media(MediaError::Cancelled))),
        "{result:?}"
    );
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
    assert!(!output.exists());
    assert!(!scratch("cancelada.mp4.part").exists());
}

/// Start and end, in milliseconds, of every subtitle packet of `file`, as
/// FFmpeg's own demuxer for its format reads it.
fn packets(file: &Path) -> Vec<(i64, i64)> {
    let output = std::process::Command::new(ffprobe())
        .args([
            "-v",
            "error",
            "-show_entries",
            "packet=pts_time,duration_time",
        ])
        .args(["-of", "csv=p=0"])
        .arg(file)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let mut parts = line
                .split(',')
                .map(|value| value.trim().parse::<f64>().unwrap());
            let start = parts.next().unwrap();
            let length = parts.next().unwrap();
            (
                (start * 1000.0).round() as i64,
                ((start + length) * 1000.0).round() as i64,
            )
        })
        .collect()
}

#[test]
fn subtitle_files_parse_and_keep_the_output_times() {
    let scene = boxed_scene("Poppins");
    let mut scene = scene;
    scene.captions.push(ae_subtitles::Caption {
        start_us: 1_500_000,
        end_us: 2_345_000,
        lines: vec![
            vec![ae_subtitles::CaptionWord {
                text: "Edição".into(),
                start_us: 1_500_000,
                end_us: 2_000_000,
            }],
            vec![ae_subtitles::CaptionWord {
                text: "pronta.".into(),
                start_us: 2_000_000,
                end_us: 2_345_000,
            }],
        ],
        style: None,
    });
    let input = scratch("fonte das legendas.mp4");
    let output = scratch("legendas exportadas.mp4");
    let files = ae_export::write_subtitle_files(&input, &output, &scene, 1080, 1920).unwrap();
    assert_eq!(files.len(), 3);
    // SRT and WebVTT keep milliseconds; ASS has centiseconds.
    for (file, tolerance) in files.iter().zip([0, 0, 5]) {
        let found = packets(file);
        let expected = [(200, 1200), (1500, 2345)];
        assert_eq!(found.len(), expected.len(), "{}", file.display());
        for ((start, end), (want_start, want_end)) in found.into_iter().zip(expected) {
            assert!(
                (start - want_start).abs() <= tolerance && (end - want_end).abs() <= tolerance,
                "{}: {start}-{end} against {want_start}-{want_end}",
                file.display()
            );
        }
    }
    let srt = std::fs::read_to_string(&files[0]).unwrap();
    assert!(srt.contains("Edição\r\npronta."));
}

/// 3 s, 25 fps, with a 150 ms rising chirp (200 to 1400 Hz) every half second
/// over faint noise (syllables, roughly),
/// in a sound track that starts 0.2 s after the picture.
fn late_voice_source(name: &str) -> PathBuf {
    let media = scratch(name);
    let encode = [
        "-y",
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=320x240:rate=25",
        "-itsoffset",
        "0.2",
        "-f",
        "lavfi",
        "-i",
        "aevalsrc=0.3*lt(mod(t\\,0.5)\\,0.15)*(0.5+0.5*sin(2*PI*7*t))*sin(2*PI*(200+4000*mod(t\\,0.5))*mod(t\\,0.5))+0.003*(random(0)-0.5):s=48000",
        "-t",
        "3.2",
        "-map",
        "0:v",
        "-map",
        "1:a",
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
    args.push(media.as_os_str());
    run(&args);
    media
}

/// Lag of `b` against `a` in samples, within `reach`: the peak of their
/// cross-correlation (the chirps make it unique).
fn lag(a: &[f32], b: &[f32], reach: i64) -> i64 {
    let n = a.len().min(b.len()) as i64;
    (-reach..=reach)
        .max_by(|&x, &y| {
            let score = |k: i64| -> f64 {
                (reach..n - reach)
                    .map(|i| f64::from(a[i as usize] * b[(i + k) as usize]))
                    .sum()
            };
            score(x).total_cmp(&score(y))
        })
        .unwrap()
}

#[test]
fn the_voice_chain_normalises_and_keeps_the_sound_on_the_picture() {
    use ae_audio::chain::{AudioPreset, VoiceChain};
    use ae_audio::{prepare_voice, PrepareRequest};
    use ae_export::Voice;

    let Some(encoders) = encoders() else { return };
    let input = late_voice_source("voz atrasada.mp4");
    let info = probe(ffprobe(), &input).unwrap();
    let flags = classify(&info, &input);
    let cache = scratch("cache da voz");
    let _ = std::fs::remove_dir_all(&cache);

    // The prepared voice lines up with the source whatever the model does:
    // with and without DeepFilterNet it has the length of the source.
    let prepare = |denoise_db: u8| {
        let request = PrepareRequest {
            ffmpeg: ffmpeg(),
            input: &input,
            audio_stream: 0,
            fast_hash: "voz-atrasada",
            cache_root: &cache,
            denoise_db,
            duration: info.duration,
            offset: ae_core::time::Micros::ZERO,
        };
        prepare_voice(&request, &CancelToken::new(), |_| {}).unwrap()
    };
    let plain = prepare(0);
    let denoised = prepare(20);
    assert_ne!(plain, denoised);
    let plain_samples = decode_mono_f32(ffmpeg(), &plain, 0, 48_000).unwrap();
    let denoised_samples = decode_mono_f32(ffmpeg(), &denoised, 0, 48_000).unwrap();
    assert_eq!(plain_samples.len(), denoised_samples.len());
    assert_eq!(lag(&plain_samples, &denoised_samples, 960), 0);
    // Sample n is the sound at n / 48000 s of the source, like the decoding
    // the analyses use; the sound track starts 0.2 s in (within the timing
    // of the AAC source itself).
    let source = decode_mono_f32(ffmpeg(), &input, 0, 48_000).unwrap();
    // One sample (21 us) is the group delay of the high-pass filter.
    assert!(lag(&source, &plain_samples, 960).abs() <= 1);
    let first = plain_samples.iter().position(|x| x.abs() > 0.1).unwrap();
    assert!(
        (first as i64 - 9600).abs() <= 240,
        "first burst at sample {first}"
    );

    let cuts = TimeMap::from_cuts(Micros::from_millis(3000), &[ms(1000, 1400)]);
    let export = |name: &str, voice: Option<Voice<'_>>| {
        let output = scratch(name);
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
            settings: ae_export::ExportSettings::default(),
        };
        let edits = Edits {
            framing: None,
            cuts: &cuts,
            gains: &[],
            subtitles: None,
            sound: None,
            voice,
            effects: None,
            overlays: &[],
            bumpers: Default::default(),
        };
        export_edited(&request, &edits, &CancelToken::new(), |_| {}).unwrap();
        assert!(!scratch(&format!("{name}.audio.txt")).exists());
        output
    };
    let chain = VoiceChain {
        preset: AudioPreset::Podcast,
        denoise_db: 0,
        target_lufs: None,
    };
    let treated = export(
        "com cadeia de voz.mp4",
        Some(Voice {
            chain: &chain,
            prepared: &plain,
        }),
    );
    let untreated = export("sem cadeia de voz.mp4", None);

    // A loud opener around the treated program: the export validates the
    // loudness of the program alone, which keeps its target (ADR 0022,
    // item 18); over the whole file it would not.
    let opener = scratch("abertura alta.mp4");
    let status = std::process::Command::new(ffmpeg())
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "color=c=red:s=320x240:r=30:d=2",
        ])
        .args([
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=500:duration=2,volume=14dB",
        ])
        .args(["-pix_fmt", "yuv420p", "-shortest"])
        .arg(&opener)
        .status()
        .unwrap();
    assert!(status.success());
    let bumped = scratch("com abertura.mp4");
    let _ = std::fs::remove_file(&bumped);
    let request = ExportRequest {
        ffmpeg: ffmpeg(),
        ffprobe: ffprobe(),
        input: &input,
        output: &bumped,
        info: &info,
        flags: &flags,
        voice_track: 0,
        encoders: &encoders,
        settings: ae_export::ExportSettings::default(),
    };
    let edits = Edits {
        framing: None,
        cuts: &cuts,
        gains: &[],
        subtitles: None,
        sound: None,
        voice: Some(Voice {
            chain: &chain,
            prepared: &plain,
        }),
        effects: None,
        overlays: &[],
        bumpers: ae_export::Bumpers {
            intro: Some(ae_export::Bumper {
                path: &opener,
                duration: Micros::from_millis(2000),
                has_audio: true,
            }),
            outro: None,
        },
    };
    let report = export_edited(&request, &edits, &CancelToken::new(), |_| {}).unwrap();
    assert_eq!(report.duration, Micros::from_millis(4600));
    let program = ae_analysis::measure_loudness_between(
        ffmpeg(),
        &bumped,
        0,
        Some((Micros::from_millis(2000), Micros::from_millis(4600))),
        &CancelToken::new(),
    )
    .unwrap()
    .integrated_mlufs
    .unwrap();
    assert!(
        (program + 16_000).abs() <= 500,
        "program at {program} mLUFS"
    );
    let whole = ae_analysis::measure_loudness(ffmpeg(), &bumped, 0, &CancelToken::new())
        .unwrap()
        .integrated_mlufs
        .unwrap();
    assert!(
        (whole + 16_000).abs() > 1_000,
        "whole file at {whole} mLUFS"
    );

    let loudness =
        ae_analysis::measure_loudness(ffmpeg(), &treated, 0, &CancelToken::new()).unwrap();
    let integrated = loudness.integrated_mlufs.unwrap();
    assert!((integrated + 16_000).abs() <= 500, "{integrated} mLUFS");
    let peak = loudness.true_peak_mdbtp.unwrap();
    assert!(peak <= -1000, "{peak} mdBTP");

    let treated = decode_mono_f32(ffmpeg(), &treated, 0, 48_000).unwrap();
    let untreated = decode_mono_f32(ffmpeg(), &untreated, 0, 48_000).unwrap();
    assert!((treated.len() as i64 - untreated.len() as i64).abs() <= 1024);
    // The filters of the chain shift the peak of the correlation by their
    // group delay, two samples (42 us). A timing error is far larger: the
    // limiter's look-ahead left in would be 48 samples, the late start of
    // the sound track 9600.
    let shift = lag(&untreated, &treated, 960);
    assert!(shift.abs() <= 2, "the treated sound is {shift} samples off");
}

#[test]
fn an_external_recorder_replaces_the_camera_sound_on_the_picture() {
    use ae_audio::{prepare_voice, PrepareRequest};

    let Some(encoders) = encoders() else { return };
    let input = late_voice_source("voz do gravador.mp4");
    let info = probe(ffprobe(), &input).unwrap();
    let flags = classify(&info, &input);
    let cache = scratch("cache do gravador");
    let _ = std::fs::remove_dir_all(&cache);

    // The camera's sound on the source timeline (sample n at n / 48000 s),
    // as the analyses decode it: the AAC start and priming are taken out.
    let camera_voice = prepare_voice(
        &PrepareRequest {
            ffmpeg: ffmpeg(),
            input: &input,
            audio_stream: 0,
            fast_hash: "camera-do-gravador",
            cache_root: &cache,
            denoise_db: 0,
            duration: info.duration,
            offset: Micros::ZERO,
        },
        &CancelToken::new(),
        |_| {},
    )
    .unwrap();
    // The recorder started 1.5 s before the camera, and its sound has the
    // opposite polarity: what the export plays can only come from it.
    let external = scratch("gravador externo.wav");
    let mut args: Vec<&OsStr> = ["-y", "-v", "error", "-i"].map(OsStr::new).to_vec();
    args.push(camera_voice.as_os_str());
    args.extend(
        [
            "-af",
            "aeval=-val(0),adelay=1500,apad=pad_dur=1",
            "-c:a",
            "pcm_s16le",
        ]
        .map(OsStr::new),
    );
    args.push(external.as_os_str());
    run(&args);
    let prepared = prepare_voice(
        &PrepareRequest {
            ffmpeg: ffmpeg(),
            input: &external,
            audio_stream: 0,
            fast_hash: "gravador-externo",
            cache_root: &cache,
            denoise_db: 0,
            duration: info.duration,
            offset: Micros::from_millis(1500),
        },
        &CancelToken::new(),
        |_| {},
    )
    .unwrap();

    let cuts = TimeMap::from_cuts(Micros::from_millis(3000), &[ms(1000, 1400)]);
    let export = |name: &str, sound: Option<&Path>| {
        let output = scratch(name);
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
            settings: ae_export::ExportSettings::default(),
        };
        let edits = Edits {
            framing: None,
            cuts: &cuts,
            gains: &[],
            subtitles: None,
            sound,
            voice: None,
            effects: None,
            overlays: &[],
            bumpers: Default::default(),
        };
        export_edited(&request, &edits, &CancelToken::new(), |_| {}).unwrap();
        decode_mono_f32(ffmpeg(), &output, 0, 48_000).unwrap()
    };
    let camera = export("som da camera.mp4", None);
    let recorder = export("som do gravador.mp4", Some(&prepared));
    assert!((camera.len() as i64 - recorder.len() as i64).abs() <= 1024);
    // In step with the picture: the peak of the correlation with the sign
    // turned back is where the camera's is, give or take the high-pass.
    let flipped: Vec<f32> = recorder.iter().map(|value| -value).collect();
    let shift = lag(&camera, &flipped, 960);
    assert!(shift.abs() <= 2, "the recorder is {shift} samples off");
    // And it is the recorder's sound, not the camera's.
    let together: f64 = camera
        .iter()
        .zip(&recorder)
        .map(|(a, b)| f64::from(*a) * f64::from(*b))
        .sum();
    assert!(together < 0.0, "the export plays the camera's sound");
}

#[test]
fn the_vertical_preset_fills_1080_by_1920_at_the_chosen_rate() {
    use ae_export::{ExportPreset, ExportSettings, Quality};

    let Some(encoders) = encoders() else { return };
    let input = source("fonte vertical.mp4");
    let info = probe(ffprobe(), &input).unwrap();
    let flags = classify(&info, &input);
    let output = scratch("exportado vertical.mp4");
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
        settings: ExportSettings {
            preset: ExportPreset::Vertical,
            frame_rate: Some(Rational::new(30, 1).unwrap()),
            quality: Some(Quality::Bitrate(3000)),
        },
    };
    let cuts = TimeMap::from_cuts(Micros::from_millis(3000), &[ms(1000, 2000)]);
    let report = export_edited(
        &request,
        &Edits {
            framing: None,
            cuts: &cuts,
            gains: &[],
            subtitles: None,
            sound: None,
            voice: None,
            effects: None,
            overlays: &[],
            bumpers: Default::default(),
        },
        &CancelToken::new(),
        |_| {},
    )
    .unwrap();
    assert_eq!((report.width, report.height), (1080, 1920));
    assert_eq!(report.frame_rate, Rational::new(30, 1).unwrap());
    let video = probe(ffprobe(), &output).unwrap().video.unwrap();
    assert_eq!((video.width, video.height), (1080, 1920));
    assert_eq!(video.frame_rate, Some(Rational::new(30, 1).unwrap()));
}

/// An effects bus in output time: a 3 kHz tone over `seconds`.
fn tone_bus(name: &str, seconds: &str) -> PathBuf {
    let bus = scratch(name);
    let args = [
        "-y",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=3000:sample_rate=48000,volume=0.5",
        "-t",
        seconds,
        "-ac",
        "2",
        "-c:a",
        "flac",
    ];
    let bus_args: Vec<&OsStr> = args
        .iter()
        .map(OsStr::new)
        .chain(std::iter::once(bus.as_os_str()))
        .collect();
    run(&bus_args);
    bus
}

/// RMS level in dB of the right channel of `file` above 2 kHz, from
/// `start` seconds.
fn right_above_2k(file: &Path, start: f64) -> f64 {
    let measured = std::process::Command::new(ffmpeg())
        .args(["-hide_banner", "-nostats", "-i"])
        .arg(file)
        .args([
            "-vn",
            "-af",
            &format!(
                "atrim=start={start},pan=mono|c0=c1,highpass=f=2000,astats=measure_perchannel=none"
            ),
            "-f",
            "null",
            "-",
        ])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&measured.stderr);
    text.lines()
        .find(|line| line.contains("RMS level dB:"))
        .and_then(|line| line.rsplit(':').next())
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(f64::NEG_INFINITY)
}

/// The effects are added after the shaping of the voice and before its
/// finishing: the export still meets the loudness of the chain, measured
/// with the effects in (the validation inside the export checks it too).
/// With the subtitles too, every input is there: the source, the subtitle
/// frames, the prepared voice and the effects.
#[test]
fn effects_added_to_a_treated_voice_keep_its_loudness() {
    use ae_audio::chain::{AudioPreset, VoiceChain};
    use ae_audio::{prepare_voice, PrepareRequest};
    use ae_export::Voice;

    let Some(encoders) = encoders() else { return };
    let input = late_voice_source("voz com efeitos.mp4");
    let info = probe(ffprobe(), &input).unwrap();
    let flags = classify(&info, &input);
    let cache = scratch("cache da voz com efeitos");
    let _ = std::fs::remove_dir_all(&cache);
    let prepared = prepare_voice(
        &PrepareRequest {
            ffmpeg: ffmpeg(),
            input: &input,
            audio_stream: 0,
            fast_hash: "voz-com-efeitos",
            cache_root: &cache,
            denoise_db: 0,
            duration: info.duration,
            offset: ae_core::time::Micros::ZERO,
        },
        &CancelToken::new(),
        |_| {},
    )
    .unwrap();
    // A loud tone over the whole 2.6 s of the output.
    let bus = tone_bus("bus de efeitos.flac", "2.6");

    let output = scratch("voz tratada com efeitos.mp4");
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
        settings: ae_export::ExportSettings::default(),
    };
    let chain = VoiceChain {
        preset: AudioPreset::Podcast,
        denoise_db: 0,
        target_lufs: None,
    };
    let cuts = TimeMap::from_cuts(Micros::from_millis(3000), &[ms(1000, 1400)]);
    // Large enough to compare on a 320x240 picture.
    let mut scene = boxed_scene("Poppins");
    scene.template.style.font_size = 0.15;
    let fonts = ae_subtitles::builtin_fonts();
    let edits = Edits {
        framing: None,
        cuts: &cuts,
        gains: &[],
        subtitles: Some(Subtitles {
            scene: &scene,
            fonts: &fonts,
        }),
        sound: None,
        voice: Some(Voice {
            chain: &chain,
            prepared: &prepared,
        }),
        effects: Some(&bus),
        overlays: &[],
        bumpers: Default::default(),
    };
    let report = export_edited(&request, &edits, &CancelToken::new(), |_| {}).unwrap();
    assert!(!scratch("voz tratada com efeitos.mp4.audio.txt").exists());
    assert!(!scratch("voz tratada com efeitos.mp4.graph.txt").exists());

    // The subtitles are burnt in: output 0.7 s shows the block.
    let (width, height) = (report.width, report.height);
    let mut engine = ae_subtitles::Engine::new(fonts.clone());
    let mut native = ae_subtitles::Canvas::new(width, height);
    engine.render_scene(&scene, 700_000, &mut native);
    let shown = matching(
        &native,
        &frame_at(&output, 700, width, height),
        width,
        height,
    );
    assert!(shown > 0.95, "subtitles {shown}");

    let loudness =
        ae_analysis::measure_loudness(ffmpeg(), &output, 0, &CancelToken::new()).unwrap();
    let integrated = loudness.integrated_mlufs.unwrap();
    assert!((integrated + 16_000).abs() <= 500, "{integrated} mLUFS");
    assert!(loudness.true_peak_mdbtp.unwrap() <= -1000);
    // The effects are heard in the export: the tone, above the band of the
    // voice of the fixture, in the right channel.
    let rms = right_above_2k(&output, 0.0);
    // The voice of the fixture is far below 2 kHz; the tone is not.
    assert!(rms > -40.0, "right channel above 2 kHz: {rms} dB");
}

/// A picture without sound: the effects are the whole sound of the export.
#[test]
fn effects_give_a_silent_picture_its_sound() {
    let Some(encoders) = encoders() else { return };
    let input = scratch("só imagem.mp4");
    let encode: Vec<&OsStr> = [
        "-y",
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=320x240:rate=25",
        "-t",
        "3",
        "-c:v",
        "mpeg4",
    ]
    .iter()
    .map(OsStr::new)
    .chain(std::iter::once(input.as_os_str()))
    .collect();
    run(&encode);
    let info = probe(ffprobe(), &input).unwrap();
    assert!(info.audio.is_empty());
    let flags = classify(&info, &input);
    let output = scratch("só imagem com efeitos.mp4");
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
        settings: ae_export::ExportSettings::default(),
    };
    // 0.4-1.0 s cut (frames 10 to 25): 2.4 s of output, and of bus.
    let bus = tone_bus("bus sem som.flac", "2.4");
    let cuts = TimeMap::from_cuts(Micros::from_millis(3000), &[ms(400, 1000)]);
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
    let report = export_edited(&request, &edits, &CancelToken::new(), |_| {}).unwrap();
    assert_eq!(report.duration, Micros::from_millis(2400));
    let exported = probe(ffprobe(), &output).unwrap();
    assert_eq!(exported.audio.len(), 1);
    // The sound is the bus, at its level: nothing added, nothing taken.
    let rms = right_above_2k(&output, 0.0);
    let bus_rms = right_above_2k(&bus, 0.0);
    assert!((rms - bus_rms).abs() < 0.5, "{rms} dB against {bus_rms} dB");
}
