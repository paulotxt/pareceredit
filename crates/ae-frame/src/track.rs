//! From face detections to one target per frame (ADR 0020, item 8).
//!
//! Detections arrive about ten times a second, with noise, misses and the
//! odd false face. Inside a scene they are chained into tracks; a track seen
//! fewer than three times is dropped as a false face. The target is the
//! largest track, kept until another is 1.5 times larger for a second or the
//! target ends. Between two sightings the position is interpolated, before
//! the first and after the last it is held: the export knows the whole
//! scene, so it may look ahead.

use serde::{Deserialize, Serialize};

/// One face found in one frame. Coordinates are fractions of the source
/// frame, already rotated to how it is shown.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Detection {
    /// Index of the source frame.
    pub frame: u32,
    /// Centre of the box.
    pub cx: f64,
    pub cy: f64,
    /// Size of the box.
    pub w: f64,
    pub h: f64,
    pub score: f32,
}

/// How detections become a target.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrackParams {
    /// Detections below this confidence are dropped.
    pub min_score: f32,
    /// Overlapping boxes above this IoU keep only the most confident.
    pub nms_iou: f64,
    /// A track seen fewer times than this is a false face.
    pub min_sightings: usize,
    /// A track is continued across at most this many seconds without a
    /// sighting.
    pub max_gap_s: f64,
    /// A detection joins a track when its centre is within this many box
    /// widths of the track's last box.
    pub join_widths: f64,
    /// Another face takes over when it is this many times larger...
    pub switch_ratio: f64,
    /// ...for this many seconds in a row.
    pub switch_hold_s: f64,
}

impl Default for TrackParams {
    fn default() -> Self {
        Self {
            min_score: 0.6,
            nms_iou: 0.3,
            min_sightings: 3,
            max_gap_s: 1.0,
            join_widths: 1.0,
            switch_ratio: 1.5,
            switch_hold_s: 1.0,
        }
    }
}

/// A box in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Box2 {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Box2 {
    fn iou(&self, other: &Self) -> f64 {
        let overlap = |a: f64, aw: f64, b: f64, bw: f64| {
            ((a + aw / 2.0).min(b + bw / 2.0) - (a - aw / 2.0).max(b - bw / 2.0)).max(0.0)
        };
        let inter =
            overlap(self.x, self.w, other.x, other.w) * overlap(self.y, self.h, other.y, other.h);
        let union = self.w * self.h + other.w * other.h - inter;
        if union > 0.0 {
            inter / union
        } else {
            0.0
        }
    }
}

struct Track {
    sightings: Vec<(u32, Box2)>,
}

impl Track {
    fn first(&self) -> u32 {
        self.sightings.first().map_or(0, |s| s.0)
    }
    fn last(&self) -> u32 {
        self.sightings.last().map_or(0, |s| s.0)
    }
    fn alive(&self, frame: u32) -> bool {
        (self.first()..=self.last()).contains(&frame)
    }
    fn mean_width(&self) -> f64 {
        self.sightings.iter().map(|s| s.1.w).sum::<f64>() / self.sightings.len().max(1) as f64
    }
    /// The box at `frame`, interpolated between sightings and held outside.
    fn at(&self, frame: u32) -> Option<Box2> {
        let after = self.sightings.partition_point(|s| s.0 < frame);
        match (
            after.checked_sub(1).map(|i| self.sightings[i]),
            self.sightings.get(after),
        ) {
            (_, Some(&(f, b))) if f == frame => Some(b),
            (Some((f0, b0)), Some(&(f1, b1))) => {
                let t = f64::from(frame - f0) / f64::from(f1 - f0);
                Some(Box2 {
                    x: b0.x + (b1.x - b0.x) * t,
                    y: b0.y + (b1.y - b0.y) * t,
                    w: b0.w + (b1.w - b0.w) * t,
                    h: b0.h + (b1.h - b0.h) * t,
                })
            }
            (Some((_, b)), None) | (None, Some(&(_, b))) => Some(b),
            (None, None) => None,
        }
    }
}

