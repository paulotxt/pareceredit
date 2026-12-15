//! The opener and the closer of a brand kit around the edited program
//! (ADR 0022, item 18): scaled into the output with black bars, brought to
//! its rate, with their sound in stereo 48 kHz or silence.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use ae_core::time::Micros;
use ae_core::timemap::TimeMap;
use ae_export::{export_edited, Bumper, Bumpers, Edits, ExportError, ExportRequest};
use ae_media::{available_h264_encoders, capture_stdout, classify, probe};
use ae_tasks::CancelToken;

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("vinhetas")
        .join("marca ação");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

/// A solid `colour` video of `seconds` at `size` and `rate`, with a tone or
/// without sound.
fn clip(name: &str, colour: &str, size: &str, rate: u32, seconds: f64, tone: bool) -> PathBuf {
    let path = scratch(name);
    let mut command = Command::new("ffmpeg");
    command.args(["-v", "error", "-y", "-f", "lavfi", "-i"]);
    command.arg(format!("color=c={colour}:s={size}:r={rate}:d={seconds}"));
    if tone {
        command.args(["-f", "lavfi", "-i"]);
        command.arg(format!(
            "sine=frequency=330:sample_rate=44100:duration={seconds}"
        ));
        command.args(["-ac", "1"]);
    }
    command
        .args(["-pix_fmt", "yuv420p", "-shortest"])
        .arg(&path);
    assert!(command.status().unwrap().success());
    path
}

/// The mean colour of frame `n` of `file`, 8-bit RGB.
fn colour_at(file: &Path, n: i64) -> [f64; 3] {
    let args = [
        "-i".into(),
        file.as_os_str().to_owned(),
        "-vf".into(),
        format!("select=eq(n\\,{n}),scale=8:8,format=rgb24").into(),
        "-fps_mode".into(),
        "passthrough".into(),
        "-frames:v".into(),
        "1".into(),
        "-f".into(),
        "rawvideo".into(),
        "-".into(),
    ];
    let bytes: Vec<u8> = capture_stdout(Path::new("ffmpeg"), args, &CancelToken::new()).unwrap();
    // The middle 2x2: inside the picture, away from any bars.
    let mut sum = [0.0; 3];
    for (x, y) in [(3, 3), (4, 3), (3, 4), (4, 4)] {
        for (channel, total) in sum.iter_mut().enumerate() {
            *total += f64::from(bytes[(y * 8 + x) * 3 + channel]) / 4.0;
        }
    }
    sum
}

fn is(colour: [f64; 3], target: [f64; 3]) -> bool {
    colour.iter().zip(target).all(|(a, b)| (a - b).abs() < 40.0)
}

#[test]
fn the_opener_and_the_closer_go_around_the_program() {
    let source = clip("programa.mp4", "blue", "320x240", 30, 4.0, true);
    // Another size, rate and sound format: all brought to the output.
    let intro = clip("abertura.mp4", "red", "640x360", 25, 1.5, true);
    let outro = clip("encerramento.mp4", "lime", "240x240", 30, 1.0, false);
    let output = scratch("com vinhetas.mp4");
    let _ = std::fs::remove_file(&output);
    let info = probe(Path::new("ffprobe"), &source).unwrap();
    let flags = classify(&info, &source);
    let encoders = available_h264_encoders(Path::new("ffmpeg"));
    let request = ExportRequest {
        ffmpeg: Path::new("ffmpeg"),
        ffprobe: Path::new("ffprobe"),
        input: &source,
        output: &output,
        info: &info,
        flags: &flags,
        voice_track: 0,
        encoders: &encoders,
        settings: ae_export::ExportSettings::default(),
    };
    let cuts = TimeMap::from_cuts(info.duration, &[]);
    let probe_of = |path: &Path| probe(Path::new("ffprobe"), path).unwrap();
    let (intro_info, outro_info) = (probe_of(&intro), probe_of(&outro));
    let edits = Edits {
        framing: None,
        cuts: &cuts,
        gains: &[],
        subtitles: None,
        sound: None,
        voice: None,
        effects: None,
        overlays: &[],
        bumpers: Bumpers {
            intro: Some(Bumper {
                path: &intro,
                duration: intro_info.duration,
                has_audio: true,
            }),
            outro: Some(Bumper {
                path: &outro,
                duration: outro_info.duration,
                has_audio: false,
            }),
        },
    };
    let report = export_edited(&request, &edits, &CancelToken::new(), |_| {}).unwrap();
    // 45 + 120 + 30 frames at 30 fps.
    assert_eq!(report.duration, Micros(6_500_000));
    let out = probe(Path::new("ffprobe"), &output).unwrap();
    let video = out.video.as_ref().unwrap();
    assert_eq!((video.width, video.height), (320, 240));
    assert_eq!(out.audio[0].channels, 2);
    assert_eq!(out.audio[0].sample_rate, 48_000);
    let (red, blue, lime) = ([255.0, 0.0, 0.0], [0.0, 0.0, 255.0], [0.0, 255.0, 0.0]);
    for (frame, colour) in [
        (0, red),
        (44, red),
        (45, blue),
        (164, blue),
        (165, lime),
        (194, lime),
    ] {
        let found = colour_at(&output, frame);
        assert!(is(found, colour), "frame {frame}: {found:?}");
    }
    // The opener is wider than the output: black bars above and below.
    let args = [
        "-i".into(),
        output.as_os_str().to_owned(),
        "-vf".into(),
        "select=eq(n\\,10),crop=320:20:0:0,scale=1:1,format=rgb24".into(),
        "-fps_mode".into(),
        "passthrough".into(),
        "-frames:v".into(),
        "1".into(),
        "-f".into(),
        "rawvideo".into(),
        "-".into(),
    ];
    let top: Vec<u8> = capture_stdout(Path::new("ffmpeg"), args, &CancelToken::new()).unwrap();
    assert!(top.iter().all(|&value| value < 30), "{top:?}");

    // An opener is never written over.
    let over = ExportRequest {
        output: &intro,
        ..request
    };
    assert!(matches!(
        export_edited(&over, &edits, &CancelToken::new(), |_| {}),
        Err(ExportError::WouldOverwriteSource)
    ));
}
