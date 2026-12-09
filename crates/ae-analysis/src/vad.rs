//! Voice activity detection (docs/ESPECIFICACAO.md section 8,
//! docs/adr/0011-vad-silero-com-tract.md).
//!
//! Two things are measured in one pass over the audio and cached together:
//! the probability of speech that the Silero model gives for each 32 ms, and
//! the level of every 4 ms. Turning them into stretches of speech is cheap
//! and depends on parameters, so it is done on demand ([`speech_ranges`]):
//! changing the parameters never runs the model again.

use ae_core::ops::SourceRange;
use ae_core::time::Micros;
use thiserror::Error;
use tract_onnx::prelude::*;

/// Part of the cache key: bump when the model, the level measurement or the
/// file layout change.
pub const VAD_VERSION: u32 = 1;
/// Sample rate the detector expects.
pub const VAD_SAMPLE_RATE: u32 = 16_000;

/// Silero VAD v5, the 16 kHz export for opset 15 (MIT licence).
static MODEL: &[u8] = include_bytes!("../models/silero_vad_16k_op15.onnx");

const MAGIC: &[u8; 4] = b"AEVD";
/// Samples the model judges at a time: 32 ms.
const FRAME: usize = 512;
/// Samples of the previous frame the model wants in front of each frame.
const CONTEXT: usize = 64;
/// Samples per level measurement: 4 ms, an exact eighth of a model frame.
const LEVEL_FRAME: usize = 64;
/// Level stored for digital silence, in hundredths of a dB.
const SILENCE_CDB: i16 = -12_000;

#[derive(Debug, Error)]
pub enum VadError {
    #[error("the voice detection model could not be run: {0}")]
    Model(String),
    #[error("not a voice activity file")]
    NotAVadFile,
    #[error("the voice activity file is cut short or damaged")]
    Truncated,
    #[error("the voice activity file has version {0}, this build reads {VAD_VERSION}")]
    Version(u32),
}

fn model_error(error: impl std::fmt::Display) -> VadError {
    VadError::Model(error.to_string())
}

/// What was measured on one audio track, before any decision about what is
/// speech.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceActivity {
    /// Probability of speech of each 32 ms frame, 0 to 255.
    probabilities: Vec<u8>,
    /// RMS level of each 4 ms, in hundredths of a dB relative to full scale.
    levels_cdb: Vec<i16>,
    total_samples: u64,
}

type Runnable = std::sync::Arc<TypedRunnableModel>;

/// Measures a [`VoiceActivity`] from 16 kHz mono samples that arrive in
/// chunks of any size.
pub struct VoiceActivityBuilder {
    model: Runnable,
    state: Tensor,
    /// `CONTEXT` samples of the previous frame followed by the frame being filled.
    window: Vec<f32>,
    probabilities: Vec<u8>,
    level_sum: f64,
    level_filled: usize,
    levels_cdb: Vec<i16>,
    total_samples: u64,
}

fn level_cdb(sum_of_squares: f64, samples: usize) -> i16 {
    if samples == 0 || sum_of_squares <= 0.0 {
        return SILENCE_CDB;
    }
    let rms = (sum_of_squares / samples as f64).sqrt();
    (2000.0 * rms.log10())
        .round()
        .clamp(f64::from(SILENCE_CDB), 0.0) as i16
}

impl VoiceActivityBuilder {
    pub fn new() -> Result<Self, VadError> {
        let model = tract_onnx::onnx()
            .model_for_read(&mut &MODEL[..])
            .and_then(|model| model.with_input_fact(0, f32::fact([1, CONTEXT + FRAME]).into()))
            .and_then(|model| model.with_input_fact(1, f32::fact([2, 1, 128]).into()))
            .and_then(|model| model.with_input_fact(2, i64::fact([0usize; 0]).into()))
            .and_then(|model| model.into_optimized())
            .and_then(|model| model.into_runnable())
            .map_err(model_error)?;
        Ok(Self {
            model,
            state: Tensor::zero::<f32>(&[2, 1, 128]).map_err(model_error)?,
            window: vec![0.0; CONTEXT],
            probabilities: Vec::new(),
            level_sum: 0.0,
            level_filled: 0,
            levels_cdb: Vec::new(),
            total_samples: 0,
        })
    }

