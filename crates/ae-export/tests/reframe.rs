//! The reframing window in a real export (ADR 0020, items 6, 10 and 16).
//!
//! The source is a grey chirp along the width, `128 + 100·sin(x²/9000)`:
//! no stretch of it looks like another. The middle row of an exported frame
//! is matched against the source row by normalised correlation, which gives
//! back where the window was, in source pixels, whatever the scaling and
//! whatever the gain or offset of the colour conversions. The test
//! checks the window in the middle, a hold reached through a cut (so the
//! moving crop is in source time), and the 9:16 output sizes.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use ae_core::ops::{OpId, SourceRange};
use ae_core::time::{Micros, Rational};
use ae_core::timemap::TimeMap;
use ae_export::{
    export_edited, Edits, ExportPreset, ExportRequest, ExportSettings, Framing, UpscaleReport,
};
use ae_frame::{
    Aspect, Centre, FollowMode, Hold, Reframe, Zoom, ZoomCentre, ZoomParams, ZoomStyle,
};
use ae_media::{available_h264_encoders, classify, probe, H264Encoder};
use ae_tasks::CancelToken;

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("reframe")
        .join("ação e enquadramento");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn encoders() -> Option<Vec<H264Encoder>> {
    let encoders = available_h264_encoders(Path::new("ffmpeg"));
    if encoders.is_empty() {
        assert!(
            std::env::var_os("AE_REQUIRE_H264").is_none(),
            "no H.264 encoder available, and AE_REQUIRE_H264 asks for a real export"
        );
        eprintln!("skipped: no H.264 encoder available");
        return None;
    }
    Some(encoders)
}

/// 3 s at 25 frames per second, 1920×1080, the chirp in grey.
fn ramp() -> PathBuf {
    let path = scratch("chirp.mkv");
    if path.exists() {
        return path;
    }
    let status = Command::new("ffmpeg")
        .args(["-hide_banner", "-v", "error", "-nostdin", "-y"])
        .args(["-f", "lavfi", "-i", "color=c=black:s=1920x1080:r=25:d=3"])
        .args([
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=3",
        ])
        .args([
            "-vf",
            "format=yuv444p,geq=lum='128+100*sin(X*X/9000)':cb=128:cr=128",
        ])
        .args(["-c:v", "ffv1", "-c:a", "flac"])
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success());
    path
}

/// One frame of `file` at `at_ms`, as grey.
fn frame_at(file: &Path, at_ms: i64, width: u32, height: u32) -> Vec<u8> {
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-ss"])
        .arg(format!("{}.{:03}", at_ms / 1000, at_ms % 1000))
        .arg("-i")
        .arg(file)
        .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "gray", "-"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout.len(), (width * height) as usize);
    output.stdout
}

/// The middle row of a frame, as numbers.
fn middle_row(frame: &[u8], width: u32, height: u32) -> Vec<f64> {
    let start = (height / 2 * width) as usize;
    frame[start..start + width as usize]
        .iter()
        .map(|&v| f64::from(v))
        .collect()
}

fn normalised(values: &[f64]) -> Vec<f64> {
    let n = values.len() as f64;
    let mean = values.iter().sum::<f64>() / n;
    let spread = (values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n)
        .sqrt()
        .max(1e-9);
    values.iter().map(|v| (v - mean) / spread).collect()
}

/// The source column of the left edge of the window: the shift, in steps of
/// a quarter pixel, where the exported row best matches the source row,
/// output column `c` showing source column `left + c · window / output`.
fn left_edge(frame: &[u8], width: u32, height: u32, window_width: f64) -> f64 {
    let source = middle_row(&frame_at(&ramp(), 1000, 1920, 1080), 1920, 1080);
    let exported = middle_row(frame, width, height);
    let step = window_width / f64::from(width);
    // Away from both ends, where the scaler blends with what is outside.
    let columns: Vec<usize> = ((width as usize / 20)..(width as usize * 19 / 20)).collect();
    let target = normalised(&columns.iter().map(|&c| exported[c]).collect::<Vec<_>>());
    let sample = |x: f64| {
        let i = (x.floor() as usize).min(source.len() - 2);
        let t = x - i as f64;
        source[i] * (1.0 - t) + source[i + 1] * t
    };
    let mut best = (f64::MIN, 0.0);
    let last = 1920.0 - window_width;
    let mut left = 0.0;
    while left <= last {
        let candidate = normalised(
            &columns
                .iter()
                .map(|&c| sample(left + c as f64 * step))
                .collect::<Vec<_>>(),
        );
        let score: f64 = candidate.iter().zip(&target).map(|(a, b)| a * b).sum();
        if score > best.0 {
            best = (score, left);
        }
        left += 0.25;
    }
    best.1
}

fn middle(_: Micros) -> Centre {
    Centre { x: 960.0, y: 540.0 }
}

