//! The first two stages of the voice chain, high-pass filter and
//! DeepFilterNet, run once per source and kept in the cache as a mono WAV.
//!
//! They run on the source timeline: the export cuts the result like it cuts
//! the original sound, and a new cut does not run the model again (ADR 0015).

use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use ae_core::time::Micros;
use ae_media::{decode_mono_f32_filtered, write_atomically, MediaError};
use ae_store::{cache_key, cache_path};
use ae_tasks::CancelToken;
use thiserror::Error;

use crate::chain::HIGHPASS_FILTER;
use crate::denoise::{DenoiseError, Denoiser, DELAY, HOP_SIZE, SAMPLE_RATE};

/// Part of the cache key: bump when the prepared sound changes for the same
/// parameters (filter, port of the model).
pub const PREPARE_VERSION: u32 = 1;

/// Which model made the sound, for the cache key.
const MODEL_ID: &str = "deepfilternet3@978576a";

/// Cache folder of the prepared voices.
const CACHE_KIND: &str = "voice";

#[derive(Debug, Error)]
pub enum PrepareError {
    #[error(transparent)]
    Media(#[from] MediaError),
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Denoise(#[from] DenoiseError),
    #[error("the voice is too long to be kept in one WAV file")]
    TooLong,
}

/// What to prepare.
#[derive(Debug, Clone, Copy)]
pub struct PrepareRequest<'a> {
    pub ffmpeg: &'a Path,
    /// The original file; it is only read.
    pub input: &'a Path,
    /// Index of the voice among the audio streams.
    pub audio_stream: u32,
    /// Content fingerprint of `input`.
    pub fast_hash: &'a str,
    pub cache_root: &'a Path,
    /// DeepFilterNet attenuation limit in dB; zero skips the model.
    pub denoise_db: u8,
    /// Length of the source, for the progress report.
    pub duration: Micros,
    /// For the sound of an external recorder (`input` is then that file):
    /// its time minus the source's for the same sound (ADR 0022, item 13).
    /// The result is moved onto the source and cut or padded to
    /// `duration`. Zero for the video's own sound, which is kept as it is.
    pub offset: Micros,
}

impl PrepareRequest<'_> {
    /// Where the prepared voice is kept.
    pub fn path(&self) -> PathBuf {
        let mut params = format!(
            "track={};hpf={HIGHPASS_FILTER};denoise={};model={MODEL_ID};rate={SAMPLE_RATE}",
            self.audio_stream, self.denoise_db
        );
        // Only an external sound has an offset: the keys of the video's own
        // sound stay what they were.
        if self.offset != Micros::ZERO {
            params.push_str(&format!(
                ";offset={};length={}",
                self.offset.0, self.duration.0
            ));
        }
        let key = cache_key(self.fast_hash, CACHE_KIND, PREPARE_VERSION, &params);
        cache_path(self.cache_root, CACHE_KIND, &key, "wav")
    }
}

/// Returns the prepared voice of `request`, making it first unless it is in
/// the cache: 48 kHz mono, 32-bit float, sample `n` at `n / 48000` s of the
/// source. `on_progress` gets the fraction done, from 0 to 1.
pub fn prepare_voice(
    request: &PrepareRequest<'_>,
    cancel: &CancelToken,
    mut on_progress: impl FnMut(f32),
) -> Result<PathBuf, PrepareError> {
    let path = request.path();
    if path.is_file() {
        on_progress(1.0);
        return Ok(path);
    }
    let expected = (request.duration.0.max(1) as f64 / 1e6 * f64::from(SAMPLE_RATE)).max(1.0);
    write_atomically(&path, |part| -> Result<(), PrepareError> {
        let mut writer = WavWriter::create(part)?;
        let mut stage = Stage::new(request.denoise_db)?;
        let mut align = Align::new(request.offset, request.duration);
        let mut error = None;
        let mut done = 0usize;
        decode_mono_f32_filtered(
            request.ffmpeg,
            request.input,
            request.audio_stream,
            SAMPLE_RATE,
            HIGHPASS_FILTER,
            cancel,
            |samples| {
                if error.is_some() {
                    return;
                }
                let aligned = align.take(samples);
                if let Err(failed) = stage.push(&aligned, &mut writer) {
                    error = Some(failed);
                }
                done += samples.len();
                on_progress((done as f64 / expected).min(0.99) as f32);
            },
        )?;
        if let Some(error) = error {
            return Err(error);
        }
        stage.push(&align.finish(), &mut writer)?;
        stage.finish(&mut writer)?;
        writer.finish()?;
        Ok(())
    })?;
    on_progress(1.0);
    Ok(path)
}

