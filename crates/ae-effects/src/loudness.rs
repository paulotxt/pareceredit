//! Loudness (ITU-R BS.1770-4) and true peak of stereo sound at 48 kHz, and
//! the normalisation of a library sound to a target.
//!
//! The library is normalised here, without FFmpeg, because the generators
//! run when the app first needs the sounds. The acceptance check measures the
//! files with FFmpeg's `ebur128` instead, so the two measurements check each
//! other (ADR 0017).

use crate::dsp::SAMPLE_RATE;

/// Momentary block: 400 ms, every 100 ms.
const BLOCK: usize = (SAMPLE_RATE as usize * 4) / 10;
const HOP: usize = SAMPLE_RATE as usize / 10;
const ABSOLUTE_GATE: f64 = -70.0;
const RELATIVE_GATE: f64 = -10.0;

/// The K-weighting of BS.1770 at 48 kHz: a high shelf, then a high pass.
fn k_weighted(channel: &[f32]) -> Vec<f64> {
    let stages: [([f64; 3], [f64; 2]); 2] = [
        (
            [
                1.535_124_859_586_97,
                -2.691_696_189_406_38,
                1.198_392_810_852_85,
            ],
            [-1.690_659_293_182_41, 0.732_480_774_215_85],
        ),
        (
            [1.0, -2.0, 1.0],
            [-1.990_047_454_833_98, 0.990_072_250_366_21],
        ),
    ];
    let mut signal: Vec<f64> = channel.iter().map(|&value| f64::from(value)).collect();
    for (b, a) in stages {
        let (mut z1, mut z2) = (0.0, 0.0);
        for value in &mut signal {
            let input = *value;
            let output = b[0] * input + z1;
            z1 = b[1] * input - a[0] * output + z2;
            z2 = b[2] * input - a[1] * output;
            *value = output;
        }
    }
    signal
}

fn block_loudness(power: f64) -> f64 {
    -0.691 + 10.0 * power.log10()
}

/// Integrated loudness in LUFS, `None` when no block passes the absolute
/// gate (silence, or a sound shorter than one 400 ms block).
pub fn integrated_lufs(left: &[f32], right: &[f32]) -> Option<f64> {
    let left = k_weighted(left);
    let right = k_weighted(right);
    let length = left.len().min(right.len());
    if length < BLOCK {
        return None;
    }
    let mut powers = Vec::new();
    let mut start = 0;
    while start + BLOCK <= length {
        let end = start + BLOCK;
        let sum: f64 = left[start..end].iter().map(|v| v * v).sum::<f64>()
            + right[start..end].iter().map(|v| v * v).sum::<f64>();
        powers.push(sum / BLOCK as f64);
        start += HOP;
    }
    let gated = |threshold: f64| -> Vec<f64> {
        powers
            .iter()
            .copied()
            .filter(|&power| power > 0.0 && block_loudness(power) > threshold)
            .collect()
    };
    let absolute = gated(ABSOLUTE_GATE);
    if absolute.is_empty() {
        return None;
    }
    let mean = absolute.iter().sum::<f64>() / absolute.len() as f64;
    let relative = gated(block_loudness(mean) + RELATIVE_GATE);
    if relative.is_empty() {
        return None;
    }
    Some(block_loudness(
        relative.iter().sum::<f64>() / relative.len() as f64,
    ))
}

/// Taps per phase of the 4× interpolator of the true peak.
const TAPS: usize = 12;
const OVERSAMPLING: usize = 4;

/// The 4× interpolation filter: a Hann-windowed sinc, split in phases.
fn interpolator() -> [[f64; TAPS]; OVERSAMPLING] {
    let total = TAPS * OVERSAMPLING;
    let mut phases = [[0.0; TAPS]; OVERSAMPLING];
    let centre = (total - 1) as f64 / 2.0;
    for tap in 0..total {
        let x = (tap as f64 - centre) / OVERSAMPLING as f64;
        let sinc = if x.abs() < 1e-12 {
            1.0
        } else {
            (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x)
        };
        let window =
            0.5 - 0.5 * (2.0 * std::f64::consts::PI * tap as f64 / (total - 1) as f64).cos();
        phases[tap % OVERSAMPLING][tap / OVERSAMPLING] = sinc * window;
    }
    phases
}

/// Highest true peak of the two channels in dBTP, `None` for digital
/// silence.
pub fn true_peak_dbtp(left: &[f32], right: &[f32]) -> Option<f64> {
    let phases = interpolator();
    let mut peak = 0.0f64;
    for channel in [left, right] {
        for (index, &value) in channel.iter().enumerate() {
            peak = peak.max(f64::from(value).abs());
            if index + 1 < TAPS {
                continue;
            }
            for phase in &phases {
                let value: f64 = phase
                    .iter()
                    .enumerate()
                    .map(|(tap, weight)| weight * f64::from(channel[index + 1 - TAPS + tap]))
                    .sum();
                peak = peak.max(value.abs());
            }
        }
    }
    (peak > 0.0).then(|| 20.0 * peak.log10())
}

