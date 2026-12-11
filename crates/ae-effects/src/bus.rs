//! The effects bus: every effect that is heard, mixed in output time into
//! one stereo stream at 48 kHz (ADR 0017, item 12). The export takes it as
//! one more input, encoded to FLAC, where long silences cost almost nothing.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use ae_core::ops::OpState;
use ae_media::{MediaError, RunningFfmpeg};
use ae_tasks::CancelToken;

use crate::dsp::SAMPLE_RATE;
use crate::generate::Stereo;
use crate::project::Projected;

#[derive(Debug, thiserror::Error)]
pub enum BusError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Media(#[from] MediaError),
    #[error("{0} is not a sound of the effects library")]
    NotALibrarySound(String),
    #[error("the sound {0} of an effect is missing: import it again or replace it")]
    MissingSound(String),
    /// What was added to the effects (the music) could not be mixed.
    #[error("{0}")]
    Bed(String),
}

/// Reads a WAV of the library: stereo IEEE float at 48 kHz, as
/// [`crate::library::write_wav`] writes it.
pub fn read_wav(path: &Path) -> Result<Stereo, BusError> {
    let bytes = std::fs::read(path)?;
    let bad = || BusError::NotALibrarySound(path.display().to_string());
    let field = |at: usize, length: usize| bytes.get(at..at + length).ok_or_else(bad);
    let u16_at = |at: usize| -> Result<u16, BusError> {
        let b = field(at, 2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    };
    let u32_at = |at: usize| -> Result<u32, BusError> {
        let b = field(at, 4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    if field(0, 4)? != b"RIFF"
        || field(8, 8)? != b"WAVEfmt "
        || u16_at(20)? != 3
        || u16_at(22)? != 2
        || u32_at(24)? != SAMPLE_RATE
        || u16_at(34)? != 32
        || field(36, 4)? != b"data"
    {
        return Err(bad());
    }
    let length = u32_at(40)? as usize;
    let data = field(44, length)?;
    let mut sound = Stereo::default();
    for frame in data.chunks_exact(8) {
        sound
            .left
            .push(f32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]));
        sound
            .right
            .push(f32::from_le_bytes([frame[4], frame[5], frame[6], frame[7]]));
    }
    Ok(sound)
}

/// The sounds an edit uses, decoded once.
#[derive(Debug, Clone, Default)]
pub struct Bank {
    sounds: HashMap<String, Stereo>,
}

impl Bank {
    /// Reads the sounds of `paths` (id to file).
    pub fn load(paths: &HashMap<String, PathBuf>) -> Result<Self, BusError> {
        let mut sounds = HashMap::new();
        for (id, path) in paths {
            sounds.insert(id.clone(), read_wav(path)?);
        }
        Ok(Self { sounds })
    }

    pub fn from_sounds(sounds: HashMap<String, Stereo>) -> Self {
        Self { sounds }
    }

    /// Length of each sound, in microseconds.
    pub fn durations(&self) -> HashMap<String, i64> {
        self.sounds
            .iter()
            .map(|(id, sound)| {
                (
                    id.clone(),
                    sound.len() as i64 * 1_000_000 / i64::from(SAMPLE_RATE),
                )
            })
            .collect()
    }

    pub fn get(&self, id: &str) -> Option<&Stereo> {
        self.sounds.get(id)
    }
}

/// The effects that are heard: accepted and turned on. A suggestion has no
/// effect until it is accepted.
pub fn audible(effects: &[Projected]) -> Vec<&Projected> {
    effects
        .iter()
        .filter(|effect| effect.enabled && effect.state == OpState::Accepted)
        .collect()
}

fn frames(us: i64) -> i64 {
    (i128::from(us) * i128::from(SAMPLE_RATE) / 1_000_000) as i64
}

/// Mixes the audible `effects` over `total_frames` frames, handing out
/// interleaved stereo chunks of at most `chunk` frames in order.
pub fn render_chunks<E>(
    effects: &[Projected],
    bank: &Bank,
    total_frames: usize,
    chunk: usize,
    mut sink: impl FnMut(&[f32]) -> Result<(), E>,
) -> Result<(), E> {
    struct Voice<'a> {
        sound: &'a Stereo,
        /// Output frame of the first frame played.
        start: i64,
        /// Frames of the sound played: `[from, to)`.
        from: usize,
        to: usize,
        gain: f32,
    }
    let mut voices: Vec<Voice<'_>> = audible(effects)
        .into_iter()
        .filter_map(|effect| {
            let sound = bank.get(&effect.sound)?;
            let from = (frames(effect.trim_start_us).max(0) as usize).min(sound.len());
            let to = (from + frames(effect.length_us).max(0) as usize).min(sound.len());
            Some(Voice {
                sound,
                start: frames(effect.start_us),
                from,
                to,
                gain: 10f32.powf(effect.volume_db / 20.0),
            })
        })
        .collect();
    voices.sort_by_key(|voice| voice.start);
    let chunk = chunk.max(1);
    let mut buffer = vec![0.0f32; chunk * 2];
    let mut first_live = 0;
    let mut position = 0usize;
    while position < total_frames {
        let length = chunk.min(total_frames - position);
        let window = &mut buffer[..length * 2];
        window.fill(0.0);
        let (start, end) = (position as i64, (position + length) as i64);
        while first_live < voices.len()
            && voices[first_live].start + (voices[first_live].to - voices[first_live].from) as i64
                <= start
            && voices[first_live].start < start
        {
            first_live += 1;
        }
        for voice in &voices[first_live..] {
            if voice.start >= end {
                break;
            }
            let voice_end = voice.start + (voice.to - voice.from) as i64;
            for frame in voice.start.max(start)..voice_end.min(end) {
                let source = voice.from + (frame - voice.start) as usize;
                let at = (frame - start) as usize * 2;
                window[at] += voice.sound.left[source] * voice.gain;
                window[at + 1] += voice.sound.right[source] * voice.gain;
            }
        }
        sink(window)?;
        position += length;
    }
    Ok(())
}

