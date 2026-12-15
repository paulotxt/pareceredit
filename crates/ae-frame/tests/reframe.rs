//! S9-A1, by the rule of ADR 0020 (item 22), fixed before measuring.
//!
//! A face moves along a known path in a simulated 1920×1080 (or 1080×1920)
//! source at 30 frames per second for 60 s. The detector is simulated as the
//! real one will run (ten times a second and on the first frame of each
//! scene), with Gaussian noise of 12 px on the centre and 5% on the size,
//! 10% of detections missed and 2% false faces. The window path is planned
//! from these detections only. Then, for each trajectory × format, over the
//! ten measurement seeds:
//!
//! - the true box of the face is wholly inside the window in at least 98%
//!   of the frames;
//! - the RMS of the second difference of the window centre is at most
//!   1.0 output pixel per frame²;
//! - where the true face stands still, the RMS of the first difference is
//!   at most 0.25 output pixel per frame.
//!
//! Controls: a window centred on each raw detection must fail the jitter
//! limits, and a window centred on the true face must pass everything.
//!
//! Each pair prints one `METRIC` line that `cargo xtask accept --sprint 9`
//! reads. The seeds 1 to 20 are for tuning only (`calibrate`, ignored by
//! default); the seeds 1001 to 1010 are for measuring only.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::f64::consts::PI;

use ae_frame::{face_path, window_size, Aspect, Centre, Detection, PlanParams, Size};

const FPS: f64 = 30.0;
const FRAMES: u32 = 1800;
/// Every vertical format of the 1080p presets is 1080 pixels wide.
const OUTPUT_WIDTH: f64 = 1080.0;
const ACCEL_LIMIT: f64 = 1.0;
const TREMOR_LIMIT: f64 = 0.25;
const IN_FRAME_MIN: f64 = 0.98;
const CALIBRATION_SEEDS: std::ops::RangeInclusive<u64> = 1..=20;
const MEASUREMENT_SEEDS: std::ops::RangeInclusive<u64> = 1001..=1010;

/// SplitMix64: small, fixed and enough for noise.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Uniform in [0, 1).
    fn uniform(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.uniform()
    }
    /// Standard normal, by Box–Muller.
    fn normal(&mut self) -> f64 {
        let u = self.uniform().max(1e-12);
        let v = self.uniform();
        (-2.0 * u.ln()).sqrt() * (2.0 * PI * v).cos()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scenario {
    Still,
    Pan,
    Crossing,
    SceneJumps,
    Occlusion,
    PortraitPan,
}

impl Scenario {
    const ALL: [Self; 6] = [
        Self::Still,
        Self::Pan,
        Self::Crossing,
        Self::SceneJumps,
        Self::Occlusion,
        Self::PortraitPan,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Still => "parada",
            Self::Pan => "panoramica",
            Self::Crossing => "travessia",
            Self::SceneJumps => "troca_de_cena",
            Self::Occlusion => "oclusao",
            Self::PortraitPan => "fonte_vertical",
        }
    }

    fn aspects(self) -> &'static [Aspect] {
        match self {
            Self::PortraitPan => &[Aspect::Square, Aspect::Portrait],
            _ => &Aspect::ALL,
        }
    }

    fn source(self) -> Size {
        match self {
            Self::PortraitPan => Size::new(1080, 1920),
            _ => Size::new(1920, 1080),
        }
    }
}

/// The true face, frame by frame.
struct Truth {
    source: Size,
    /// Centre x, centre y, width, height, in pixels.
    boxes: Vec<(f64, f64, f64, f64)>,
    scene_starts: Vec<u32>,
    /// Frames where the true face stands still (for the tremor).
    still: Vec<bool>,
    /// Frames without any detection.
    occluded: Vec<bool>,
}

