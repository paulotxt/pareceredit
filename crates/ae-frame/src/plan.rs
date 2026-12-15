//! The path of the reframing window (ADR 0020, items 7 and 9).
//!
//! The path is derived, never stored: it is worked out from the detections
//! and the scenes each time the export or the preview needs it. Scene by
//! scene, in source frames:
//!
//! 1. the target of each frame ([`crate::track::target`]);
//! 2. the One Euro filter, forward and backward, so that it has no delay;
//! 3. a dead zone: the window stays put while the target is inside its
//!    central part, and is pulled along by the edge of that zone when the
//!    target leaves it. A still face gives a still window;
//! 4. the window is kept inside the frame;
//! 5. a Gaussian smoothing, again without delay, rounds off the moments
//!    when the window starts and stops following. It is a weighted mean of
//!    positions that are inside the frame, so its result is inside too.
//!
//! At a scene change everything starts again: the window jumps with the
//! picture instead of sliding from one shot to the next.

use serde::{Deserialize, Serialize};

use crate::geometry::Size;
use crate::one_euro::OneEuro;
use crate::track::{target, Detection, TrackParams};

/// The centre of the window in one frame, in source pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Centre {
    pub x: f64,
    pub y: f64,
}

/// Everything the path depends on besides the detections.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlanParams {
    pub track: TrackParams,
    /// Applied to the target, in window widths (and heights) per second.
    pub one_euro: OneEuro,
    /// The central part of the window, as a fraction of its sides, inside
    /// which the target does not move the window.
    pub dead_zone: f64,
    /// Standard deviation, in seconds, of the final smoothing.
    pub smooth_s: f64,
}

impl Default for PlanParams {
    fn default() -> Self {
        Self {
            track: TrackParams::default(),
            one_euro: OneEuro {
                min_cutoff: 0.5,
                beta: 2.0,
                d_cutoff: 1.0,
            },
            dead_zone: 0.2,
            smooth_s: 0.25,
        }
    }
}

/// The window in the middle of the frame, in every frame.
pub fn centre_path(source: Size, frames: u32) -> Vec<Centre> {
    let centre = Centre {
        x: f64::from(source.width) / 2.0,
        y: f64::from(source.height) / 2.0,
    };
    vec![centre; frames as usize]
}

/// The window following the face, frame by frame.
///
/// `scene_starts` are the first frames of the scenes after the first one;
/// unordered or out-of-range values are ignored. A scene with no face keeps
/// the window in the middle.
pub fn face_path(
    source: Size,
    window: Size,
    frames: u32,
    fps: f64,
    scene_starts: &[u32],
    detections: &[Detection],
    params: &PlanParams,
) -> Vec<Centre> {
    let mut bounds: Vec<u32> = scene_starts
        .iter()
        .copied()
        .filter(|&f| f > 0 && f < frames)
        .collect();
    bounds.sort_unstable();
    bounds.dedup();
    bounds.insert(0, 0);
    bounds.push(frames);

    let mut path = Vec::with_capacity(frames as usize);
    for scene in bounds.windows(2) {
        let (start, end) = (scene[0], scene[1]);
        path.extend(scene_path(
            source, window, start, end, fps, detections, params,
        ));
    }
    path
}

fn scene_path(
    source: Size,
    window: Size,
    start: u32,
    end: u32,
    fps: f64,
    detections: &[Detection],
    params: &PlanParams,
) -> Vec<Centre> {
    let (sw, sh) = (f64::from(source.width), f64::from(source.height));
    let (ww, wh) = (f64::from(window.width), f64::from(window.height));
    let Some(targets) = target(detections, start, end, (sw, sh), fps, &params.track) else {
        return centre_path(source, end - start);
    };

    // In window units, so that the parameters do not depend on the resolution.
    let dt = 1.0 / fps;
    let xs: Vec<f64> = targets.iter().map(|t| t.0 / ww).collect();
    let ys: Vec<f64> = targets.iter().map(|t| t.1 / wh).collect();
    let xs = params.one_euro.zero_phase(&xs, dt);
    let ys = params.one_euro.zero_phase(&ys, dt);

    let half_zone = params.dead_zone / 2.0;
    let follow = |values: &[f64], size: f64, limit: f64| -> Vec<f64> {
        let (low, high) = (size / 2.0, (limit - size / 2.0).max(size / 2.0));
        let mut centre = values.first().copied().unwrap_or(0.0);
        let mut out = Vec::with_capacity(values.len());
        for &value in values {
            if value - centre > half_zone {
                centre = value - half_zone;
            } else if centre - value > half_zone {
                centre = value + half_zone;
            }
            out.push((centre * size).clamp(low, high));
        }
        gaussian(&out, params.smooth_s * fps)
    };
    let x = follow(&xs, ww, sw);
    let y = follow(&ys, wh, sh);
    x.into_iter().zip(y).map(|(x, y)| Centre { x, y }).collect()
}