/// Lowers the peaks of both channels together so no sample passes
/// `ceiling` (linear): the gain reaches its value over `attack` samples
/// before the peak and recovers over `release` samples after it.
fn limit(left: &mut [f32], right: &mut [f32], ceiling: f32) {
    let attack = (SAMPLE_RATE as usize * 3) / 2000;
    let release = SAMPLE_RATE as usize / 20;
    let length = left.len().min(right.len());
    // The gain each sample needs on its own.
    let mut gain: Vec<f32> = (0..length)
        .map(|index| {
            let peak = left[index].abs().max(right[index].abs());
            if peak > ceiling {
                ceiling / peak
            } else {
                1.0
            }
        })
        .collect();
    // Reach it ahead of the peak (minimum over the attack window, backwards).
    for index in (0..length).rev() {
        let start = index.saturating_sub(attack);
        let needed = gain[index];
        for earlier in &mut gain[start..index] {
            if *earlier > needed {
                *earlier = needed;
            }
        }
    }
    // Recover slowly after it.
    let step = 1.0 / release as f32;
    for index in 1..length {
        let recovered = (gain[index - 1] + step).min(1.0);
        if gain[index] > recovered {
            gain[index] = recovered;
        }
    }
    for index in 0..length {
        left[index] *= gain[index];
        right[index] *= gain[index];
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Normalized {
    pub lufs: f64,
    pub true_peak_dbtp: f64,
}

/// Brings a sound to `target` LUFS with its true peak at most `max_peak`
/// dBTP, limiting the peaks when the gain alone would pass it. `None` when
/// the sound has nothing to measure or does not settle within 0.1 LU: then
/// the generator, not the sound, is at fault.
pub fn normalize(
    left: &mut [f32],
    right: &mut [f32],
    target: f64,
    max_peak: f64,
) -> Option<Normalized> {
    // The limiter aims a little under the cap: the true peak between
    // samples can pass the highest sample. When it still does, the limiter
    // aims lower by what passed.
    let mut ceiling_db = max_peak - 0.6;
    let mut limited = false;
    // Each pass of the limiter takes back part of the gain, so a very peaky
    // sound needs a few dozen passes; most sounds settle in two.
    for _ in 0..48 {
        let lufs = integrated_lufs(left, right)?;
        let peak = true_peak_dbtp(left, right)?;
        if (lufs - target).abs() <= 0.1 && peak <= max_peak {
            return Some(Normalized {
                lufs,
                true_peak_dbtp: peak,
            });
        }
        // Only a peak the limiter already shaped says how far the true peak
        // overshoots its ceiling.
        if limited && peak > max_peak {
            ceiling_db -= peak - max_peak + 0.1;
        }
        let gain = 10f32.powf(((target - lufs) as f32) / 20.0);
        for value in left.iter_mut().chain(right.iter_mut()) {
            *value *= gain;
        }
        limit(left, right, 10f32.powf(ceiling_db as f32 / 20.0));
        limited = true;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    fn tone(frequency: f32, seconds: f32, amplitude: f32) -> Vec<f32> {
        (0..(seconds * SAMPLE_RATE as f32) as usize)
            .map(|index| {
                amplitude * (2.0 * PI * frequency * index as f32 / SAMPLE_RATE as f32).sin()
            })
            .collect()
    }

    #[test]
    fn a_full_scale_1_khz_tone_on_both_channels_is_about_minus_3_lufs() {
        // BS.1770: a 0 dBFS 1 kHz sine on one channel reads -3.01 LUFS;
        // on both channels it reads 3 dB more.
        let left = tone(997.0, 3.0, 1.0);
        let lufs = integrated_lufs(&left, &vec![0.0; left.len()]);
        let lufs = lufs.map(|value| (value * 10.0).round() / 10.0);
        assert_eq!(lufs, Some(-3.0));
        let both = integrated_lufs(&left, &left).map(|value| (value * 10.0).round() / 10.0);
        assert_eq!(both, Some(0.0));
    }

    #[test]
    fn silence_and_short_sounds_have_no_loudness() {
        assert_eq!(integrated_lufs(&[0.0; 48_000], &[0.0; 48_000]), None);
        let short = tone(1000.0, 0.3, 0.5);
        assert_eq!(integrated_lufs(&short, &short), None);
    }

    #[test]
    fn the_true_peak_sees_between_the_samples() {
        // A sine at a quarter of the rate, sampled 45° off its peaks:
        // every sample is at 0.707, the wave itself reaches 1.
        let wave: Vec<f32> = (0..4800)
            .map(|index| (2.0 * PI * 12_000.0 * index as f32 / 48_000.0 + PI / 4.0).sin())
            .collect();
        let sample_peak = wave.iter().fold(0.0f32, |peak, v| peak.max(v.abs()));
        assert!((sample_peak - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.01);
        let true_peak = true_peak_dbtp(&wave, &wave).unwrap_or(-100.0);
        assert!(true_peak > -0.5, "{true_peak}");
    }

    #[test]
    fn normalizing_reaches_the_target_under_the_peak_cap() {
        // Decaying bursts with a sharp spike at each start: the gain alone
        // would put the spikes over the cap, so the limiter has to work.
        let mut left: Vec<f32> = (0..48_000)
            .map(|index| {
                let at = index % 4800;
                let burst =
                    (2.0 * PI * 2000.0 * at as f32 / 48_000.0).sin() * (-(at as f32) / 480.0).exp();
                if at < 4 {
                    3.0
                } else {
                    burst
                }
            })
            .collect();
        let mut right = left.clone();
        let result = normalize(&mut left, &mut right, -18.0, -1.0);
        let result = result.unwrap_or(Normalized {
            lufs: 0.0,
            true_peak_dbtp: 0.0,
        });
        assert!((result.lufs + 18.0).abs() <= 0.1, "{result:?}");
        assert!(result.true_peak_dbtp <= -1.0, "{result:?}");
    }
}