fn truth(scenario: Scenario, rng: &mut Rng) -> Truth {
    let source = scenario.source();
    let mut boxes = Vec::with_capacity(FRAMES as usize);
    let mut still = vec![false; FRAMES as usize];
    let mut occluded = vec![false; FRAMES as usize];
    let mut scene_starts = Vec::new();
    let mut jump_x = rng.range(300.0, 1620.0);
    for frame in 0..FRAMES {
        let t = f64::from(frame) / FPS;
        // Between 160 and 320 pixels wide, changing slowly.
        let width = 240.0 + 80.0 * (2.0 * PI * t / 20.0).sin();
        let (x, y, w) = match scenario {
            Scenario::Still => {
                still[frame as usize] = true;
                (700.0, 432.0, 240.0)
            }
            Scenario::Pan | Scenario::Occlusion => {
                if scenario == Scenario::Occlusion {
                    // 2 s without any detection every 15 s.
                    occluded[frame as usize] = (t - 5.0).rem_euclid(15.0) < 2.0 && t >= 5.0;
                }
                (960.0 + 500.0 * (2.0 * PI * t / 12.0).sin(), 432.0, width)
            }
            Scenario::Crossing => {
                // 8 s across with a cosine ramp, 4 s still, 8 s back, 4 s still.
                let phase = t.rem_euclid(24.0);
                let ramp = |s: f64| (1.0 - (PI * s / 8.0).cos()) / 2.0;
                let along = if phase < 8.0 {
                    ramp(phase)
                } else if phase < 12.0 {
                    1.0
                } else if phase < 20.0 {
                    1.0 - ramp(phase - 12.0)
                } else {
                    0.0
                };
                (300.0 + 1320.0 * along, 432.0, width)
            }
            Scenario::SceneJumps => {
                if frame > 0 && frame % 210 == 0 {
                    scene_starts.push(frame);
                    jump_x = rng.range(300.0, 1620.0);
                }
                still[frame as usize] = true;
                (jump_x, 432.0, width)
            }
            Scenario::PortraitPan => (540.0, 960.0 + 400.0 * (2.0 * PI * t / 10.0).sin(), width),
        };
        boxes.push((x, y, w, w * 1.2));
    }
    Truth {
        source,
        boxes,
        scene_starts,
        still,
        occluded,
    }
}

/// The simulated detector of ADR 0020, item 22.
fn detect(truth: &Truth, rng: &mut Rng) -> Vec<Detection> {
    let (sw, sh) = (
        f64::from(truth.source.width),
        f64::from(truth.source.height),
    );
    let mut detections = Vec::new();
    for frame in 0..FRAMES {
        let scheduled = frame % 3 == 0 || truth.scene_starts.contains(&frame);
        if !scheduled || truth.occluded[frame as usize] {
            continue;
        }
        let (x, y, w, h) = truth.boxes[frame as usize];
        if rng.uniform() >= 0.10 {
            let scale = 1.0 + 0.05 * rng.normal();
            detections.push(Detection {
                frame,
                cx: (x + 12.0 * rng.normal()) / sw,
                cy: (y + 12.0 * rng.normal()) / sh,
                w: w * scale / sw,
                h: h * scale / sh,
                score: rng.range(0.75, 0.99) as f32,
            });
        }
        if rng.uniform() < 0.02 {
            let scale = rng.range(0.8, 1.2);
            detections.push(Detection {
                frame,
                cx: rng.range(0.05, 0.95),
                cy: rng.range(0.05, 0.95),
                w: w * scale / sw,
                h: h * scale / sh,
                score: rng.range(0.6, 0.9) as f32,
            });
        }
    }
    detections
}

/// Keeps a centre where the window stays inside the frame.
fn clamp(source: Size, window: Size, x: f64, y: f64) -> Centre {
    let (sw, sh) = (f64::from(source.width), f64::from(source.height));
    let (ww, wh) = (f64::from(window.width), f64::from(window.height));
    Centre {
        x: x.clamp(ww / 2.0, sw - ww / 2.0),
        y: y.clamp(wh / 2.0, sh - wh / 2.0),
    }
}

/// Control: the window on the most confident detection of the latest
/// detected frame, without any smoothing.
fn raw_path(truth: &Truth, window: Size, detections: &[Detection]) -> Vec<Centre> {
    let (sw, sh) = (
        f64::from(truth.source.width),
        f64::from(truth.source.height),
    );
    let mut centre = clamp(truth.source, window, sw / 2.0, sh / 2.0);
    let mut path = Vec::with_capacity(FRAMES as usize);
    for frame in 0..FRAMES {
        if let Some(best) = detections
            .iter()
            .filter(|d| d.frame == frame)
            .max_by(|a, b| a.score.total_cmp(&b.score))
        {
            centre = clamp(truth.source, window, best.cx * sw, best.cy * sh);
        }
        path.push(centre);
    }
    path
}

