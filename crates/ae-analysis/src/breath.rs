//! Breath detection (docs/ESPECIFICACAO.md section 9.1).
//!
//! A breath is a short stretch without speech that is clearly louder than
//! the background, much quieter than the voice, and sounds like noise: its
//! spectrum is flat and it has no pitch. The level comes from the voice
//! activity; this module measures the other two (how noise-like each 32 ms
//! of audio is) in the same pass over the audio, and caches them.

use ae_core::ops::SourceRange;
use ae_core::time::Micros;
use thiserror::Error;

use crate::vad::{VoiceActivity, VAD_SAMPLE_RATE};

/// Part of the cache key: bump when the measurements or the file layout change.
pub const BREATHS_VERSION: u32 = 1;

const MAGIC: &[u8; 4] = b"AEBR";
/// Samples analysed at a time (32 ms); a power of two for the transform.
const WINDOW: usize = 512;
/// Samples between the starts of two windows: 16 ms.
const HOP: usize = 256;
/// Spectrum bins of the band where breath noise lives, 250 Hz to 6 kHz.
const BAND: std::ops::Range<usize> = 8..192;
/// Lags that correspond to the pitch of a voice, 70 Hz to 400 Hz.
const PITCH_LAGS: std::ops::Range<usize> = 40..229;

/// Shortest and longest stretch taken for a breath.
const SHORTEST: Micros = Micros::from_millis(150);
const LONGEST: Micros = Micros::from_millis(800);
/// A breath is at least this much above the background, in hundredths of a dB.
const ABOVE_BACKGROUND_CDB: i32 = 600;
/// A breath is at least this much below the voice, in hundredths of a dB.
const BELOW_VOICE_CDB: i32 = 1500;
/// Spectral flatness (0 to 255) from which a window counts as noise-like.
const FLAT_ENOUGH: u32 = 64;
/// Harmonicity (0 to 255) up to which a window counts as having no pitch.
const UNPITCHED: u32 = 115;
/// Level measurements (4 ms each) that may dip under the band inside one breath.
const DIP_TOLERANCE: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum BreathError {
    #[error("not a breath analysis file")]
    NotABreathFile,
    #[error("the breath analysis file is cut short or damaged")]
    Truncated,
    #[error("the breath analysis file has version {0}, this build reads {BREATHS_VERSION}")]
    Version(u32),
}

/// How noise-like the audio is, window by window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Noisiness {
    /// Spectral flatness of each window, 0 (a pure tone) to 255 (white noise).
    flatness: Vec<u8>,
    /// Strength of the pitch of each window, 0 (none) to 255 (perfectly periodic).
    harmonicity: Vec<u8>,
}

/// In-place radix-2 FFT of `WINDOW` complex values.
fn fft(real: &mut [f32; WINDOW], imaginary: &mut [f32; WINDOW]) {
    let bits = WINDOW.trailing_zeros();
    for index in 0..WINDOW {
        let reversed = index.reverse_bits() >> (usize::BITS - bits);
        if reversed > index {
            real.swap(index, reversed);
            imaginary.swap(index, reversed);
        }
    }
    let mut size = 2;
    while size <= WINDOW {
        let step = -2.0 * std::f32::consts::PI / size as f32;
        for start in (0..WINDOW).step_by(size) {
            for offset in 0..size / 2 {
                let (sin, cos) = (step * offset as f32).sin_cos();
                let (low, high) = (start + offset, start + offset + size / 2);
                let (re, im) = (
                    real[high] * cos - imaginary[high] * sin,
                    real[high] * sin + imaginary[high] * cos,
                );
                real[high] = real[low] - re;
                imaginary[high] = imaginary[low] - im;
                real[low] += re;
                imaginary[low] += im;
            }
        }
        size *= 2;
    }
}