/// The target of each frame of the scene `start..end`, as a centre in
/// pixels, or `None` when the scene has no face at all.
///
/// `detections` may hold any frames; only those of the scene are read.
pub fn target(
    detections: &[Detection],
    start: u32,
    end: u32,
    frame_size: (f64, f64),
    fps: f64,
    params: &TrackParams,
) -> Option<Vec<(f64, f64)>> {
    let tracks = tracks(detections, start, end, frame_size, fps, params);
    if tracks.is_empty() || end <= start {
        return None;
    }
    let hold = (params.switch_hold_s * fps).round().max(1.0) as u32;

    // The track followed at each frame.
    let mut chosen = Vec::with_capacity((end - start) as usize);
    let largest_alive = |frame: u32| {
        tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| t.alive(frame))
            .max_by(|a, b| a.1.mean_width().total_cmp(&b.1.mean_width()))
            .map(|(i, _)| i)
    };
    // Before any track is alive, the first one to appear.
    let first_to_appear = tracks
        .iter()
        .enumerate()
        .min_by_key(|(_, t)| t.first())
        .map(|(i, _)| i)
        .unwrap_or(0);
    let mut current = largest_alive(start).unwrap_or(first_to_appear);
    let mut challenger: Option<(usize, u32)> = None;
    for frame in start..end {
        if !tracks[current].alive(frame) {
            if let Some(next) = largest_alive(frame) {
                current = next;
                challenger = None;
            }
        }
        match larger_rival(&tracks, current, frame, params.switch_ratio) {
            Some(rival) => {
                let since = match challenger {
                    Some((previous, since)) if previous == rival => since,
                    _ => frame,
                };
                if frame + 1 - since >= hold {
                    current = rival;
                    challenger = None;
                } else {
                    challenger = Some((rival, since));
                }
            }
            None => challenger = None,
        }
        chosen.push(current);
    }

    // Between two stretches of different tracks, the position glides from the
    // last box of one to the first box of the next.
    let mut centres = Vec::with_capacity(chosen.len());
    for (offset, &index) in chosen.iter().enumerate() {
        let frame = start + offset as u32;
        let track = &tracks[index];
        let b = if track.alive(frame) {
            track.at(frame)
        } else {
            bridge(&tracks, &chosen, start, offset)
        };
        let b = b.or_else(|| track.at(frame));
        centres.push(b.map_or((frame_size.0 / 2.0, frame_size.1 / 2.0), |b| (b.x, b.y)));
    }
    Some(centres)
}