    /// Runs the model on the full frame in `window` and keeps its tail as
    /// the context of the next one.
    fn judge_frame(&mut self) -> Result<(), VadError> {
        let input = Tensor::from_shape(&[1, CONTEXT + FRAME], &self.window).map_err(model_error)?;
        let rate = Tensor::from(i64::from(VAD_SAMPLE_RATE));
        let outputs = self
            .model
            .run(tvec!(input.into(), self.state.clone().into(), rate.into()))
            .map_err(model_error)?;
        let probability = outputs[0]
            .to_plain_array_view::<f32>()
            .map_err(model_error)?
            .iter()
            .next()
            .copied()
            .unwrap_or(0.0);
        self.state = outputs[1].clone().into_tensor();
        self.probabilities
            .push((probability.clamp(0.0, 1.0) * 255.0).round() as u8);
        self.window.drain(..FRAME);
        Ok(())
    }

    pub fn push(&mut self, samples: &[f32]) -> Result<(), VadError> {
        for &sample in samples {
            // The model and the level must never see NaN or infinity.
            let sample = if sample.is_finite() {
                sample.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            self.level_sum += f64::from(sample) * f64::from(sample);
            self.level_filled += 1;
            if self.level_filled == LEVEL_FRAME {
                self.levels_cdb.push(level_cdb(self.level_sum, LEVEL_FRAME));
                self.level_sum = 0.0;
                self.level_filled = 0;
            }
            self.window.push(sample);
            if self.window.len() == CONTEXT + FRAME {
                self.judge_frame()?;
            }
        }
        self.total_samples += samples.len() as u64;
        Ok(())
    }

    pub fn finish(mut self) -> Result<VoiceActivity, VadError> {
        // The last, partial frame is judged padded with silence.
        if self.window.len() > CONTEXT {
            self.window.resize(CONTEXT + FRAME, 0.0);
            self.judge_frame()?;
        }
        if self.level_filled > 0 {
            self.levels_cdb
                .push(level_cdb(self.level_sum, self.level_filled));
        }
        Ok(VoiceActivity {
            probabilities: self.probabilities,
            levels_cdb: self.levels_cdb,
            total_samples: self.total_samples,
        })
    }
}

/// How probabilities and levels become stretches of speech. Probabilities
/// are per thousand so the parameters can be stored and hashed exactly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VadParams {
    /// Speech starts when the probability reaches this.
    pub start_permille: u16,
    /// Speech ends when the probability stays under this.
    pub end_permille: u16,
    /// A quieter stretch shorter than this inside speech is still speech.
    pub min_silence: Micros,
    /// A stretch of speech shorter than this is discarded.
    pub min_speech: Micros,
}

impl Default for VadParams {
    /// Tuned for cuts: pauses of 100 ms are kept apart, which the detector
    /// built into whisper.cpp would merge.
    fn default() -> Self {
        Self {
            start_permille: 500,
            end_permille: 350,
            min_silence: Micros::from_millis(100),
            min_speech: Micros::from_millis(60),
        }
    }
}

fn samples_to_micros(samples: u64) -> Micros {
    let micros = u128::from(samples) * 1_000_000 / u128::from(VAD_SAMPLE_RATE);
    Micros(i64::try_from(micros).unwrap_or(i64::MAX))
}

/// Value below which `fraction` of the sorted values fall.
fn percentile(sorted: &[i16], fraction: f64) -> Option<i16> {
    let last = sorted.len().checked_sub(1)?;
    Some(sorted[(last as f64 * fraction).round() as usize])
}

impl VoiceActivity {
    pub fn duration(&self) -> Micros {
        samples_to_micros(self.total_samples)
    }

    /// Probability of speech (0 to 1) of the 32 ms frame that contains `time`.
    pub fn probability_at(&self, time: Micros) -> f32 {
        let sample =
            u128::try_from(time.0.max(0)).unwrap_or(0) * u128::from(VAD_SAMPLE_RATE) / 1_000_000;
        let frame = usize::try_from(sample / FRAME as u128).unwrap_or(usize::MAX);
        self.probabilities
            .get(frame)
            .map_or(0.0, |&value| f32::from(value) / 255.0)
    }

    /// Levels of `[start, end)`, one per 4 ms, in hundredths of a dB.
    pub fn levels(&self, range: SourceRange) -> &[i16] {
        let index = |time: Micros| {
            let sample = u128::try_from(time.0.max(0)).unwrap_or(0) * u128::from(VAD_SAMPLE_RATE)
                / 1_000_000;
            usize::try_from(sample / LEVEL_FRAME as u128)
                .unwrap_or(usize::MAX)
                .min(self.levels_cdb.len())
        };
        let (first, last) = (index(range.start), index(range.end));
        &self.levels_cdb[first..last.max(first)]
    }

