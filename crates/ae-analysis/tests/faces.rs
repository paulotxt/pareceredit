//! The face pipeline end to end, with a simulated detector (ADR 0020,
//! items 3 and 22): a white square moves across a black 1280×720 picture,
//! FFmpeg decodes it at the analysis size, the detector finds the square by
//! its bright pixels, and the boxes come back on the right frames, as
//! fractions of the picture. The real model waits for B8.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use ae_analysis::faces::{detect_faces, FaceBox, FaceDetector, FaceError};
use ae_media::MediaError;
use ae_tasks::CancelToken;

const FPS: f64 = 30.0;

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("faces")
        .join(test)
        .join("ação e rostos");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Four seconds at 30 frames per second; a 120-pixel white square at
/// x = 80 + 200·t, y = 300 (top left corner).
fn make_clip(path: &Path) {
    let status = Command::new("ffmpeg")
        .args(["-hide_banner", "-v", "error", "-nostdin", "-y"])
        .args(["-f", "lavfi", "-i", "color=c=black:s=1280x720:r=30:d=4"])
        .args(["-f", "lavfi", "-i", "color=c=white:s=120x120:r=30:d=4"])
        .args(["-filter_complex", "[0][1]overlay=x='80+200*t':y=300"])
        .args(["-c:v", "ffv1", "-pix_fmt", "yuv444p"])
        .arg(path)
        .status()
        .unwrap();
    assert!(status.success());
}

/// Finds the box of the pixels brighter than 200.
struct Bright {
    calls: u32,
}

impl FaceDetector for Bright {
    fn detect(&mut self, rgb: &[u8], width: u32, height: u32) -> Result<Vec<FaceBox>, FaceError> {
        self.calls += 1;
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
        for (index, pixel) in rgb.chunks_exact(3).enumerate() {
            if pixel.iter().all(|&v| v > 200) {
                let (x, y) = (index as u32 % width, index as u32 / width);
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
            }
        }
        if x1 == 0 {
            return Ok(Vec::new());
        }
        let (w, h) = (f64::from(width), f64::from(height));
        Ok(vec![FaceBox {
            cx: f64::from(x0 + x1) / 2.0 / w,
            cy: f64::from(y0 + y1) / 2.0 / h,
            w: f64::from(x1 - x0) / w,
            h: f64::from(y1 - y0) / h,
            score: 0.9,
        }])
    }
}

#[test]
fn boxes_come_back_on_their_frames_as_fractions() {
    let dir = scratch("fractions");
    let clip = dir.join("quadrado em movimento.mkv");
    make_clip(&clip);
    let mut detector = Bright { calls: 0 };
    let mut progress = Vec::new();
    let detections = detect_faces(
        Path::new("ffmpeg"),
        &clip,
        (1280, 720),
        FPS,
        &[47],
        &mut detector,
        &CancelToken::new(),
        |n| progress.push(n),
    )
    .unwrap();

    // 120 frames: every third (40) and the scene start at 47.
    let frames: Vec<u32> = detections.iter().map(|d| d.frame).collect();
    let mut expected: Vec<u32> = (0..120).step_by(3).collect();
    expected.push(47);
    expected.sort_unstable();
    assert_eq!(frames, expected);
    assert_eq!(detector.calls, 41);
    assert_eq!(progress.last(), Some(&120));

    for d in &detections {
        let t = f64::from(d.frame) / FPS;
        let cx = (80.0 + 200.0 * t).round() + 60.0;
        // One pixel of the 640-wide analysis picture is 2 of the source.
        assert!(
            (d.cx * 1280.0 - cx).abs() <= 3.0,
            "frame {}: {} vs {cx}",
            d.frame,
            d.cx * 1280.0
        );
        assert!(
            (d.cy * 720.0 - 360.0).abs() <= 3.0,
            "frame {}: {}",
            d.frame,
            d.cy * 720.0
        );
        assert!(
            (d.w * 1280.0 - 120.0).abs() <= 4.0,
            "frame {}: {}",
            d.frame,
            d.w * 1280.0
        );
    }
}

#[test]
fn cancelling_stops_the_detection() {
    let dir = scratch("cancel");
    let clip = dir.join("quadrado.mkv");
    make_clip(&clip);
    let cancel = CancelToken::new();
    cancel.cancel();
    let mut detector = Bright { calls: 0 };
    let result = detect_faces(
        Path::new("ffmpeg"),
        &clip,
        (1280, 720),
        FPS,
        &[],
        &mut detector,
        &cancel,
        |_| {},
    );
    assert!(
        matches!(result, Err(FaceError::Media(MediaError::Cancelled))),
        "{result:?}"
    );
    assert_eq!(detector.calls, 0);
}

#[test]
fn an_unreadable_file_is_an_error() {
    let dir = scratch("unreadable");
    let clip = dir.join("não é vídeo.mkv");
    std::fs::write(&clip, b"not a video").unwrap();
    let mut detector = Bright { calls: 0 };
    let result = detect_faces(
        Path::new("ffmpeg"),
        &clip,
        (1280, 720),
        FPS,
        &[],
        &mut detector,
        &CancelToken::new(),
        |_| {},
    );
    assert!(
        matches!(result, Err(FaceError::Media(MediaError::Ffmpeg { .. }))),
        "{result:?}"
    );
}
