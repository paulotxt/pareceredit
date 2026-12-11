//! The beat of a piece of music (ADR 0019, item 17), by DSP of our own:
//! energy flux in four bands of the sound in mono at 11 025 Hz, the tempo
//! by autocorrelation between 60 and 180 BPM, and the phase as the place
//! where the beats sum the most flux.
//!
//! Only the first [`ANALYSED_SECONDS`] of the file are decoded: music for a
//! video keeps its tempo, and the grid found there is carried through the
//! file. Two minutes take about half a second, so adding a piece of music
//! never waits on a long analysis.

use std::path::Path;

use ae_tasks::CancelToken;
use serde::{Deserialize, Serialize};

use crate::common::TracksError;

/// Sample rate of the analysis.
pub const RATE: u32 = 11_025;
/// Samples per frame of the flux: about 23 ms.
pub const HOP: usize = 256;
/// The part of the file that is analysed.
pub const ANALYSED_SECONDS: u32 = 120;
pub const MIN_BPM: f64 = 60.0;
pub const MAX_BPM: f64 = 180.0;
/// Shortest stretch whose beat is judged. On less, the autocorrelation of
/// noise is too unsteady: the third audit found grids in 7.5% of noises of
/// 4.5 s and none from 10 s on (ADR 0019, note of item 17).
pub const MIN_ANALYSED_SECONDS: f64 = 10.0;
/// Below this normalised autocorrelation there is no steady beat to show.
/// Measured (ADR 0019, note of item 17): on noise of 30 s the highest of
/// the samples was 0.139 (seeds 1-20) and 0.196 (other seeds); clicks
/// under noise as loud as them stay at 0.86 or more.
const MIN_CONFIDENCE: f64 = 0.3;
/// Mean rise of the log energy on the beats, below which they are not
/// heard: the ripple of a held tone or a hum also repeats, but faintly.
const MIN_STRENGTH: f64 = 0.1;
/// The beats must stand this many times above the mean onset strength.
/// The same noise reached 2.09 (seeds 1-20) and 2.44 (other seeds) in the
/// samples; the clicks 11.8 or more.
const MIN_CONTRAST: f64 = 3.0;
/// Centres of the four bands, in Hz: kick, low, mid and the clicks of hats.
const BANDS: [f64; 4] = [100.0, 400.0, 1600.0, 4000.0];

/// A steady beat: where the first one falls in the file and how far apart
/// they are. Every beat is `first_us + k * period_us`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BeatGrid {
    pub bpm: f32,
    pub first_us: i64,
    pub period_us: i64,
}

impl BeatGrid {
    /// The beats between `from_us` and `to_us` of the file.
    pub fn beats_in(&self, from_us: i64, to_us: i64) -> Vec<i64> {
        if self.period_us <= 0 || to_us < from_us {
            return Vec::new();
        }
        let first = if from_us <= self.first_us {
            0
        } else {
            (from_us - self.first_us + self.period_us - 1) / self.period_us
        };
        (first..)
            .map(|k| self.first_us + k * self.period_us)
            .take_while(|&at| at <= to_us)
            .collect()
    }
}

/// A band-pass biquad (RBJ, 0 dB at the centre).
struct BandPass {
    b0: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}