/// Moves an external sound onto the source timeline: drops its start when
/// it began recording before the video, puts silence first when it began
/// after, and cuts or pads the end to the length of the source. With no
/// offset, the samples pass as they are.
struct Align {
    /// Samples of the input still to drop.
    drop: usize,
    /// Silent samples still to put first.
    lead: usize,
    /// Samples still to let through; `None` lets everything through.
    left: Option<usize>,
}

impl Align {
    fn new(offset: Micros, duration: Micros) -> Self {
        if offset == Micros::ZERO {
            return Self {
                drop: 0,
                lead: 0,
                left: None,
            };
        }
        // To the nearest sample; a negative time is none.
        let samples = |time: i64| -> usize {
            let scaled = (i128::from(time) * i128::from(SAMPLE_RATE) + 500_000) / 1_000_000;
            usize::try_from(scaled.max(0)).unwrap_or(usize::MAX)
        };
        Self {
            drop: samples(offset.0),
            lead: samples(-offset.0),
            left: Some(samples(duration.0)),
        }
    }

    /// What of `samples` goes on, after the silence still owed.
    fn take(&mut self, samples: &[f32]) -> Vec<f32> {
        let dropped = self.drop.min(samples.len());
        self.drop -= dropped;
        let mut out = vec![0.0; self.lead];
        self.lead = 0;
        out.extend_from_slice(&samples[dropped..]);
        if let Some(left) = self.left.as_mut() {
            out.truncate(*left);
            *left -= out.len();
        }
        out
    }

    /// The silence that pads the end to the length of the source.
    fn finish(&mut self) -> Vec<f32> {
        let mut out = vec![0.0; self.lead];
        self.lead = 0;
        if let Some(left) = self.left.as_mut() {
            out.truncate(*left);
            *left -= out.len();
            out.resize(out.len() + *left, 0.0);
            *left = 0;
        }
        out
    }
}

/// The denoiser fed in whole frames, with its delay taken out: what it
/// writes lines up with what it reads.
struct Stage {
    denoiser: Option<Denoiser>,
    pending: Vec<f32>,
    /// Samples read so far.
    read: usize,
    /// Output samples still to drop: the model's delay.
    skip: usize,
    /// Samples written so far.
    written: usize,
    output: Vec<f32>,
}

impl Stage {
    fn new(denoise_db: u8) -> Result<Self, PrepareError> {
        let denoiser = match denoise_db {
            0 => None,
            limit => Some(Denoiser::new(f32::from(limit))?),
        };
        Ok(Self {
            denoiser,
            pending: Vec::with_capacity(HOP_SIZE),
            read: 0,
            skip: DELAY,
            written: 0,
            output: vec![0.0; HOP_SIZE],
        })
    }

    fn push(&mut self, samples: &[f32], writer: &mut WavWriter) -> Result<(), PrepareError> {
        self.read += samples.len();
        let Some(denoiser) = self.denoiser.as_mut() else {
            self.written += samples.len();
            return writer.write(samples);
        };
        for &sample in samples {
            self.pending.push(sample);
            if self.pending.len() < HOP_SIZE {
                continue;
            }
            denoiser.process(&self.pending, &mut self.output)?;
            self.pending.clear();
            let drop = self.skip.min(HOP_SIZE);
            self.skip -= drop;
            let keep = &self.output[drop..];
            self.written += keep.len();
            writer.write(keep)?;
        }
        Ok(())
    }

    /// Pushes silence through until every sample read has come out, then
    /// drops what the silence itself produced.
    fn finish(&mut self, writer: &mut WavWriter) -> Result<(), PrepareError> {
        let Some(denoiser) = self.denoiser.as_mut() else {
            return Ok(());
        };
        while self.written < self.read {
            self.pending.resize(HOP_SIZE, 0.0);
            denoiser.process(&self.pending, &mut self.output)?;
            self.pending.clear();
            let drop = self.skip.min(HOP_SIZE);
            self.skip -= drop;
            let missing = self.read - self.written;
            let keep = &self.output[drop..];
            let keep = &keep[..keep.len().min(missing)];
            self.written += keep.len();
            writer.write(keep)?;
        }
        Ok(())
    }
}

/// A mono 32-bit float WAV at [`SAMPLE_RATE`], written as it comes; the
/// sizes in the header are filled in by [`WavWriter::finish`].
struct WavWriter {
    file: BufWriter<File>,
    samples: u64,
}

const HEADER_BYTES: u32 = 44;

impl WavWriter {
    fn create(path: &Path) -> Result<Self, PrepareError> {
        let mut file = BufWriter::new(File::create(path)?);
        file.write_all(&header(0))?;
        Ok(Self { file, samples: 0 })
    }

    fn write(&mut self, samples: &[f32]) -> Result<(), PrepareError> {
        self.samples += samples.len() as u64;
        if self.samples * 4 > u64::from(u32::MAX - HEADER_BYTES) {
            return Err(PrepareError::TooLong);
        }
        for sample in samples {
            self.file.write_all(&sample.to_le_bytes())?;
        }
        Ok(())
    }