    /// Stretches the model considers speech, by frames of 32 ms.
    fn coarse_ranges(&self, params: &VadParams) -> Vec<(usize, usize)> {
        let to_byte = |permille: u16| (u32::from(permille.min(1000)) * 255 / 1000) as u8;
        let (start_at, end_at) = (to_byte(params.start_permille), to_byte(params.end_permille));
        let frame_micros = samples_to_micros(FRAME as u64).0.max(1);
        let frames = |time: Micros| usize::try_from(time.0.max(0) / frame_micros).unwrap_or(0);
        // A pause must last longer than `min_silence` to split speech.
        let min_silence = frames(params.min_silence).max(1);

        let mut ranges: Vec<(usize, usize)> = Vec::new();
        let mut current: Option<(usize, usize)> = None;
        for (index, &probability) in self.probabilities.iter().enumerate() {
            match &mut current {
                None if probability >= start_at => current = Some((index, index + 1)),
                None => {}
                Some((_, end)) if probability >= end_at => *end = index + 1,
                Some((start, end)) if index - *end >= min_silence => {
                    ranges.push((*start, *end));
                    current = None;
                }
                Some(_) => {}
            }
        }
        ranges.extend(current);
        ranges
    }

    /// Typical level of the background and of the voice, in hundredths of
    /// a dB, given which model frames are speech.
    fn levels_by_frame(&self, coarse: &[(usize, usize)]) -> (i16, i16) {
        let per_frame = FRAME / LEVEL_FRAME;
        let mut speech = Vec::new();
        let mut background = Vec::new();
        let mut ranges = coarse.iter().peekable();
        for (index, &level) in self.levels_cdb.iter().enumerate() {
            let frame = index / per_frame;
            while ranges.peek().is_some_and(|&&(_, end)| end <= frame) {
                ranges.next();
            }
            if ranges.peek().is_some_and(|&&(start, _)| start <= frame) {
                speech.push(level);
            } else {
                background.push(level);
            }
        }
        speech.sort_unstable();
        background.sort_unstable();
        let floor = percentile(&background, 0.5)
            .or_else(|| percentile(&speech, 0.02))
            .unwrap_or(SILENCE_CDB);
        let voice = percentile(&speech, 0.7).unwrap_or(floor);
        (floor, voice)
    }

    /// Typical level of the background and of the voice, in hundredths of a
    /// dB, given the stretches of speech. `None` when there is no speech.
    pub fn background_and_voice(&self, speech: &[SourceRange]) -> Option<(i16, i16)> {
        if speech.is_empty() {
            return None;
        }
        let frame = samples_to_micros(FRAME as u64).0.max(1);
        let coarse: Vec<(usize, usize)> = speech
            .iter()
            .map(|range| {
                let index = |time: Micros| usize::try_from(time.0.max(0) / frame).unwrap_or(0);
                (
                    index(range.start),
                    index(range.end).max(index(range.start) + 1),
                )
            })
            .collect();
        Some(self.levels_by_frame(&coarse))
    }

    /// Time covered by one level measurement.
    pub fn level_step(&self) -> Micros {
        samples_to_micros(LEVEL_FRAME as u64)
    }

    /// Level that separates sound from the background, in hundredths of a dB.
    ///
    /// Half-way (in dB) between the background and the speech, but never
    /// more than 12 dB above the background: quiet consonants at the edges
    /// of words are much weaker than the vowels.
    fn edge_threshold(&self, coarse: &[(usize, usize)]) -> i16 {
        let (floor, voice) = self.levels_by_frame(coarse);
        let gap = (i32::from(voice) - i32::from(floor)).max(0);
        let above = (gap / 2).clamp(300, 1200);
        (i32::from(floor) + above).min(i32::from(i16::MAX)) as i16
    }