/// Control: the window on the true face.
fn truth_path(truth: &Truth, window: Size) -> Vec<Centre> {
    truth
        .boxes
        .iter()
        .map(|&(x, y, _, _)| clamp(truth.source, window, x, y))
        .collect()
}

/// Sums over one run, pooled over the seeds.
#[derive(Default, Debug, Clone, Copy)]
struct Tally {
    frames: u64,
    inside: u64,
    accel_sq: f64,
    accel_n: u64,
    tremor_sq: f64,
    tremor_n: u64,
}

impl Tally {
    fn add(&mut self, truth: &Truth, window: Size, path: &[Centre]) {
        let (ww, wh) = (f64::from(window.width), f64::from(window.height));
        let scale = OUTPUT_WIDTH / ww;
        let cut = |frame: u32| truth.scene_starts.contains(&frame);
        for (frame, (centre, &(x, y, w, h))) in path.iter().zip(&truth.boxes).enumerate() {
            self.frames += 1;
            let inside = x - w / 2.0 >= centre.x - ww / 2.0
                && x + w / 2.0 <= centre.x + ww / 2.0
                && y - h / 2.0 >= centre.y - wh / 2.0
                && y + h / 2.0 <= centre.y + wh / 2.0;
            self.inside += u64::from(inside);
            let frame = frame as u32;
            if frame >= 1 && !cut(frame) {
                let (a, b) = (path[frame as usize - 1], path[frame as usize]);
                let both_still = truth.still[frame as usize - 1] && truth.still[frame as usize];
                if both_still {
                    self.tremor_sq += ((b.x - a.x) * scale).powi(2) + ((b.y - a.y) * scale).powi(2);
                    self.tremor_n += 1;
                }
            }
            if frame >= 1 && frame + 1 < FRAMES && !cut(frame) && !cut(frame + 1) {
                let (a, b, c) = (
                    path[frame as usize - 1],
                    path[frame as usize],
                    path[frame as usize + 1],
                );
                let ddx = (c.x - 2.0 * b.x + a.x) * scale;
                let ddy = (c.y - 2.0 * b.y + a.y) * scale;
                self.accel_sq += ddx * ddx + ddy * ddy;
                self.accel_n += 1;
            }
        }
    }

