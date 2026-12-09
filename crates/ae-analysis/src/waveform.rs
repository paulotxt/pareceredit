//! Waveform as a pyramid of peaks (docs/ESPECIFICACAO.md section 8).
//!
//! The finest level has one (minimum, maximum) pair per 10 ms of audio; each
//! level above covers four times as much per pair. The timeline asks for the
//! level that gives about one pair per pixel, so drawing two hours costs the
//! same as drawing ten seconds.

use ae_core::time::Micros;
use thiserror::Error;

/// Part of the cache key: bump when the peaks or the file layout change.
pub const WAVEFORM_VERSION: u32 = 1;

const MAGIC: &[u8; 4] = b"AEWF";
/// Pairs of the finest level per second of audio.
const BASE_PEAKS_PER_SECOND: u32 = 100;
/// How many pairs of one level make one pair of the next.
const LEVEL_FACTOR: usize = 4;
/// Levels stop once one fits comfortably on a screen.
const SMALLEST_LEVEL: usize = 512;

/// Lowest and highest sample of a stretch of audio, as 16-bit values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Peak {
    pub min: i16,
    pub max: i16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum WaveformError {
    #[error("not a waveform file")]
    NotAWaveform,
    #[error("the waveform file is cut short or damaged")]
    Truncated,
    #[error("the waveform file has version {0}, this build reads {WAVEFORM_VERSION}")]
    Version(u32),
}

/// Peaks of one audio track at several resolutions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waveform {
    sample_rate: u32,
    /// Samples summarised by one pair of the finest level.
    bucket_samples: u32,
    total_samples: u64,
    /// Finest first.
    levels: Vec<Vec<Peak>>,
}

fn to_i16(sample: f32) -> i16 {
    // NaN becomes zero; values outside [-1, 1] clip.
    (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16
}

/// Builds a [`Waveform`] from samples that arrive in chunks of any size.
pub struct WaveformBuilder {
    sample_rate: u32,
    bucket_samples: u32,
    total_samples: u64,
    base: Vec<Peak>,
    /// The pair being filled and how many samples it has.
    current: (f32, f32),
    filled: u32,
}

impl WaveformBuilder {
    /// `sample_rate` is that of the samples that will be pushed.
    pub fn new(sample_rate: u32) -> Self {
        let sample_rate = sample_rate.max(1);
        Self {
            sample_rate,
            bucket_samples: (sample_rate / BASE_PEAKS_PER_SECOND).max(1),
            total_samples: 0,
            base: Vec::new(),
            current: (f32::MAX, f32::MIN),
            filled: 0,
        }
    }

    pub fn push(&mut self, samples: &[f32]) {
        for &sample in samples {
            self.current = (self.current.0.min(sample), self.current.1.max(sample));
            self.filled += 1;
            if self.filled == self.bucket_samples {
                self.close_bucket();
            }
        }
        self.total_samples += samples.len() as u64;
    }

    fn close_bucket(&mut self) {
        self.base.push(Peak {
            min: to_i16(self.current.0),
            max: to_i16(self.current.1),
        });
        self.current = (f32::MAX, f32::MIN);
        self.filled = 0;
    }

    pub fn finish(mut self) -> Waveform {
        if self.filled > 0 {
            self.close_bucket();
        }
        let mut levels = vec![self.base];
        while levels
            .last()
            .is_some_and(|level| level.len() > SMALLEST_LEVEL)
        {
            let finer = &levels[levels.len() - 1];
            let coarser = finer
                .chunks(LEVEL_FACTOR)
                .map(|group| Peak {
                    min: group.iter().map(|peak| peak.min).min().unwrap_or(0),
                    max: group.iter().map(|peak| peak.max).max().unwrap_or(0),
                })
                .collect();
            levels.push(coarser);
        }
        Waveform {
            sample_rate: self.sample_rate,
            bucket_samples: self.bucket_samples,
            total_samples: self.total_samples,
            levels,
        }
    }
}

/// Reads little-endian integers from a byte slice.
struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], WaveformError> {
        let (head, rest) = self
            .0
            .split_first_chunk::<N>()
            .ok_or(WaveformError::Truncated)?;
        self.0 = rest;
        Ok(*head)
    }

    fn u32(&mut self) -> Result<u32, WaveformError> {
        Ok(u32::from_le_bytes(self.take()?))
    }
}

impl Waveform {
    pub fn duration(&self) -> Micros {
        let micros = u128::from(self.total_samples) * 1_000_000 / u128::from(self.sample_rate);
        Micros(i64::try_from(micros).unwrap_or(i64::MAX))
    }

    pub fn level_count(&self) -> usize {
        self.levels.len()
    }