    /// Stretches of speech, with the edges placed by the level of the sound.
    ///
    /// The model answers per 32 ms and reacts a little late, which is too
    /// coarse to place a cut. Each edge it gives is moved, within 64 ms, to
    /// where the sound actually rises above (or falls back to) the
    /// background, at the 4 ms resolution of the level.
    pub fn speech_ranges(&self, params: &VadParams) -> Vec<SourceRange> {
        let coarse = self.coarse_ranges(params);
        let threshold = self.edge_threshold(&coarse);
        let per_frame = FRAME / LEVEL_FRAME;
        // Two model frames each way.
        let reach = 2 * per_frame;
        let loud = |index: usize| {
            self.levels_cdb
                .get(index)
                .is_some_and(|&level| level >= threshold)
        };
        let level_time = |index: usize| samples_to_micros((index * LEVEL_FRAME) as u64);

        let mut ranges: Vec<SourceRange> = Vec::new();
        for (start_frame, end_frame) in coarse {
            let (coarse_start, coarse_end) = (start_frame * per_frame, end_frame * per_frame);
            // Start: the earliest loud level reachable through loud levels
            // going back from the first loud one near the coarse start.
            let search_end = (coarse_start + reach).min(coarse_end);
            let first_loud = (coarse_start.saturating_sub(reach)..search_end).find(|&i| loud(i));
            let start = first_loud.unwrap_or(coarse_start);
            // End: one past the last loud level near the coarse end.
            let search_start = coarse_end.saturating_sub(reach).max(start);
            let limit = (coarse_end + reach).min(self.levels_cdb.len());
            let last_loud = (search_start..limit).rev().find(|&i| loud(i));
            let end = last_loud.map_or(coarse_end, |index| index + 1);

            let range = SourceRange::new(level_time(start), level_time(end).min(self.duration()));
            if range.duration() < params.min_speech {
                continue;
            }
            match ranges.last_mut() {
                // Refined edges may meet: keep the pieces as one.
                Some(previous) if range.start <= previous.end => {
                    previous.end = previous.end.max(range.end);
                }
                _ => ranges.push(range),
            }
        }
        ranges
    }