    fn in_frame(&self) -> f64 {
        self.inside as f64 / self.frames.max(1) as f64
    }
    fn accel(&self) -> f64 {
        (self.accel_sq / self.accel_n.max(1) as f64).sqrt()
    }
    /// `None` where the true face never stands still.
    fn tremor(&self) -> Option<f64> {
        (self.tremor_n > 0).then(|| (self.tremor_sq / self.tremor_n as f64).sqrt())
    }
    fn passes(&self) -> bool {
        self.in_frame() >= IN_FRAME_MIN
            && self.accel() <= ACCEL_LIMIT
            && self.tremor().is_none_or(|t| t <= TREMOR_LIMIT)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Path {
    Planner,
    Raw,
    Truth,
}

impl Path {
    fn name(self) -> &'static str {
        match self {
            Self::Planner => "planner",
            Self::Raw => "raw",
            Self::Truth => "truth",
        }
    }
}

fn measure(
    scenario: Scenario,
    aspect: Aspect,
    seeds: std::ops::RangeInclusive<u64>,
    path: Path,
    params: &PlanParams,
) -> Tally {
    let mut tally = Tally::default();
    for seed in seeds {
        // One stream per scenario and seed, the same for every format and path.
        let mut rng = Rng(seed.wrapping_mul(0x1000_0001).wrapping_add(scenario as u64));
        let truth = truth(scenario, &mut rng);
        let detections = detect(&truth, &mut rng);
        let window = window_size(truth.source, aspect);
        let centres = match path {
            Path::Planner => face_path(
                truth.source,
                window,
                FRAMES,
                FPS,
                &truth.scene_starts,
                &detections,
                params,
            ),
            Path::Raw => raw_path(&truth, window, &detections),
            Path::Truth => truth_path(&truth, window),
        };
        tally.add(&truth, window, &centres);
    }
    tally
}

fn pairs() -> impl Iterator<Item = (Scenario, Aspect)> {
    Scenario::ALL
        .into_iter()
        .flat_map(|s| s.aspects().iter().map(move |&a| (s, a)))
}

fn metric_line(path: Path, scenario: Scenario, aspect: Aspect, tally: &Tally) -> String {
    let value = serde_json::json!({
        "path": path.name(),
        "scenario": scenario.name(),
        "aspect": aspect.label(),
        "frames": tally.frames,
        "in_frame": tally.in_frame(),
        "accel_px": tally.accel(),
        "tremor_px": tally.tremor(),
    });
    format!("METRIC {value}")
}

#[test]
fn s9_a1_planner_keeps_the_face_in_a_steady_window() {
    let params = PlanParams::default();
    let mut failures = Vec::new();
    for (scenario, aspect) in pairs() {
        let tally = measure(scenario, aspect, MEASUREMENT_SEEDS, Path::Planner, &params);
        println!("{}", metric_line(Path::Planner, scenario, aspect, &tally));
        if !tally.passes() {
            failures.push(format!("{} {}: {tally:?}", scenario.name(), aspect.label()));
        }
    }
    assert!(
        failures.is_empty(),
        "S9-A1 failed:\n{}",
        failures.join("\n")
    );
}

#[test]
fn s9_a1_controls() {
    let params = PlanParams::default();
    for (scenario, aspect) in pairs() {
        let truth = measure(scenario, aspect, MEASUREMENT_SEEDS, Path::Truth, &params);
        println!("{}", metric_line(Path::Truth, scenario, aspect, &truth));
        assert!(
            truth.passes() && truth.inside == truth.frames,
            "the true path must pass: {} {} {truth:?}",
            scenario.name(),
            aspect.label()
        );

        let raw = measure(scenario, aspect, MEASUREMENT_SEEDS, Path::Raw, &params);
        println!("{}", metric_line(Path::Raw, scenario, aspect, &raw));
        if matches!(
            scenario,
            Scenario::Still | Scenario::Pan | Scenario::Crossing
        ) {
            assert!(
                raw.accel() > ACCEL_LIMIT,
                "raw must fail the acceleration: {} {raw:?}",
                scenario.name()
            );
            // Of trajectories 1 to 3, only the still one has a tremor measure.
            if let Some(tremor) = raw.tremor() {
                assert!(
                    tremor > TREMOR_LIMIT,
                    "raw must fail the tremor: {} {raw:?}",
                    scenario.name()
                );
            }
        }
    }
}

#[test]
fn the_measurement_is_repeatable() {
    let params = PlanParams::default();
    let a = measure(
        Scenario::Crossing,
        Aspect::Vertical,
        1001..=1002,
        Path::Planner,
        &params,
    );
    let b = measure(
        Scenario::Crossing,
        Aspect::Vertical,
        1001..=1002,
        Path::Planner,
        &params,
    );
    assert_eq!(a.inside, b.inside);
    assert_eq!(a.accel_sq.to_bits(), b.accel_sq.to_bits());
}

/// Tuning, on the calibration seeds only: `cargo test -p ae-frame --test
/// reframe calibrate -- --ignored --nocapture`.
#[test]
#[ignore = "tuning aid, run by hand"]
fn calibrate() {
    let mut params = PlanParams::default();
    let read = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<f64>().ok());
    if let Some(v) = read("AE_DEAD_ZONE") {
        params.dead_zone = v;
    }
    if let Some(v) = read("AE_SMOOTH_S") {
        params.smooth_s = v;
    }
    if let Some(v) = read("AE_MIN_CUTOFF") {
        params.one_euro.min_cutoff = v;
    }
    if let Some(v) = read("AE_BETA") {
        params.one_euro.beta = v;
    }
    if let Some(v) = read("AE_JOIN") {
        params.track.join_widths = v;
    }
    println!("{params:?}");
    for (scenario, aspect) in pairs() {
        let tally = measure(scenario, aspect, CALIBRATION_SEEDS, Path::Planner, &params);
        println!(
            "{:15} {:5} in {:.4} accel {:.3} tremor {:?} {}",
            scenario.name(),
            aspect.label(),
            tally.in_frame(),
            tally.accel(),
            tally.tremor().map(|t| (t * 1000.0).round() / 1000.0),
            if tally.passes() { "ok" } else { "FAIL" }
        );
    }
}