/// The whole bus in memory, for tests and short edits.
pub fn render(effects: &[Projected], bank: &Bank, total_frames: usize) -> Stereo {
    let mut out = Stereo::default();
    let _ =
        render_chunks::<std::convert::Infallible>(effects, bank, total_frames, 48_000, |chunk| {
            for frame in chunk.chunks_exact(2) {
                out.left.push(frame[0]);
                out.right.push(frame[1]);
            }
            Ok(())
        });
    out
}

/// Encodes the bus of `effects` over `duration_us` to a 24-bit FLAC at
/// `output`, streaming the samples to FFmpeg as they are mixed.
pub fn encode_flac(
    ffmpeg: &Path,
    effects: &[Projected],
    bank: &Bank,
    duration_us: i64,
    output: &Path,
    cancel: &CancelToken,
) -> Result<(), BusError> {
    encode_bus(
        ffmpeg,
        effects,
        bank,
        duration_us,
        output,
        cancel,
        |_, _| Ok(()),
    )
}

/// Like [`encode_flac`], with `bed` adding more sound to each block before
/// it is encoded: the music, which comes before the effects in the order of
/// the export (ADR 0019, item 6). `bed` gets the output frame of the first
/// frame of the block and the block, interleaved stereo.
pub fn encode_bus(
    ffmpeg: &Path,
    effects: &[Projected],
    bank: &Bank,
    duration_us: i64,
    output: &Path,
    cancel: &CancelToken,
    mut bed: impl FnMut(i64, &mut [f32]) -> Result<(), BusError> + Send,
) -> Result<(), BusError> {
    // An effect that should be heard and cannot be is an error, never a
    // silence.
    if let Some(effect) = audible(effects)
        .into_iter()
        .find(|effect| effect.missing || bank.get(&effect.sound).is_none())
    {
        return Err(BusError::MissingSound(effect.sound.clone()));
    }
    let total = frames(duration_us).max(0) as usize;
    let args: Vec<std::ffi::OsString> = [
        "-f",
        "f32le",
        "-ar",
        "48000",
        "-ac",
        "2",
        "-i",
        "pipe:0",
        "-c:a",
        "flac",
        "-sample_fmt",
        "s32",
        "-bits_per_raw_sample",
        "24",
        "-y",
    ]
    .iter()
    .map(std::ffi::OsString::from)
    .chain(std::iter::once(output.as_os_str().to_os_string()))
    .collect();
    let (running, stdin) = RunningFfmpeg::spawn_with_input(ffmpeg, args)?;
    let written = std::thread::scope(|scope| {
        let writer = scope.spawn(move || -> Result<(), BusError> {
            let mut stdin = std::io::BufWriter::with_capacity(1 << 20, stdin);
            let mut bytes = Vec::with_capacity(48_000 * 8);
            let mut mixed: Vec<f32> = Vec::with_capacity(48_000 * 2);
            let mut position = 0i64;
            render_chunks(effects, bank, total, 48_000, |chunk| {
                if cancel.is_cancelled() {
                    return Err(BusError::Io(std::io::Error::new(
                        std::io::ErrorKind::Interrupted,
                        "cancelled",
                    )));
                }
                mixed.clear();
                mixed.extend_from_slice(chunk);
                bed(position, &mut mixed)?;
                position += (chunk.len() / 2) as i64;
                bytes.clear();
                for value in &mixed {
                    bytes.extend_from_slice(&value.to_le_bytes());
                }
                Ok(stdin.write_all(&bytes)?)
            })?;
            Ok(stdin.flush()?)
        });
        let waited = running.wait(cancel, |_| {});
        let written = writer.join().unwrap_or_else(|_| {
            Err(std::io::Error::other("the effects bus writer stopped").into())
        });
        waited.map(|()| written)
    });
    match written {
        Ok(Ok(())) => Ok(()),
        // FFmpeg finished well but the samples did not all go: an error.
        Ok(Err(error)) => {
            ae_media::remove_leftover(output);
            Err(error)
        }
        Err(error) => {
            ae_media::remove_leftover(output);
            Err(error.into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_core::ops::OpId;

    fn effect(op: i64, sound: &str, start_us: i64, enabled: bool) -> Projected {
        Projected {
            op: OpId(op),
            state: OpState::Accepted,
            manual: true,
            sound: sound.into(),
            start_us,
            trim_start_us: 0,
            length_us: 1_000_000,
            volume_db: 0.0,
            enabled,
            missing: false,
        }
    }

    #[test]
    fn effects_land_where_they_start_at_their_volume() {
        let tone = Stereo {
            left: vec![0.5; 4800],
            right: vec![0.25; 4800],
        };
        let bank = Bank::from_sounds(HashMap::from([("t".to_owned(), tone)]));
        let mut quiet = effect(1, "t", 200_000, true);
        quiet.volume_db = -6.0;
        let effects = [
            effect(0, "t", 0, true),
            quiet,
            effect(2, "t", 400_000, false),
        ];
        let bus = render(&effects, &bank, 48_000);
        assert_eq!(bus.len(), 48_000);
        assert_eq!(bus.left[100], 0.5);
        assert_eq!(bus.right[100], 0.25);
        // 100 ms of sound, then silence until the second effect.
        assert_eq!(bus.left[5000], 0.0);
        assert!((bus.left[9600 + 10] - 0.5 * 0.501).abs() < 0.01);
        // The disabled one is not heard.
        assert!(bus.left[19_200..24_000].iter().all(|v| *v == 0.0));
    }

    #[test]
    fn a_trimmed_effect_plays_only_its_part() {
        let ramp = Stereo {
            left: (0..4800).map(|i| i as f32).collect(),
            right: vec![0.0; 4800],
        };
        let bank = Bank::from_sounds(HashMap::from([("r".to_owned(), ramp)]));
        let mut trimmed = effect(0, "r", 0, true);
        trimmed.trim_start_us = 50_000;
        trimmed.length_us = 10_000;
        let bus = render(&[trimmed], &bank, 4800);
        assert_eq!(bus.left[0], 2400.0);
        assert_eq!(bus.left[479], 2879.0);
        assert_eq!(bus.left[480], 0.0);
    }
}