    /// The cache file: header, probabilities, levels; little-endian.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes =
            Vec::with_capacity(24 + self.probabilities.len() + self.levels_cdb.len() * 2);
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&VAD_VERSION.to_le_bytes());
        bytes.extend_from_slice(&self.total_samples.to_le_bytes());
        bytes.extend_from_slice(&(self.probabilities.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&(self.levels_cdb.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&self.probabilities);
        for level in &self.levels_cdb {
            bytes.extend_from_slice(&level.to_le_bytes());
        }
        bytes
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, VadError> {
        let (magic, rest) = bytes
            .split_first_chunk::<4>()
            .ok_or(VadError::NotAVadFile)?;
        if magic != MAGIC {
            return Err(VadError::NotAVadFile);
        }
        let (version, rest) = rest.split_first_chunk::<4>().ok_or(VadError::Truncated)?;
        let version = u32::from_le_bytes(*version);
        if version != VAD_VERSION {
            return Err(VadError::Version(version));
        }
        let (total, rest) = rest.split_first_chunk::<8>().ok_or(VadError::Truncated)?;
        let (frames, rest) = rest.split_first_chunk::<4>().ok_or(VadError::Truncated)?;
        let (levels, rest) = rest.split_first_chunk::<4>().ok_or(VadError::Truncated)?;
        let frames = u32::from_le_bytes(*frames) as usize;
        let levels = u32::from_le_bytes(*levels) as usize;
        let (probabilities, rest) = rest.split_at_checked(frames).ok_or(VadError::Truncated)?;
        let level_bytes = levels.checked_mul(2).ok_or(VadError::Truncated)?;
        if rest.len() != level_bytes {
            return Err(VadError::Truncated);
        }
        Ok(Self {
            probabilities: probabilities.to_vec(),
            levels_cdb: rest
                .chunks_exact(2)
                .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
                .collect(),
            total_samples: u64::from_le_bytes(*total),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An activity made by hand: `frames` holds (probability, level in dB)
    /// for each 32 ms.
    fn activity(frames: &[(u8, i16)]) -> VoiceActivity {
        VoiceActivity {
            probabilities: frames.iter().map(|&(probability, _)| probability).collect(),
            levels_cdb: frames
                .iter()
                .flat_map(|&(_, db)| std::iter::repeat_n(db * 100, FRAME / LEVEL_FRAME))
                .chain(std::iter::repeat_n(-6000, 0))
                .collect(),
            total_samples: (frames.len() * FRAME) as u64,
        }
    }

    fn millis(range: SourceRange) -> (i64, i64) {
        (range.start.0 / 1000, range.end.0 / 1000)
    }

    #[test]
    fn hysteresis_keeps_short_dips_and_splits_real_pauses() {
        let quiet = (5u8, -60i16);
        let speech = (240u8, -20i16);
        let doubt = (110u8, -22i16);
        let mut frames = vec![quiet; 10];
        frames.extend([speech; 10]);
        // Under the start threshold but over the end one: still speech.
        frames.extend([doubt; 2]);
        frames.extend([speech; 5]);
        // 4 frames (128 ms) of silence: longer than the 100 ms minimum.
        frames.extend([quiet; 4]);
        frames.extend([speech; 6]);
        frames.extend([quiet; 10]);
        let ranges = activity(&frames).speech_ranges(&VadParams::default());
        assert_eq!(
            ranges.iter().copied().map(millis).collect::<Vec<_>>(),
            [(320, 864), (992, 1184)]
        );
    }

    #[test]
    fn a_pause_shorter_than_the_minimum_does_not_split() {
        let quiet = (5u8, -60i16);
        let speech = (240u8, -20i16);
        let mut frames = vec![quiet; 5];
        frames.extend([speech; 10]);
        // The model dips for 64 ms but the sound never stops.
        frames.extend([(5u8, -21i16); 2]);
        frames.extend([speech; 10]);
        frames.extend([quiet; 5]);
        let ranges = activity(&frames).speech_ranges(&VadParams::default());
        assert_eq!(ranges.len(), 1);
        assert_eq!(millis(ranges[0]), (160, 864));
    }

    #[test]
    fn edges_follow_the_sound_not_the_model_frames() {
        let per_frame = FRAME / LEVEL_FRAME;
        let mut frames = vec![(5u8, -60i16); 10];
        frames.extend([(240u8, -20i16); 10]);
        frames.extend([(5u8, -60i16); 10]);
        let mut activity = activity(&frames);
        // The sound really starts 20 ms before the model noticed and stops
        // 32 ms before the model let go.
        for level in &mut activity.levels_cdb[10 * per_frame - 5..10 * per_frame] {
            *level = -2500;
        }
        for level in &mut activity.levels_cdb[20 * per_frame - 8..20 * per_frame] {
            *level = -6000;
        }
        let ranges = activity.speech_ranges(&VadParams::default());
        assert_eq!(ranges.len(), 1);
        assert_eq!(millis(ranges[0]), (320 - 20, 640 - 32));
    }

    #[test]
    fn blips_are_dropped_and_silence_gives_nothing() {
        let mut frames = vec![(5u8, -60i16); 10];
        frames.push((240, -20));
        frames.extend([(5u8, -60i16); 10]);
        let params = VadParams {
            min_speech: Micros::from_millis(60),
            ..VadParams::default()
        };
        assert!(activity(&frames).speech_ranges(&params).is_empty());
        assert!(activity(&[(0, -90); 50])
            .speech_ranges(&VadParams::default())
            .is_empty());
        assert!(activity(&[])
            .speech_ranges(&VadParams::default())
            .is_empty());
    }

    #[test]
    fn the_file_round_trips_and_rejects_damage() {
        let activity = activity(&[(5, -60), (240, -20), (200, -25)]);
        let bytes = activity.to_bytes();
        assert_eq!(VoiceActivity::from_bytes(&bytes).unwrap(), activity);
        assert!(matches!(
            VoiceActivity::from_bytes(&bytes[..bytes.len() - 1]),
            Err(VadError::Truncated)
        ));
        assert!(matches!(
            VoiceActivity::from_bytes(b"AEWFxxxxxxxx"),
            Err(VadError::NotAVadFile)
        ));
        let mut newer = bytes;
        newer[4] = 7;
        assert!(matches!(
            VoiceActivity::from_bytes(&newer),
            Err(VadError::Version(7))
        ));
    }

    #[test]
    fn the_model_runs_and_finds_no_speech_in_noise_free_silence() {
        let mut builder = VoiceActivityBuilder::new().unwrap();
        // Three seconds in chunks that do not line up with the frames, with
        // values the model must never receive.
        let mut samples = vec![0.0f32; 48_000];
        samples[100] = f32::NAN;
        samples[200] = f32::INFINITY;
        for chunk in samples.chunks(777) {
            builder.push(chunk).unwrap();
        }
        let activity = builder.finish().unwrap();
        assert_eq!(activity.duration(), Micros(3_000_000));
        // 48 000 / 512 = 93.75: the partial frame counts.
        assert_eq!(activity.probabilities.len(), 94);
        assert_eq!(activity.levels_cdb.len(), 750);
        assert!(activity.probability_at(Micros(1_500_000)) < 0.2);
        assert!(activity.speech_ranges(&VadParams::default()).is_empty());
    }
}
