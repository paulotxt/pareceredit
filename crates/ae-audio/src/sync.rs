//! Lines up the sound of an external recorder (a lavalier, a field
//! recorder) with the sound of the camera by cross-correlation (ADR 0022,
//! items 10 to 13).
//!
//! Both sounds are decoded by FFmpeg to mono PCM at 8 kHz, through a
//! 100 Hz high-pass: no path reaches a C library. The search runs in two
//! passes:
//!
//! 1. **Coarse, every offset:** both signals averaged down to 1 kHz and
//!    correlated through the FFT, normalised by the energy of the two
//!    signals where they overlap. The confidence rule of item 11 is judged
//!    here, where the whole range is seen.
//! 2. **Fine, around the coarse peak:** the 8 kHz signals correlated
//!    directly over ±2 ms of the coarse offset, then a parabola through the
//!    three samples around the best one gives the fraction of a sample.

use std::path::Path;
use std::sync::Arc;

use ae_core::time::Micros;
use ae_media::decode_mono_f32_filtered;
use ae_tasks::CancelToken;
use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

/// Rate of the decoded sound and of the fine pass.
pub const SYNC_RATE: u32 = 8_000;
/// Rate of the coarse pass.
const COARSE_RATE: u32 = 1_000;
const DECIMATION: usize = (SYNC_RATE / COARSE_RATE) as usize;
const HIGHPASS: &str = "highpass=f=100";
/// Shortest overlap of the two sounds an offset may leave.
pub const MIN_OVERLAP: Micros = Micros(5_000_000);
/// Smallest normalised peak accepted (item 11).
pub const MIN_PEAK: f32 = 0.30;
/// Smallest ratio of the peak to the largest value away from it (item 11).
pub const MIN_RATIO: f32 = 2.0;
/// Half-width of the zone around the peak left out of the second peak.
const PEAK_ZONE: Micros = Micros(50_000);
/// Half-width of the fine search, in 8 kHz samples (2 ms).
const FINE_SPAN: i64 = 16;

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error(transparent)]
    Media(#[from] ae_media::MediaError),
    #[error("cancelled")]
    Cancelled,
    #[error("a sound is shorter than the 5 s the comparison needs")]
    TooShort,
    #[error("the external sound does not match the video (peak {peak:.2}, ratio {ratio:.2})")]
    NoMatch { peak: f32, ratio: f32 },
}

/// Where the external sound sits against the camera's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SyncResult {
    /// External time minus camera time of the same sound: a clap at 10 s of
    /// the video and 12.5 s of the recorder gives +2.5 s.
    pub offset: Micros,
    /// Normalised correlation at the peak, from 0 to 1.
    pub peak: f32,
    /// The peak over the largest value away from it.
    pub ratio: f32,
}

/// The two sounds to line up.
#[derive(Debug, Clone, Copy)]
pub struct SyncRequest<'a> {
    pub ffmpeg: &'a Path,
    /// The video; only read.
    pub video: &'a Path,
    /// Index of its sound among the audio streams.
    pub video_stream: u32,
    /// The external recording; only read.
    pub external: &'a Path,
    pub external_stream: u32,
}

/// Decodes both sounds and finds the offset of the external one.
pub fn find_offset(
    request: &SyncRequest<'_>,
    cancel: &CancelToken,
) -> Result<SyncResult, SyncError> {
    let decode = |path: &Path, stream: u32| -> Result<Vec<f32>, SyncError> {
        let mut samples = Vec::new();
        decode_mono_f32_filtered(
            request.ffmpeg,
            path,
            stream,
            SYNC_RATE,
            HIGHPASS,
            cancel,
            |chunk| samples.extend_from_slice(chunk),
        )?;
        if cancel.is_cancelled() {
            return Err(SyncError::Cancelled);
        }
        Ok(samples)
    };
    let video = decode(request.video, request.video_stream)?;
    let external = decode(request.external, request.external_stream)?;
    correlate(&video, &external)
}