struct Exported {
    path: PathBuf,
    width: u32,
    height: u32,
    upscale: UpscaleReport,
}

fn export(name: &str, preset: ExportPreset, reframe: &Reframe, cuts: &TimeMap) -> Option<Exported> {
    export_with(name, preset, Some(reframe), &[], cuts)
}

fn export_with(
    name: &str,
    preset: ExportPreset,
    reframe: Option<&Reframe>,
    zooms: &[Zoom],
    cuts: &TimeMap,
) -> Option<Exported> {
    let encoders = encoders()?;
    let input = ramp();
    let info = probe(Path::new("ffprobe"), &input).unwrap();
    let flags = classify(&info, &input);
    let output = scratch(name);
    let _ = std::fs::remove_file(&output);
    let request = ExportRequest {
        ffmpeg: Path::new("ffmpeg"),
        ffprobe: Path::new("ffprobe"),
        input: &input,
        output: &output,
        info: &info,
        flags: &flags,
        voice_track: 0,
        encoders: &encoders,
        settings: ExportSettings {
            preset,
            frame_rate: Some(Rational::new(25, 1).unwrap()),
            quality: None,
        },
    };
    let report = export_edited(
        &request,
        &Edits {
            cuts,
            gains: &[],
            subtitles: None,
            sound: None,
            voice: None,
            effects: None,
            overlays: &[],
            bumpers: Default::default(),
            framing: Some(Framing {
                reframe,
                zooms,
                follow: &middle,
                colour: None,
            }),
        },
        &CancelToken::new(),
        |_| {},
    )
    .unwrap();
    Some(Exported {
        path: output,
        width: report.width,
        height: report.height,
        upscale: report.upscale,
    })
}

fn reframe(aspect: Aspect, holds: Vec<Hold>) -> Reframe {
    Reframe {
        aspect,
        mode: FollowMode::Center,
        holds,
    }
}

#[test]
fn a_square_window_moves_to_a_hold_through_a_cut() {
    // The hold keeps the window centred on column 672 (left edge 132) from
    // 1.2 s to 2.6 s of the source; the cut removes 0.4 to 0.8 s, so the
    // output is 0.4 s behind the source after it.
    let hold = Hold {
        id: OpId(1),
        start: Micros::from_millis(1200),
        end: Micros::from_millis(2600),
        x: 0.35,
        y: 0.5,
    };
    let cuts = TimeMap::from_cuts(
        Micros::from_millis(3000),
        &[SourceRange::new(
            Micros::from_millis(400),
            Micros::from_millis(800),
        )],
    );
    let Some(out) = export(
        "quadrado.mp4",
        ExportPreset::Full1080,
        &reframe(Aspect::Square, vec![hold]),
        &cuts,
    ) else {
        return;
    };
    assert_eq!((out.width, out.height), (1080, 1080));
    let left =
        |out_ms: i64| left_edge(&frame_at(&out.path, out_ms, 1080, 1080), 1080, 1080, 1080.0);
    // Source 0.2 s: the middle. Source 1.9 s: the hold. Source 2.8 s: the middle again.
    let (before, during, after) = (left(200), left(1500), left(2400));
    assert!((before - 420.0).abs() <= 2.0, "before the hold: {before}");
    assert!((during - 132.0).abs() <= 2.0, "on the hold: {during}");
    assert!((after - 420.0).abs() <= 2.0, "after the hold: {after}");
    // Control: halfway up the ramp into the hold (source 1.35 s) the window is between.
    let ramp = left(950);
    assert!(ramp > 150.0 && ramp < 400.0, "on the ramp: {ramp}");
}

#[test]
fn a_vertical_window_fills_1080_by_1920_from_the_middle() {
    let cuts = TimeMap::from_cuts(Micros::from_millis(3000), &[]);
    let Some(out) = export(
        "vertical.mp4",
        ExportPreset::Full1080,
        &reframe(Aspect::Vertical, vec![]),
        &cuts,
    ) else {
        return;
    };
    assert_eq!((out.width, out.height), (1080, 1920));
    let left = left_edge(&frame_at(&out.path, 1000, 1080, 1920), 1080, 1920, 608.0);
    assert!(
        (left - 656.0).abs() <= 2.0,
        "middle of 1920 minus half of 608: {left}"
    );
}

#[test]
fn the_vertical_preset_makes_any_format_9_16() {
    let cuts = TimeMap::from_cuts(Micros::from_millis(3000), &[]);
    let Some(out) = export(
        "vertical de 4x5.mp4",
        ExportPreset::Vertical,
        &reframe(Aspect::Portrait, vec![]),
        &cuts,
    ) else {
        return;
    };
    assert_eq!((out.width, out.height), (1080, 1920));
}