impl BandPass {
    fn new(centre: f64, q: f64) -> Self {
        let w = 2.0 * std::f64::consts::PI * centre / f64::from(RATE);
        let alpha = w.sin() / (2.0 * q);
        let a0 = 1.0 + alpha;
        Self {
            b0: alpha / a0,
            b2: -alpha / a0,
            a1: -2.0 * w.cos() / a0,
            a2: (1.0 - alpha) / a0,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }

    fn run(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.b2 * self.x2 - self.a1 * self.y1 - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

/// Turns samples at [`RATE`] into the onset strength of each frame of
/// [`HOP`] samples, as they come.
pub struct Flux {
    bands: Vec<BandPass>,
    energy: [f64; 4],
    last: Option<[f64; 4]>,
    filled: usize,
    frames: Vec<f32>,
}

impl Default for Flux {
    fn default() -> Self {
        Self::new()
    }
}

impl Flux {
    pub fn new() -> Self {
        Self {
            bands: BANDS
                .iter()
                .map(|&centre| BandPass::new(centre, 1.0))
                .collect(),
            energy: [0.0; 4],
            last: None,
            filled: 0,
            frames: Vec::new(),
        }
    }

    pub fn push(&mut self, samples: &[f32]) {
        for &sample in samples {
            for (band, energy) in self.bands.iter_mut().zip(self.energy.iter_mut()) {
                let y = band.run(f64::from(sample));
                *energy += y * y;
            }
            self.filled += 1;
            if self.filled == HOP {
                self.close_frame();
            }
        }
    }

    fn close_frame(&mut self) {
        // The rise of the log energy, summed over the bands: a beat raises
        // the level suddenly, a held note does not.
        let now = self.energy.map(|energy| (energy / HOP as f64 + 1e-10).ln());
        let flux = match self.last {
            Some(last) => now
                .iter()
                .zip(last.iter())
                .map(|(now, last)| (now - last).max(0.0))
                .sum::<f64>(),
            None => 0.0,
        };
        self.frames.push(flux as f32);
        self.last = Some(now);
        self.energy = [0.0; 4];
        self.filled = 0;
    }

    /// The onset strength of each frame, with its slow trend taken away.
    pub fn finish(self) -> Vec<f32> {
        let frames = self.frames;
        // About half a second around each frame.
        let half = 11usize;
        let mut prefix = vec![0.0f64; frames.len() + 1];
        for (index, &value) in frames.iter().enumerate() {
            prefix[index + 1] = prefix[index] + f64::from(value);
        }
        frames
            .iter()
            .enumerate()
            .map(|(index, &value)| {
                let from = index.saturating_sub(half);
                let to = (index + half + 1).min(frames.len());
                let mean = (prefix[to] - prefix[from]) / (to - from) as f64;
                (f64::from(value) - mean).max(0.0) as f32
            })
            .collect()
    }
}

fn frame_rate() -> f64 {
    f64::from(RATE) / HOP as f64
}

/// The onset strength at a fractional frame.
fn at(onsets: &[f32], position: f64) -> f64 {
    let index = position.floor();
    if index < 0.0 {
        return 0.0;
    }
    let index = index as usize;
    let fraction = position - index as f64;
    let a = onsets.get(index).copied().map_or(0.0, f64::from);
    let b = onsets.get(index + 1).copied().map_or(0.0, f64::from);
    a + (b - a) * fraction
}

/// The phase (in frames) where beats `period` apart sum the most onset
/// strength, and that sum.
fn best_phase(onsets: &[f32], period: f64) -> (f64, f64) {
    let mut best = (0.0, f64::NEG_INFINITY);
    let mut phase = 0.0;
    while phase < period {
        let mut sum = 0.0;
        let mut position = phase;
        while position < onsets.len() as f64 {
            sum += at(onsets, position);
            position += period;
        }
        // Per beat, so a shorter period is not favoured by having more.
        let score = sum / ((onsets.len() as f64 - phase) / period).max(1.0);
        if score > best.1 {
            best = (phase, score);
        }
        phase += 0.25;
    }
    best
}

/// What the analysis of the onsets found, before it is judged: the best
/// grid and how much it stands out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Analysis {
    pub grid: BeatGrid,
    /// Autocorrelation at the period, over the energy of the onsets.
    pub confidence: f64,
    /// Mean onset strength on the beats of the grid.
    pub strength: f64,
    /// `strength` over the mean onset strength of all the frames: about 1
    /// when the beats are no stronger than anything else.
    pub contrast: f64,
}

/// The steady beat of `onsets` (frames of [`HOP`] samples at [`RATE`]),
/// or `None` when there is none to speak of.
pub fn estimate(onsets: &[f32]) -> Option<BeatGrid> {
    let analysis = analyse(onsets)?;
    let bpm = f64::from(analysis.grid.bpm);
    (analysis.confidence >= MIN_CONFIDENCE
        && analysis.strength >= MIN_STRENGTH
        && analysis.contrast >= MIN_CONTRAST
        && (MIN_BPM..=MAX_BPM).contains(&bpm))
    .then_some(analysis.grid)
}

/// The best grid of `onsets` and how much it stands out, whether or not it
/// is a beat: [`estimate`] judges it. `None` when the stretch is shorter
/// than [`MIN_ANALYSED_SECONDS`] or silent.
pub fn analyse(onsets: &[f32]) -> Option<Analysis> {
    let fps = frame_rate();
    let shortest = (fps * 60.0 / MAX_BPM).floor() as usize;
    let longest = (fps * 60.0 / MIN_BPM).ceil() as usize;
    let shortest_stretch = (MIN_ANALYSED_SECONDS * fps).ceil() as usize;
    if onsets.len() < (longest * 4).max(shortest_stretch) {
        return None;
    }
    // Smoothed over a few frames: a sharp beat lands on one frame, and a
    // period that falls between two whole lags would be missed.
    const KERNEL: [f64; 5] = [1.0, 2.0, 3.0, 2.0, 1.0];
    let smooth: Vec<f64> = (0..onsets.len())
        .map(|index| {
            KERNEL
                .iter()
                .enumerate()
                .map(|(offset, weight)| {
                    (index + offset)
                        .checked_sub(2)
                        .and_then(|at| onsets.get(at))
                        .map_or(0.0, |&value| f64::from(value) * weight)
                })
                .sum::<f64>()
                / 9.0
        })
        .collect();
    let mean = smooth.iter().sum::<f64>() / smooth.len() as f64;
    let centred: Vec<f64> = smooth.iter().map(|value| value - mean).collect();
    let correlation = |lag: usize| -> f64 {
        centred
            .iter()
            .zip(centred.iter().skip(lag))
            .map(|(a, b)| a * b)
            .sum::<f64>()
            / (centred.len() - lag) as f64
    };
    let energy = correlation(0);
    if energy <= 0.0 {
        return None;
    }
    // A mild preference for tempos near 120 BPM, which settles the choice
    // between a tempo and its double when both fit.
    let weight = |lag: f64| {
        let bpm = fps * 60.0 / lag;
        let octaves = (bpm / 120.0).log2();
        (-0.5 * octaves * octaves).exp()
    };
    let scores: Vec<(usize, f64)> = (shortest..=longest)
        .map(|lag| (lag, correlation(lag)))
        .collect();
    let (lag, value) = scores
        .iter()
        .copied()
        .max_by(|a, b| (a.1 * weight(a.0 as f64)).total_cmp(&(b.1 * weight(b.0 as f64))))?;
    // Parabolic refinement between the neighbours.
    let around = |lag: usize| scores.iter().find(|(l, _)| *l == lag).map(|(_, v)| *v);
    let coarse = match (around(lag.wrapping_sub(1)), around(lag + 1)) {
        (Some(before), Some(after)) => {
            let bend = before - 2.0 * value + after;
            if bend < 0.0 {
                lag as f64 + 0.5 * (before - after) / bend
            } else {
                lag as f64
            }
        }
        _ => lag as f64,
    };
    // The period and phase that line up best over the whole stretch: a
    // small error of period adds up over two minutes of beats.
    let mut best = (coarse, 0.0, f64::NEG_INFINITY);
    for step in -30..=30 {
        let period = coarse * (1.0 + f64::from(step) * 0.0005);
        let (phase, score) = best_phase(onsets, period);
        if score > best.2 {
            best = (period, phase, score);
        }
    }
    let (period, phase, strength) = best;
    let mean_onset =
        onsets.iter().map(|&value| f64::from(value)).sum::<f64>() / onsets.len() as f64;
    // A frame's flux is the rise into it: the beat is at its middle.
    let first = (phase + 0.5) / fps;
    let period_s = period / fps;
    Some(Analysis {
        grid: BeatGrid {
            bpm: (60.0 / period_s) as f32,
            first_us: (first * 1e6).round() as i64,
            period_us: (period_s * 1e6).round() as i64,
        },
        confidence: value / energy,
        strength,
        contrast: if mean_onset > 0.0 {
            strength / mean_onset
        } else {
            0.0
        },
    })
}

/// The onset strength of the first [`ANALYSED_SECONDS`] of `path`.
pub fn onsets_of(ffmpeg: &Path, path: &Path) -> Result<Vec<f32>, TracksError> {
    let mut flux = Flux::new();
    ae_media::decode_mono_f32_filtered(
        ffmpeg,
        path,
        0,
        RATE,
        &format!("atrim=end={ANALYSED_SECONDS}"),
        &CancelToken::new(),
        |samples| flux.push(samples),
    )?;
    Ok(flux.finish())
}

/// The beat of the music in `path`, from its first [`ANALYSED_SECONDS`]:
/// `None` when it has no steady beat.
pub fn detect(ffmpeg: &Path, path: &Path) -> Result<Option<BeatGrid>, TracksError> {
    Ok(estimate(&onsets_of(ffmpeg, path)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_beats_of_a_stretch_follow_the_grid() {
        let grid = BeatGrid {
            bpm: 120.0,
            first_us: 250_000,
            period_us: 500_000,
        };
        assert_eq!(grid.beats_in(0, 1_300_000), [250_000, 750_000, 1_250_000]);
        assert_eq!(grid.beats_in(750_000, 1_000_000), [750_000]);
        assert_eq!(grid.beats_in(760_000, 1_000_000), Vec::<i64>::new());
    }

    #[test]
    fn silence_and_a_constant_tone_have_no_beat() {
        let mut flux = Flux::new();
        flux.push(&vec![0.0; RATE as usize * 20]);
        assert_eq!(estimate(&flux.finish()), None);
        let mut flux = Flux::new();
        let tone: Vec<f32> = (0..RATE * 20)
            .map(|n| (2.0 * std::f32::consts::PI * 440.0 * n as f32 / RATE as f32).sin() * 0.3)
            .collect();
        flux.push(&tone);
        assert_eq!(estimate(&flux.finish()), None);
    }
}