/// The offset of `external` against `video`, both mono at [`SYNC_RATE`].
pub fn correlate(video: &[f32], external: &[f32]) -> Result<SyncResult, SyncError> {
    let min_overlap = samples_of(MIN_OVERLAP, SYNC_RATE);
    if video.len() < min_overlap || external.len() < min_overlap {
        return Err(SyncError::TooShort);
    }
    let coarse_video = decimate(video);
    let coarse_external = decimate(external);
    let coarse = coarse_search(&coarse_video, &coarse_external);
    if coarse.peak < MIN_PEAK || coarse.ratio < MIN_RATIO {
        return Err(SyncError::NoMatch {
            peak: coarse.peak,
            ratio: coarse.ratio,
        });
    }
    let centre = coarse.lag * DECIMATION as i64;
    let lag = fine_search(video, external, centre);
    let offset = Micros((lag * 1_000_000.0 / f64::from(SYNC_RATE)).round() as i64);
    Ok(SyncResult {
        offset,
        peak: coarse.peak,
        ratio: coarse.ratio,
    })
}

fn samples_of(time: Micros, rate: u32) -> usize {
    usize::try_from(time.0.max(0) * i64::from(rate) / 1_000_000).unwrap_or(usize::MAX)
}

/// Averages of [`DECIMATION`] samples: a 1 kHz signal, with the average as
/// the anti-alias filter.
fn decimate(samples: &[f32]) -> Vec<f32> {
    samples
        .chunks_exact(DECIMATION)
        .map(|block| block.iter().sum::<f32>() / DECIMATION as f32)
        .collect()
}

/// The best whole lag of the coarse pass and how sure it is.
struct Coarse {
    /// External index minus video index, at [`COARSE_RATE`].
    lag: i64,
    peak: f32,
    ratio: f32,
}

/// Normalised cross-correlation at every lag that leaves the minimum
/// overlap, through the FFT.
fn coarse_search(video: &[f32], external: &[f32]) -> Coarse {
    let (n_video, n_external) = (video.len(), external.len());
    let size = (n_video + n_external).next_power_of_two();
    let mut planner = FftPlanner::<f32>::new();
    let forward: Arc<dyn Fft<f32>> = planner.plan_fft_forward(size);
    let inverse: Arc<dyn Fft<f32>> = planner.plan_fft_inverse(size);
    let spectrum = |signal: &[f32]| -> Vec<Complex32> {
        let mut buffer: Vec<Complex32> = signal
            .iter()
            .map(|&value| Complex32::new(value, 0.0))
            .collect();
        buffer.resize(size, Complex32::new(0.0, 0.0));
        forward.process(&mut buffer);
        buffer
    };
    let video_spectrum = spectrum(video);
    let mut product = spectrum(external);
    for (external, video) in product.iter_mut().zip(&video_spectrum) {
        *external *= video.conj();
    }
    inverse.process(&mut product);
    // product[k] = size * sum over n of external[n + k] * video[n], with a
    // negative k wrapped to the end.
    let scale = size as f32;
    let raw = |lag: i64| -> f32 {
        let index = if lag >= 0 {
            lag as usize
        } else {
            size - lag.unsigned_abs() as usize
        };
        product[index].re / scale
    };

    // Energy of each signal where it overlaps the other, by prefix sums.
    let prefix = |signal: &[f32]| -> Vec<f64> {
        let mut sums = Vec::with_capacity(signal.len() + 1);
        sums.push(0.0);
        let mut total = 0.0;
        for &value in signal {
            total += f64::from(value) * f64::from(value);
            sums.push(total);
        }
        sums
    };
    let (video_energy, external_energy) = (prefix(video), prefix(external));
    let min_overlap = samples_of(MIN_OVERLAP, COARSE_RATE) as i64;
    let (n_video, n_external) = (n_video as i64, n_external as i64);
    // At lag k, video[n] meets external[n + k] for n in [max(0, -k), min(n_video, n_external - k)).
    let lags = (min_overlap - n_video)..=(n_external - min_overlap);
    let mut values: Vec<(i64, f32)> = Vec::with_capacity(lags.clone().count());
    for lag in lags {
        let first = 0.max(-lag);
        let last = n_video.min(n_external - lag);
        if last - first < min_overlap {
            continue;
        }
        let energy_video = video_energy[last as usize] - video_energy[first as usize];
        let energy_external =
            external_energy[(last + lag) as usize] - external_energy[(first + lag) as usize];
        let norm = (energy_video * energy_external).sqrt();
        let value = if norm > 0.0 {
            (f64::from(raw(lag)) / norm) as f32
        } else {
            0.0
        };
        values.push((lag, value));
    }
    let Some(&(lag, peak)) = values.iter().max_by(|a, b| a.1.total_cmp(&b.1)) else {
        return Coarse {
            lag: 0,
            peak: 0.0,
            ratio: 0.0,
        };
    };
    let zone = samples_of(PEAK_ZONE, COARSE_RATE) as i64;
    let second = values
        .iter()
        .filter(|(other, _)| (other - lag).abs() > zone)
        .map(|&(_, value)| value)
        .fold(0.0f32, f32::max);
    let ratio = if second > 0.0 {
        peak / second
    } else {
        f32::INFINITY
    };
    Coarse { lag, peak, ratio }
}