    /// Pairs per second of audio at `level`, as a fraction.
    fn level_rate(&self, level: usize) -> (u64, u64) {
        let factor = (LEVEL_FACTOR as u64).pow(level as u32);
        (
            u64::from(self.sample_rate),
            u64::from(self.bucket_samples) * factor,
        )
    }

    /// Pairs per second of audio at `level`.
    pub fn peaks_per_second(&self, level: usize) -> f64 {
        let (num, den) = self.level_rate(level);
        num as f64 / den as f64
    }

    /// The coarsest level that still has at least `wanted` pairs per second:
    /// what to draw when one pixel covers `1 / wanted` seconds.
    pub fn level_for(&self, wanted: f64) -> usize {
        (0..self.levels.len())
            .rev()
            .find(|&level| self.peaks_per_second(level) >= wanted)
            .unwrap_or(0)
    }

    /// Index, at `level`, of the pair that contains `time`.
    fn index_at(&self, level: usize, time: Micros) -> usize {
        let (num, den) = self.level_rate(level);
        let micros = u128::try_from(time.0.max(0)).unwrap_or(0);
        let index = micros * u128::from(num) / (u128::from(den) * 1_000_000);
        usize::try_from(index).unwrap_or(usize::MAX)
    }

    /// The pairs of `level` that cover `[start, end)`, and the index of the
    /// first one. An unknown level gives nothing.
    pub fn window(&self, level: usize, start: Micros, end: Micros) -> (usize, &[Peak]) {
        let Some(peaks) = self.levels.get(level) else {
            return (0, &[]);
        };
        let first = self.index_at(level, start).min(peaks.len());
        let last = if end > start {
            // The pair that holds the last instant before `end` is included.
            (self.index_at(level, end - Micros(1)) + 1).min(peaks.len())
        } else {
            first
        };
        (first, &peaks[first..last.max(first)])
    }