/// A Gaussian smoothing with edges held, `sigma` in samples.
fn gaussian(values: &[f64], sigma: f64) -> Vec<f64> {
    if sigma < 0.5 || values.len() < 2 {
        return values.to_vec();
    }
    let radius = (3.0 * sigma).ceil() as i64;
    let kernel: Vec<f64> = (-radius..=radius)
        .map(|i| (-((i * i) as f64) / (2.0 * sigma * sigma)).exp())
        .collect();
    let total: f64 = kernel.iter().sum();
    let last = values.len() as i64 - 1;
    (0..values.len() as i64)
        .map(|i| {
            kernel
                .iter()
                .zip(-radius..=radius)
                .map(|(k, offset)| k * values[(i + offset).clamp(0, last) as usize])
                .sum::<f64>()
                / total
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: Size = Size::new(1920, 1080);
    const WINDOW: Size = Size::new(608, 1080);

    fn face(frame: u32, cx: f64) -> Detection {
        Detection {
            frame,
            cx,
            cy: 0.5,
            w: 0.1,
            h: 0.18,
            score: 0.9,
        }
    }

    #[test]
    fn no_face_keeps_the_middle() {
        let path = face_path(SOURCE, WINDOW, 60, 30.0, &[], &[], &PlanParams::default());
        assert_eq!(path, centre_path(SOURCE, 60));
    }

    #[test]
    fn a_still_face_gives_a_still_window_on_it() {
        let detections: Vec<_> = (0..300).step_by(3).map(|f| face(f, 0.25)).collect();
        let path = face_path(
            SOURCE,
            WINDOW,
            300,
            30.0,
            &[],
            &detections,
            &PlanParams::default(),
        );
        assert!(
            path.iter().all(|c| (c.x - 480.0).abs() < 1e-6),
            "{:?}",
            path[0]
        );
    }

    #[test]
    fn the_window_stays_inside_the_frame() {
        let detections: Vec<_> = (0..300).step_by(3).map(|f| face(f, 0.01)).collect();
        let path = face_path(
            SOURCE,
            WINDOW,
            300,
            30.0,
            &[],
            &detections,
            &PlanParams::default(),
        );
        assert!(path
            .iter()
            .all(|c| c.x >= 304.0 - 1e-9 && c.x <= 1920.0 - 304.0 + 1e-9));
    }

    #[test]
    fn the_window_jumps_at_a_scene_change() {
        let detections: Vec<_> = (0..300)
            .step_by(3)
            .map(|f| face(f, if f < 150 { 0.25 } else { 0.75 }))
            .collect();
        let path = face_path(
            SOURCE,
            WINDOW,
            300,
            30.0,
            &[150],
            &detections,
            &PlanParams::default(),
        );
        assert!((path[149].x - 480.0).abs() < 1e-6);
        assert!((path[150].x - 1440.0).abs() < 1e-6);
    }

    #[test]
    fn gaussian_keeps_a_constant_and_smooths_a_step() {
        assert_eq!(gaussian(&[2.0; 10], 3.0), vec![2.0; 10]);
        let step: Vec<f64> = (0..40).map(|i| if i < 20 { 0.0 } else { 1.0 }).collect();
        let out = gaussian(&step, 3.0);
        assert!(out[19] > 0.3 && out[19] < 0.5 && out[20] > 0.5 && out[20] < 0.7);
    }
}