/// The lag, in 8 kHz samples and with a fraction, that best lines up the
/// two signals within [`FINE_SPAN`] of `centre`: direct correlation over
/// the overlap, then a parabola through the best sample and its neighbours.
fn fine_search(video: &[f32], external: &[f32], centre: i64) -> f64 {
    let at = |lag: i64| -> f64 {
        let first = 0.max(-lag);
        let last = (video.len() as i64).min(external.len() as i64 - lag);
        if last <= first {
            return f64::MIN;
        }
        let mut sum = 0.0f64;
        let mut energy = 0.0f64;
        for n in first..last {
            let (a, b) = (video[n as usize], external[(n + lag) as usize]);
            sum += f64::from(a) * f64::from(b);
            energy += f64::from(b) * f64::from(b);
        }
        // The overlap changes a little from lag to lag: normalise by the
        // energy of the external side, the one that moves.
        if energy > 0.0 {
            sum / energy.sqrt()
        } else {
            f64::MIN
        }
    };
    let scores: Vec<(i64, f64)> = ((centre - FINE_SPAN)..=(centre + FINE_SPAN))
        .map(|lag| (lag, at(lag)))
        .collect();
    let Some(&(best, value)) = scores.iter().max_by(|a, b| a.1.total_cmp(&b.1)) else {
        return centre as f64;
    };
    let (before, after) = (at(best - 1), at(best + 1));
    let curvature = before - 2.0 * value + after;
    let shift = if curvature < 0.0 {
        (0.5 * (before - after) / curvature).clamp(-0.5, 0.5)
    } else {
        0.0
    };
    best as f64 + shift
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A deterministic noise-like signal with some low-frequency content,
    /// like speech, so that the coarse pass sees it.
    fn signal(length: usize, seed: u64) -> Vec<f32> {
        let mut state = seed;
        let mut low = 0.0f32;
        (0..length)
            .map(|_| {
                state = state
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                let white = ((state >> 33) as f32 / (1u64 << 31) as f32) - 0.5;
                low = 0.97 * low + 0.03 * white * 8.0;
                white + low
            })
            .collect()
    }

    #[test]
    fn finds_whole_and_fractional_offsets_both_ways() {
        let source = signal(SYNC_RATE as usize * 20, 7);
        for shift in [12_345i64, -4_000, 3] {
            let external: Vec<f32> = if shift >= 0 {
                std::iter::repeat_n(0.0, shift as usize)
                    .chain(source.iter().copied())
                    .collect()
            } else {
                source[shift.unsigned_abs() as usize..].to_vec()
            };
            let result = correlate(&source, &external).unwrap();
            let expected = shift * 1_000_000 / i64::from(SYNC_RATE);
            assert!(
                (result.offset.0 - expected).abs() <= 125,
                "{shift}: {result:?}"
            );
            assert!(result.peak > 0.9 && result.ratio > MIN_RATIO, "{result:?}");
        }
    }

    #[test]
    fn unrelated_sounds_are_refused() {
        let video = signal(SYNC_RATE as usize * 20, 1);
        let other = signal(SYNC_RATE as usize * 20, 2);
        assert!(matches!(
            correlate(&video, &other),
            Err(SyncError::NoMatch { .. })
        ));
        assert!(matches!(
            correlate(&video[..100], &other),
            Err(SyncError::TooShort)
        ));
    }
}