    /// The cache file: a small header and the levels, little-endian.
    pub fn to_bytes(&self) -> Vec<u8> {
        let pairs: usize = self.levels.iter().map(Vec::len).sum();
        let mut bytes = Vec::with_capacity(32 + self.levels.len() * 4 + pairs * 4);
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&WAVEFORM_VERSION.to_le_bytes());
        bytes.extend_from_slice(&self.sample_rate.to_le_bytes());
        bytes.extend_from_slice(&self.bucket_samples.to_le_bytes());
        bytes.extend_from_slice(&self.total_samples.to_le_bytes());
        bytes.extend_from_slice(&(self.levels.len() as u32).to_le_bytes());
        for level in &self.levels {
            bytes.extend_from_slice(&(level.len() as u32).to_le_bytes());
            for peak in level {
                bytes.extend_from_slice(&peak.min.to_le_bytes());
                bytes.extend_from_slice(&peak.max.to_le_bytes());
            }
        }
        bytes
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, WaveformError> {
        let mut reader = Reader(bytes);
        if &reader
            .take::<4>()
            .map_err(|_| WaveformError::NotAWaveform)?
            != MAGIC
        {
            return Err(WaveformError::NotAWaveform);
        }
        let version = reader.u32()?;
        if version != WAVEFORM_VERSION {
            return Err(WaveformError::Version(version));
        }
        let sample_rate = reader.u32()?;
        let bucket_samples = reader.u32()?;
        let total_samples = u64::from_le_bytes(reader.take()?);
        let level_count = reader.u32()?;
        if sample_rate == 0 || bucket_samples == 0 || level_count == 0 || level_count > 32 {
            return Err(WaveformError::Truncated);
        }
        let mut levels = Vec::with_capacity(level_count as usize);
        for _ in 0..level_count {
            let count = reader.u32()? as usize;
            let (data, rest) = reader
                .0
                .split_at_checked(count.checked_mul(4).ok_or(WaveformError::Truncated)?)
                .ok_or(WaveformError::Truncated)?;
            reader.0 = rest;
            levels.push(
                data.chunks_exact(4)
                    .map(|pair| Peak {
                        min: i16::from_le_bytes([pair[0], pair[1]]),
                        max: i16::from_le_bytes([pair[2], pair[3]]),
                    })
                    .collect(),
            );
        }
        Ok(Self {
            sample_rate,
            bucket_samples,
            total_samples,
            levels,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One minute at 16 kHz: silence with a full-scale click at 30.005 s.
    fn click() -> Waveform {
        let mut samples = vec![0.0f32; 16_000 * 60];
        samples[16_000 * 30 + 80] = 1.0;
        samples[16_000 * 30 + 81] = -0.5;
        let mut builder = WaveformBuilder::new(16_000);
        // Chunks that do not line up with the buckets.
        for chunk in samples.chunks(777) {
            builder.push(chunk);
        }
        builder.finish()
    }

    #[test]
    fn the_finest_level_has_one_pair_per_ten_milliseconds() {
        let waveform = click();
        assert_eq!(waveform.duration(), Micros(60_000_000));
        assert_eq!(waveform.peaks_per_second(0), 100.0);
        let (first, peaks) = waveform.window(0, Micros::ZERO, Micros(60_000_000));
        assert_eq!((first, peaks.len()), (0, 6000));
        let loud: Vec<usize> = (0..peaks.len()).filter(|&i| peaks[i].max > 0).collect();
        assert_eq!(loud, [3000]);
        assert_eq!(
            peaks[3000],
            Peak {
                min: -16384,
                max: 32767
            }
        );
    }

    #[test]
    fn every_level_keeps_the_extremes() {
        let waveform = click();
        // 6000, 1500, 375 pairs.
        assert_eq!(waveform.level_count(), 3);
        for level in 0..waveform.level_count() {
            let (_, peaks) = waveform.window(level, Micros::ZERO, Micros(60_000_000));
            assert_eq!(
                peaks.iter().map(|peak| peak.max).max(),
                Some(32767),
                "level {level}"
            );
            assert_eq!(
                peaks.iter().map(|peak| peak.min).min(),
                Some(-16384),
                "level {level}"
            );
            // The click is found at the same time whatever the level.
            let (first, around) = waveform.window(level, Micros(30_000_000), Micros(30_010_000));
            assert_eq!(around.len(), 1);
            assert_eq!(around[0].max, 32767, "level {level}, pair {first}");
        }
    }

    #[test]
    fn the_level_follows_the_zoom() {
        let waveform = click();
        // One pixel per 10 ms or finer: the finest level.
        assert_eq!(waveform.level_for(100.0), 0);
        assert_eq!(waveform.level_for(400.0), 0);
        // One pixel per 100 ms: 25 pairs per second are enough.
        assert_eq!(waveform.level_for(10.0), 1);
        // The whole minute in 300 pixels.
        assert_eq!(waveform.level_for(5.0), 2);
        assert_eq!(waveform.level_for(0.001), 2);
    }

    #[test]
    fn windows_are_clamped() {
        let waveform = click();
        let (first, peaks) = waveform.window(0, Micros(59_995_000), Micros(90_000_000));
        assert_eq!((first, peaks.len()), (5999, 1));
        assert_eq!(
            waveform
                .window(0, Micros(70_000_000), Micros(80_000_000))
                .1
                .len(),
            0
        );
        assert_eq!(waveform.window(0, Micros(5), Micros(5)).1.len(), 0);
        assert_eq!(
            waveform.window(9, Micros::ZERO, Micros(1_000_000)).1.len(),
            0
        );
        let (first, peaks) = waveform.window(0, Micros(-5), Micros(20_000));
        assert_eq!((first, peaks.len()), (0, 2));
    }

    #[test]
    fn a_partial_last_bucket_is_kept() {
        let mut builder = WaveformBuilder::new(16_000);
        builder.push(&[0.25; 200]);
        let waveform = builder.finish();
        let (_, peaks) = waveform.window(0, Micros::ZERO, Micros(1_000_000));
        assert_eq!(peaks.len(), 2);
        assert_eq!(waveform.duration(), Micros(12_500));
    }

    #[test]
    fn the_file_round_trips_and_rejects_damage() {
        let waveform = click();
        let bytes = waveform.to_bytes();
        assert_eq!(Waveform::from_bytes(&bytes), Ok(waveform));
        assert_eq!(
            Waveform::from_bytes(&bytes[..bytes.len() - 3]),
            Err(WaveformError::Truncated)
        );
        assert_eq!(
            Waveform::from_bytes(b"RIFFxxxx"),
            Err(WaveformError::NotAWaveform)
        );
        assert_eq!(
            Waveform::from_bytes(b"AE"),
            Err(WaveformError::NotAWaveform)
        );
        let mut newer = bytes.clone();
        newer[4] = 9;
        assert_eq!(Waveform::from_bytes(&newer), Err(WaveformError::Version(9)));
    }

    #[test]
    fn odd_samples_do_not_break_the_peaks() {
        let mut builder = WaveformBuilder::new(16_000);
        builder.push(&[f32::NAN, 7.0, -7.0, f32::INFINITY]);
        let waveform = builder.finish();
        let (_, peaks) = waveform.window(0, Micros::ZERO, Micros(1_000));
        assert_eq!(
            peaks,
            [Peak {
                min: -32767,
                max: 32767
            }]
        );
    }
}