/// A track alive at `frame` that is `ratio` times wider than `current` there.
fn larger_rival(tracks: &[Track], current: usize, frame: u32, ratio: f64) -> Option<usize> {
    let width = tracks[current].at(frame)?.w;
    tracks
        .iter()
        .enumerate()
        .filter(|(i, t)| *i != current && t.alive(frame))
        .filter_map(|(i, t)| t.at(frame).map(|b| (i, b.w)))
        .filter(|(_, w)| *w >= width * ratio)
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// The position at a frame where the chosen track is not alive: between the
/// last sighting of the previous chosen stretch and the first of the next.
fn bridge(tracks: &[Track], chosen: &[usize], start: u32, offset: usize) -> Option<Box2> {
    let frame = start + offset as u32;
    let before = chosen[..offset]
        .iter()
        .rev()
        .map(|&i| &tracks[i])
        .find(|t| t.last() < frame)
        .map(|t| (t.last(), t.sightings.last().map(|s| s.1)));
    let after = chosen[offset..]
        .iter()
        .map(|&i| &tracks[i])
        .find(|t| t.first() > frame)
        .map(|t| (t.first(), t.sightings.first().map(|s| s.1)));
    match (before, after) {
        (Some((f0, Some(b0))), Some((f1, Some(b1)))) => {
            let t = f64::from(frame - f0) / f64::from(f1 - f0);
            Some(Box2 {
                x: b0.x + (b1.x - b0.x) * t,
                y: b0.y + (b1.y - b0.y) * t,
                w: b0.w + (b1.w - b0.w) * t,
                h: b0.h + (b1.h - b0.h) * t,
            })
        }
        (Some((_, b)), None) | (None, Some((_, b))) => b,
        _ => None,
    }
}

/// The tracks of the scene `start..end`, false faces dropped.
fn tracks(
    detections: &[Detection],
    start: u32,
    end: u32,
    (width, height): (f64, f64),
    fps: f64,
    params: &TrackParams,
) -> Vec<Track> {
    let max_gap = (params.max_gap_s * fps).round() as u32;
    let mut in_scene: Vec<(u32, Box2, f32)> = detections
        .iter()
        .filter(|d| d.frame >= start && d.frame < end && d.score >= params.min_score)
        .map(|d| {
            let b = Box2 {
                x: d.cx * width,
                y: d.cy * height,
                w: d.w * width,
                h: d.h * height,
            };
            (d.frame, b, d.score)
        })
        .collect();
    in_scene.sort_by(|a, b| a.0.cmp(&b.0).then(b.2.total_cmp(&a.2)));

    let mut tracks: Vec<Track> = Vec::new();
    let mut index = 0;
    while index < in_scene.len() {
        let frame = in_scene[index].0;
        let end_of_frame = in_scene[index..]
            .iter()
            .position(|d| d.0 != frame)
            .map_or(in_scene.len(), |p| index + p);
        // Non-maximum suppression: most confident first.
        let mut kept: Vec<Box2> = Vec::new();
        for &(_, b, _) in &in_scene[index..end_of_frame] {
            if kept.iter().all(|k| k.iou(&b) <= params.nms_iou) {
                kept.push(b);
            }
        }
        // The closest pairs of track and detection join first, so that a
        // false face near the true one never takes its place.
        let mut pairs: Vec<(usize, usize, f64)> = Vec::new();
        for (ti, t) in tracks.iter().enumerate() {
            let Some(&(last_frame, last)) = t.sightings.last() else {
                continue;
            };
            if last_frame >= frame || frame - last_frame > max_gap {
                continue;
            }
            for (di, b) in kept.iter().enumerate() {
                let distance =
                    ((b.x - last.x).powi(2) + (b.y - last.y).powi(2)).sqrt() / last.w.max(b.w);
                if distance <= params.join_widths {
                    pairs.push((ti, di, distance));
                }
            }
        }
        pairs.sort_by(|a, b| a.2.total_cmp(&b.2));
        let mut track_taken = vec![false; tracks.len()];
        let mut detection_taken = vec![false; kept.len()];
        for (ti, di, _) in pairs {
            if !track_taken[ti] && !detection_taken[di] {
                track_taken[ti] = true;
                detection_taken[di] = true;
                tracks[ti].sightings.push((frame, kept[di]));
            }
        }
        for (b, taken) in kept.into_iter().zip(detection_taken) {
            if !taken {
                tracks.push(Track {
                    sightings: vec![(frame, b)],
                });
            }
        }
        index = end_of_frame;
    }
    tracks.retain(|t| t.sightings.len() >= params.min_sightings);
    for track in &mut tracks {
        track.sightings = median_of_five(&track.sightings);
    }
    tracks
}

/// Each sighting replaced by the median of itself and up to two neighbours
/// on each side (fewer near the ends, always as many on both), axis by axis. An isolated wrong sighting (a false face that
/// joined the track while the true one was missed) disappears; a steady
/// movement is unchanged, since the median of a straight line is the line.
fn median_of_five(sightings: &[(u32, Box2)]) -> Vec<(u32, Box2)> {
    let n = sightings.len();
    (0..n)
        .map(|i| {
            // Symmetric, so that the first and last sightings stay put.
            let radius = 2.min(i).min(n - 1 - i);
            let (from, to) = (i - radius, i + radius + 1);
            let median = |get: fn(&Box2) -> f64| {
                let mut values: Vec<f64> = sightings[from..to].iter().map(|s| get(&s.1)).collect();
                values.sort_by(f64::total_cmp);
                let mid = values.len() / 2;
                if values.len() % 2 == 1 {
                    values[mid]
                } else {
                    (values[mid - 1] + values[mid]) / 2.0
                }
            };
            let b = Box2 {
                x: median(|b| b.x),
                y: median(|b| b.y),
                w: median(|b| b.w),
                h: median(|b| b.h),
            };
            (sightings[i].0, b)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(frame: u32, cx: f64, w: f64) -> Detection {
        Detection {
            frame,
            cx,
            cy: 0.5,
            w,
            h: w * 16.0 / 9.0,
            score: 0.9,
        }
    }

    #[test]
    fn no_face_gives_no_target() {
        assert!(target(&[], 0, 30, (1920.0, 1080.0), 30.0, &TrackParams::default()).is_none());
    }

    #[test]
    fn a_lone_false_face_is_dropped() {
        let detections = [face(3, 0.2, 0.1), face(6, 0.8, 0.1), face(9, 0.5, 0.1)];
        assert!(target(
            &detections,
            0,
            30,
            (1920.0, 1080.0),
            30.0,
            &TrackParams::default()
        )
        .is_none());
    }

    #[test]
    fn positions_are_interpolated_and_held() {
        let detections: Vec<_> = [3, 6, 9]
            .iter()
            .map(|&f| face(f, f64::from(f) / 30.0, 0.1))
            .collect();
        let centres = target(
            &detections,
            0,
            15,
            (1920.0, 1080.0),
            30.0,
            &TrackParams::default(),
        )
        .unwrap();
        assert_eq!(centres.len(), 15);
        let x = |f: usize| centres[f].0 / 1920.0;
        assert!((x(0) - 0.1).abs() < 1e-9, "held before the first sighting");
        assert!((x(4) - 4.0 / 30.0).abs() < 1e-9, "interpolated");
        assert!((x(14) - 0.3).abs() < 1e-9, "held after the last sighting");
    }

    #[test]
    fn a_much_larger_face_takes_over_after_a_second() {
        let mut detections = Vec::new();
        for f in (0..120).step_by(3) {
            detections.push(face(f, 0.2, 0.05));
            if f >= 30 {
                detections.push(face(f, 0.8, 0.1));
            }
        }
        let centres = target(
            &detections,
            0,
            120,
            (1920.0, 1080.0),
            30.0,
            &TrackParams::default(),
        )
        .unwrap();
        let x = |f: usize| centres[f].0 / 1920.0;
        assert!((x(45) - 0.2).abs() < 1e-9, "not yet: {}", x(45));
        assert!((x(70) - 0.8).abs() < 1e-9, "switched: {}", x(70));
    }

    #[test]
    fn a_gap_inside_a_scene_is_bridged() {
        // Seen until frame 30, then again from frame 90 further right: the
        // gap is longer than a second, so these are two tracks.
        let mut detections = Vec::new();
        for f in (0..=30).step_by(3) {
            detections.push(face(f, 0.3, 0.1));
        }
        for f in (90..=120).step_by(3) {
            detections.push(face(f, 0.6, 0.1));
        }
        let centres = target(
            &detections,
            0,
            121,
            (1920.0, 1080.0),
            30.0,
            &TrackParams::default(),
        )
        .unwrap();
        let x = |f: usize| centres[f].0 / 1920.0;
        assert!((x(60) - 0.45).abs() < 1e-9, "midway: {}", x(60));
    }
}