/// Geometric mean over arithmetic mean of the power spectrum in [`BAND`].
fn flatness(window: &[f32]) -> u8 {
    let mut real = [0.0f32; WINDOW];
    let mut imaginary = [0.0f32; WINDOW];
    for (index, (slot, &sample)) in real.iter_mut().zip(window).enumerate() {
        // Hann window, so a tone does not leak over the whole band.
        let phase = 2.0 * std::f32::consts::PI * index as f32 / WINDOW as f32;
        *slot = sample * (0.5 - 0.5 * phase.cos());
    }
    fft(&mut real, &mut imaginary);
    let mut log_sum = 0.0f64;
    let mut sum = 0.0f64;
    for bin in BAND {
        let power = f64::from(real[bin] * real[bin] + imaginary[bin] * imaginary[bin]) + 1e-12;
        log_sum += power.ln();
        sum += power;
    }
    let count = BAND.len() as f64;
    let ratio = (log_sum / count).exp() / (sum / count);
    (ratio.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Highest normalised autocorrelation among the lags of a voice pitch.
fn harmonicity(window: &[f32]) -> u8 {
    let energy: f32 = window.iter().map(|sample| sample * sample).sum();
    if energy <= 1e-9 {
        return 0;
    }
    let best = PITCH_LAGS
        .map(|lag| {
            let product: f32 = window[lag..]
                .iter()
                .zip(window)
                .map(|(later, earlier)| later * earlier)
                .sum();
            // The overlap shrinks with the lag: compensate.
            product / energy * (WINDOW as f32 / (WINDOW - lag) as f32)
        })
        .fold(0.0f32, f32::max);
    (best.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Measures [`Noisiness`] from 16 kHz mono samples that arrive in chunks of
/// any size.
#[derive(Default)]
pub struct NoisinessBuilder {
    pending: Vec<f32>,
    flatness: Vec<u8>,
    harmonicity: Vec<u8>,
}

impl NoisinessBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, samples: &[f32]) {
        self.pending.extend(
            samples
                .iter()
                .map(|&sample| if sample.is_finite() { sample } else { 0.0 }),
        );
        let mut start = 0;
        while self.pending.len() - start >= WINDOW {
            let window = &self.pending[start..start + WINDOW];
            self.flatness.push(flatness(window));
            self.harmonicity.push(harmonicity(window));
            start += HOP;
        }
        self.pending.drain(..start);
    }

    pub fn finish(self) -> Noisiness {
        Noisiness {
            flatness: self.flatness,
            harmonicity: self.harmonicity,
        }
    }
}

impl Noisiness {
    /// Mean flatness and harmonicity of the windows centred inside `range`.
    fn mean(&self, range: SourceRange) -> Option<(u32, u32)> {
        // Window `index` is centred on sample `index * HOP + WINDOW / 2`:
        // the first and last windows inside the range follow from that.
        let sample = |time: Micros| time.0.max(0) * i64::from(VAD_SAMPLE_RATE) / 1_000_000;
        let first =
            (sample(range.start) - (WINDOW / 2) as i64 + HOP as i64 - 1).max(0) / HOP as i64;
        let past = (sample(range.end) - (WINDOW / 2) as i64 + HOP as i64 - 1).max(0) / HOP as i64;
        let first = usize::try_from(first).unwrap_or(0).min(self.flatness.len());
        let past = usize::try_from(past).unwrap_or(0).min(self.flatness.len());
        let count = u32::try_from(past.saturating_sub(first))
            .ok()
            .filter(|&count| count > 0)?;
        let total = |values: &[u8]| {
            values[first..past]
                .iter()
                .map(|&value| u32::from(value))
                .sum::<u32>()
        };
        Some((
            total(&self.flatness) / count,
            total(&self.harmonicity) / count,
        ))
    }

    /// The breaths in the stretches of `activity` that are not `speech`.
    ///
    /// `speech` must be sorted, as [`VoiceActivity::speech_ranges`] gives it.
    pub fn breaths(&self, activity: &VoiceActivity, speech: &[SourceRange]) -> Vec<SourceRange> {
        let Some((background, voice)) = activity.background_and_voice(speech) else {
            return Vec::new();
        };
        let low = i32::from(background) + ABOVE_BACKGROUND_CDB;
        let high = i32::from(voice) - BELOW_VOICE_CDB;
        if low >= high {
            // Too noisy to tell a breath from the background.
            return Vec::new();
        }
        let level_step = activity.level_step();

        let mut breaths = Vec::new();
        let mut cursor = Micros::ZERO;
        let ends = speech
            .iter()
            .map(|range| (range.start, range.end))
            .chain([(activity.duration(), activity.duration())]);
        for (gap_end, next_cursor) in ends {
            let gap = SourceRange::new(cursor, gap_end);
            cursor = next_cursor;
            if gap.is_empty() {
                continue;
            }
            // Runs of levels inside the band, allowing short dips.
            let levels = activity.levels(gap);
            let in_band = |level: i16| (low..=high).contains(&i32::from(level));
            let mut run: Option<(usize, usize)> = None;
            let close = |run: Option<(usize, usize)>, breaths: &mut Vec<SourceRange>| {
                let Some((first, last)) = run else { return };
                let candidate = SourceRange::new(
                    gap.start + Micros(level_step.0 * first as i64),
                    gap.start + Micros(level_step.0 * (last as i64 + 1)),
                );
                let long_enough = (SHORTEST..=LONGEST).contains(&candidate.duration());
                let noise_like = self
                    .mean(candidate)
                    .is_some_and(|(flat, pitch)| flat >= FLAT_ENOUGH && pitch <= UNPITCHED);
                if long_enough && noise_like {
                    breaths.push(candidate);
                }
            };
            for (index, &level) in levels.iter().enumerate() {
                match (&mut run, in_band(level)) {
                    (Some((_, last)), true) => *last = index,
                    (None, true) => run = Some((index, index)),
                    (Some((_, last)), false) if index - *last > DIP_TOLERANCE => {
                        close(run.take(), &mut breaths);
                    }
                    _ => {}
                }
            }
            close(run, &mut breaths);
        }
        breaths
    }

    /// The cache file: header and the two measurements, one byte per window.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(12 + self.flatness.len() * 2);
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&BREATHS_VERSION.to_le_bytes());
        bytes.extend_from_slice(&(self.flatness.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&self.flatness);
        bytes.extend_from_slice(&self.harmonicity);
        bytes
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, BreathError> {
        let (magic, rest) = bytes
            .split_first_chunk::<4>()
            .ok_or(BreathError::NotABreathFile)?;
        if magic != MAGIC {
            return Err(BreathError::NotABreathFile);
        }
        let (version, rest) = rest
            .split_first_chunk::<4>()
            .ok_or(BreathError::Truncated)?;
        let version = u32::from_le_bytes(*version);
        if version != BREATHS_VERSION {
            return Err(BreathError::Version(version));
        }
        let (count, rest) = rest
            .split_first_chunk::<4>()
            .ok_or(BreathError::Truncated)?;
        let count = u32::from_le_bytes(*count) as usize;
        if rest.len() != count.checked_mul(2).ok_or(BreathError::Truncated)? {
            return Err(BreathError::Truncated);
        }
        let (flatness, harmonicity) = rest.split_at(count);
        Ok(Self {
            flatness: flatness.to_vec(),
            harmonicity: harmonicity.to_vec(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Repeatable white noise in [-1, 1].
    fn noise(count: usize, seed: u32) -> Vec<f32> {
        let mut state = seed;
        (0..count)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 8) as f32 / 8_388_608.0 - 1.0
            })
            .collect()
    }

    fn tone(count: usize, hertz: f32) -> Vec<f32> {
        (0..count)
            .map(|index| (2.0 * std::f32::consts::PI * hertz * index as f32 / 16_000.0).sin())
            .collect()
    }

    #[test]
    fn the_transform_finds_a_tone_in_its_bin() {
        let mut real = [0.0f32; WINDOW];
        let mut imaginary = [0.0f32; WINDOW];
        // Exactly 16 cycles in the window: bin 16.
        for (slot, sample) in real.iter_mut().zip(tone(WINDOW, 500.0)) {
            *slot = sample;
        }
        fft(&mut real, &mut imaginary);
        let power = |bin: usize| real[bin] * real[bin] + imaginary[bin] * imaginary[bin];
        let loudest = (0..WINDOW / 2).max_by(|&a, &b| power(a).total_cmp(&power(b)));
        assert_eq!(loudest, Some(16));
        assert!(power(16) > 1000.0 * power(40));
    }

    #[test]
    fn noise_is_flat_and_unpitched_and_a_voice_like_tone_is_neither() {
        let hiss = noise(WINDOW, 7);
        assert!(flatness(&hiss) > 120, "{}", flatness(&hiss));
        assert!(harmonicity(&hiss) < 80, "{}", harmonicity(&hiss));

        // 150 Hz with harmonics, like a vowel.
        let vowel: Vec<f32> = (0..WINDOW)
            .map(|index| {
                let time = index as f32 / 16_000.0;
                (1..=8)
                    .map(|harmonic| {
                        (2.0 * std::f32::consts::PI * 150.0 * harmonic as f32 * time).sin()
                            / harmonic as f32
                    })
                    .sum::<f32>()
                    * 0.3
            })
            .collect();
        assert!(flatness(&vowel) < 30, "{}", flatness(&vowel));
        assert!(harmonicity(&vowel) > 200, "{}", harmonicity(&vowel));
        assert_eq!(harmonicity(&[0.0; WINDOW]), 0);
    }

    #[test]
    fn windows_overlap_by_half_whatever_the_chunking() {
        let samples = noise(16_000, 3);
        let mut whole = NoisinessBuilder::new();
        whole.push(&samples);
        let mut pieces = NoisinessBuilder::new();
        for chunk in samples.chunks(333) {
            pieces.push(chunk);
        }
        let (whole, pieces) = (whole.finish(), pieces.finish());
        assert_eq!(whole, pieces);
        // (16 000 - 512) / 256 + 1 windows.
        assert_eq!(whole.flatness.len(), 61);
    }

    #[test]
    fn the_mean_covers_exactly_the_windows_centred_in_the_range() {
        // Window i is centred on sample 256 * i + 256: 16 ms * (i + 1).
        let noisiness = Noisiness {
            flatness: vec![10, 20, 30, 40, 50],
            harmonicity: vec![100, 100, 200, 200, 0],
        };
        let range = |start_ms: i64, end_ms: i64| {
            SourceRange::new(Micros::from_millis(start_ms), Micros::from_millis(end_ms))
        };
        // Centres at 16, 32, 48, 64 and 80 ms.
        assert_eq!(noisiness.mean(range(0, 100)), Some((30, 120)));
        assert_eq!(noisiness.mean(range(32, 64)), Some((25, 150)));
        assert_eq!(noisiness.mean(range(33, 65)), Some((35, 200)));
        assert_eq!(noisiness.mean(range(0, 16)), None);
        assert_eq!(noisiness.mean(range(81, 500)), None);
    }

    #[test]
    fn the_file_round_trips_and_rejects_damage() {
        let mut builder = NoisinessBuilder::new();
        builder.push(&noise(4_000, 1));
        let noisiness = builder.finish();
        let bytes = noisiness.to_bytes();
        assert_eq!(Noisiness::from_bytes(&bytes), Ok(noisiness));
        assert_eq!(
            Noisiness::from_bytes(&bytes[..bytes.len() - 1]),
            Err(BreathError::Truncated)
        );
        assert_eq!(
            Noisiness::from_bytes(b"AEVDxxxx"),
            Err(BreathError::NotABreathFile)
        );
    }
}