    fn finish(mut self) -> Result<(), PrepareError> {
        let data = u32::try_from(self.samples * 4).map_err(|_| PrepareError::TooLong)?;
        self.file.seek(SeekFrom::Start(0))?;
        self.file.write_all(&header(data))?;
        self.file.flush()?;
        self.file.get_ref().sync_all()?;
        Ok(())
    }
}

/// RIFF header of a mono IEEE float WAV with `data` bytes of samples.
fn header(data: u32) -> [u8; HEADER_BYTES as usize] {
    let mut header = [0u8; HEADER_BYTES as usize];
    let mut put = |at: usize, bytes: &[u8]| header[at..at + bytes.len()].copy_from_slice(bytes);
    put(0, b"RIFF");
    put(4, &(data + HEADER_BYTES - 8).to_le_bytes());
    put(8, b"WAVEfmt ");
    put(16, &16u32.to_le_bytes());
    // Format 3: IEEE float.
    put(20, &3u16.to_le_bytes());
    put(22, &1u16.to_le_bytes());
    put(24, &SAMPLE_RATE.to_le_bytes());
    put(28, &(SAMPLE_RATE * 4).to_le_bytes());
    put(32, &4u16.to_le_bytes());
    put(34, &32u16.to_le_bytes());
    put(36, b"data");
    put(40, &data.to_le_bytes());
    header
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_header_describes_mono_float_at_48_khz() {
        let header = header(960_000);
        assert_eq!(&header[0..4], b"RIFF");
        assert_eq!(
            u32::from_le_bytes([header[4], header[5], header[6], header[7]]),
            960_036
        );
        assert_eq!(u16::from_le_bytes([header[20], header[21]]), 3);
        assert_eq!(
            u32::from_le_bytes([header[24], header[25], header[26], header[27]]),
            48_000
        );
        assert_eq!(
            u32::from_le_bytes([header[40], header[41], header[42], header[43]]),
            960_000
        );
    }

    #[test]
    fn the_cache_key_changes_with_the_intensity() {
        let request = PrepareRequest {
            ffmpeg: Path::new("ffmpeg"),
            input: Path::new("a.mp4"),
            audio_stream: 0,
            fast_hash: "abc",
            cache_root: Path::new("cache"),
            denoise_db: 20,
            duration: Micros(1_000_000),
            offset: ae_core::time::Micros::ZERO,
        };
        let other = PrepareRequest {
            denoise_db: 30,
            ..request
        };
        assert_ne!(request.path(), other.path());
        assert!(request.path().starts_with(Path::new("cache").join("voice")));
    }

    #[test]
    fn only_an_external_sound_has_an_offset_in_its_key() {
        let own = PrepareRequest {
            ffmpeg: Path::new("ffmpeg"),
            input: Path::new("a.mp4"),
            audio_stream: 0,
            fast_hash: "abc",
            cache_root: Path::new("cache"),
            denoise_db: 0,
            duration: Micros(1_000_000),
            offset: Micros::ZERO,
        };
        let moved = PrepareRequest {
            offset: Micros(2_500_000),
            ..own
        };
        let further = PrepareRequest {
            offset: Micros(2_500_001),
            ..own
        };
        assert_ne!(own.path(), moved.path());
        assert_ne!(moved.path(), further.path());
    }

    #[test]
    fn an_external_sound_lands_on_the_source_timeline() {
        let duration = Micros(1_000_000 * 4 / 48_000);
        let input: Vec<f32> = (1..=10).map(|value| value as f32).collect();
        let run = |offset: i64| -> Vec<f32> {
            let mut align = Align::new(Micros(offset * 1_000_000 / 48_000), duration);
            let mut out = align.take(&input[..3]);
            out.extend(align.take(&input[3..]));
            out.extend(align.finish());
            out
        };
        // Recorder started 2 samples before the video: its first 2 go.
        assert_eq!(run(2), vec![3.0, 4.0, 5.0, 6.0]);
        // Started 2 samples after: 2 of silence first.
        assert_eq!(run(-2), vec![0.0, 0.0, 1.0, 2.0]);
        // Shorter than the source: padded at the end.
        let mut align = Align::new(Micros(1_000_000 * 8 / 48_000), duration);
        let mut out = align.take(&input);
        out.extend(align.finish());
        assert_eq!(out, vec![9.0, 10.0, 0.0, 0.0]);
        // No offset: everything passes, nothing is added.
        let mut align = Align::new(Micros::ZERO, duration);
        assert_eq!(align.take(&input).len(), 10);
        assert!(align.finish().is_empty());
    }
}