#[test]
fn the_original_preset_keeps_the_window_size() {
    let cuts = TimeMap::from_cuts(Micros::from_millis(3000), &[]);
    let Some(out) = export(
        "original 4x5.mp4",
        ExportPreset::Original,
        &reframe(Aspect::Portrait, vec![]),
        &cuts,
    ) else {
        return;
    };
    assert_eq!((out.width, out.height), (864, 1080));
    let left = left_edge(&frame_at(&out.path, 1000, 864, 1080), 864, 1080, 864.0);
    assert!((left - 528.0).abs() <= 2.0, "{left}");
}

fn punch(id: i64, start_ms: i64, end_ms: i64, scale: f64) -> Zoom {
    Zoom {
        id: OpId(id),
        word_id: id,
        start: Micros::from_millis(start_ms),
        end: Micros::from_millis(end_ms),
        params: ZoomParams {
            scale,
            style: ZoomStyle::Punch,
            centre: ZoomCentre::Target,
        },
    }
}

#[test]
fn a_zoom_closes_in_on_the_reframing_window_and_warns() {
    // 1:1 of 1920×1080 in 1080×1080: the window has the output size, so the
    // format does not enlarge; a 2× zoom on the word at 1.0 to 1.6 s does.
    let cuts = TimeMap::from_cuts(Micros::from_millis(3000), &[]);
    let Some(out) = export_with(
        "zoom quadrado.mp4",
        ExportPreset::Full1080,
        Some(&reframe(Aspect::Square, vec![])),
        &[punch(7, 1000, 1600, 2.0)],
        &cuts,
    ) else {
        return;
    };
    assert_eq!((out.width, out.height), (1080, 1080));
    let left =
        |ms: i64, window: f64| left_edge(&frame_at(&out.path, ms, 1080, 1080), 1080, 1080, window);
    let before = left(600, 1080.0);
    assert!((before - 420.0).abs() <= 2.0, "before the zoom: {before}");
    // At the peak the window is 540 wide around the same centre.
    let peak = left(1300, 540.0);
    assert!((peak - 690.0).abs() <= 2.0, "at the peak: {peak}");
    // Back to the reframing window once the fall (1.75 to 2.05 s) is over.
    let after = left(2400, 1080.0);
    assert!((after - 420.0).abs() <= 2.0, "after the zoom: {after}");
    assert_eq!(out.upscale.format, None);
    assert_eq!(out.upscale.zooms.len(), 1);
    let warning = &out.upscale.zooms[0];
    assert_eq!(warning.ids, [OpId(7)]);
    assert_eq!(warning.at, Micros::from_millis(1000));
    assert!((warning.factor - 2.0).abs() < 1e-9, "{}", warning.factor);
}

#[test]
fn a_zoom_without_a_format_and_one_on_a_cut_word() {
    // The second zoom's word (2.2 s) is cut: it leaves the output, with
    // no warning. The first one is at 1.5× on the whole frame.
    let cuts = TimeMap::from_cuts(
        Micros::from_millis(3000),
        &[SourceRange::new(
            Micros::from_millis(2000),
            Micros::from_millis(2600),
        )],
    );
    let Some(out) = export_with(
        "zoom sem formato.mp4",
        ExportPreset::Original,
        None,
        &[punch(1, 500, 900, 1.5), punch(2, 2200, 2400, 1.8)],
        &cuts,
    ) else {
        return;
    };
    assert_eq!((out.width, out.height), (1920, 1080));
    let left =
        |ms: i64, window: f64| left_edge(&frame_at(&out.path, ms, 1920, 1080), 1920, 1080, window);
    let peak = left(700, 1280.0);
    assert!((peak - 320.0).abs() <= 2.0, "at the peak: {peak}");
    // Output 2.2 s is source 2.8 s, after the cut word: the whole frame.
    let whole = left(2200, 1920.0);
    assert!(whole.abs() <= 2.0, "the whole frame: {whole}");
    assert_eq!(out.upscale.format, None);
    let factors: Vec<f64> = out.upscale.zooms.iter().map(|w| w.factor).collect();
    assert_eq!(
        factors.len(),
        1,
        "only the zoom that stays warns: {factors:?}"
    );
    assert!((factors[0] - 1.5).abs() < 1e-9);
}

#[test]
fn a_vertical_window_of_hd_warns_about_the_format() {
    let cuts = TimeMap::from_cuts(Micros::from_millis(3000), &[]);
    let Some(out) = export_with(
        "aviso vertical.mp4",
        ExportPreset::Full1080,
        Some(&reframe(Aspect::Vertical, vec![])),
        &[],
        &cuts,
    ) else {
        return;
    };
    let factor = out.upscale.format.unwrap_or(0.0);
    assert!((factor - 1080.0 / 608.0).abs() < 1e-9, "{factor}");
    assert!(out.upscale.zooms.is_empty());
}
