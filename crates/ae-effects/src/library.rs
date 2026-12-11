//! The built-in library: the variants of each category, normalised and
//! written once as WAV files under the app's data folder.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::dsp::SAMPLE_RATE;
use crate::generate::{render, Category, Stereo};
use crate::loudness::{normalize, Normalized};

/// Changes whenever a generator changes: the files are written again under
/// a new folder, and projects keep naming the sounds by id.
pub const GENERATOR_VERSION: u32 = 1;
/// Loudness of every sound of the library (ADR 0017).
pub const TARGET_LUFS: f64 = -18.0;
/// Highest true peak of every sound of the library.
pub const MAX_TRUE_PEAK_DBTP: f64 = -1.0;
/// Variants generated per category.
pub const VARIANTS: u32 = 4;

#[derive(Debug, thiserror::Error)]
pub enum LibraryError {
    #[error("could not write the sound library: {0}")]
    Io(#[from] std::io::Error),
    #[error("the generator of {0} made a sound that cannot be normalised")]
    Unnormalisable(String),
}

/// One sound of the built-in library.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuiltinSound {
    /// Stable name, such as `whoosh-2`: projects refer to sounds by it.
    pub id: String,
    pub category: Category,
    pub variant: u32,
    pub path: PathBuf,
    pub duration_us: i64,
    pub lufs: f64,
    pub true_peak_dbtp: f64,
}

/// The seed of a variant: fixed, so every machine makes the same sounds.
pub fn seed(category: Category, variant: u32) -> u64 {
    let base = Category::ALL
        .iter()
        .position(|&other| other == category)
        .unwrap_or_default() as u64;
    0x005F_0EFF_EC75_0000 + base * 1000 + u64::from(variant)
}

pub fn sound_id(category: Category, variant: u32) -> String {
    format!("{}-{}", category.as_str(), variant + 1)
}

/// Folder of the sounds of this generator version under `root`.
pub fn builtin_dir(root: &Path) -> PathBuf {
    root.join(format!("builtin-v{GENERATOR_VERSION}"))
}

/// Renders and normalises one variant.
pub fn make(category: Category, variant: u32) -> Result<(Stereo, Normalized), LibraryError> {
    let mut sound = render(category, seed(category, variant));
    let Stereo { left, right } = &mut sound;
    let normalized = normalize(left, right, TARGET_LUFS, MAX_TRUE_PEAK_DBTP)
        .ok_or_else(|| LibraryError::Unnormalisable(sound_id(category, variant)))?;
    Ok((sound, normalized))
}

/// Writes every sound of the built-in library under `root` that is not there
/// yet, and lists them all. Files are written to a temporary name and
/// renamed, so a file under its final name is always complete.
pub fn ensure_builtin(root: &Path) -> Result<Vec<BuiltinSound>, LibraryError> {
    let dir = builtin_dir(root);
    std::fs::create_dir_all(&dir)?;
    let index_path = dir.join("index.json");
    if let Ok(bytes) = std::fs::read(&index_path) {
        if let Ok(sounds) = serde_json::from_slice::<Vec<BuiltinSound>>(&bytes) {
            if sounds.len() == Category::ALL.len() * VARIANTS as usize
                && sounds.iter().all(|sound| sound.path.is_file())
            {
                return Ok(sounds);
            }
        }
    }
    let mut sounds = Vec::new();
    for category in Category::ALL {
        for variant in 0..VARIANTS {
            let id = sound_id(category, variant);
            let path = dir.join(format!("{id}.wav"));
            let (sound, normalized) = make(category, variant)?;
            if !path.is_file() {
                write_wav(&path, &sound)?;
            }
            sounds.push(BuiltinSound {
                id,
                category,
                variant,
                path,
                duration_us: (sound.len() as i64 * 1_000_000) / i64::from(SAMPLE_RATE),
                lufs: normalized.lufs,
                true_peak_dbtp: normalized.true_peak_dbtp,
            });
        }
    }
    let json = serde_json::to_vec_pretty(&sounds)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    write_atomic(&index_path, &json)?;
    tracing::info!(sounds = sounds.len(), dir = %dir.display(), "sound library written");
    Ok(sounds)
}

pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut part = path.as_os_str().to_os_string();
    part.push(".part");
    let part = PathBuf::from(part);
    {
        let mut file = std::fs::File::create(&part)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    std::fs::rename(&part, path)
}

/// A stereo IEEE-float WAV at 48 kHz.
pub fn write_wav(path: &Path, sound: &Stereo) -> std::io::Result<()> {
    write_atomic(path, &wav_bytes(sound))
}

pub fn wav_bytes(sound: &Stereo) -> Vec<u8> {
    let frames = sound.len();
    let data = u32::try_from(frames * 8).unwrap_or(u32::MAX);
    let mut bytes = Vec::with_capacity(44 + frames * 8);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(data + 36).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&3u16.to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    bytes.extend_from_slice(&(SAMPLE_RATE * 8).to_le_bytes());
    bytes.extend_from_slice(&8u16.to_le_bytes());
    bytes.extend_from_slice(&32u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data.to_le_bytes());
    for (left, right) in sound.left.iter().zip(&sound.right) {
        bytes.extend_from_slice(&left.to_le_bytes());
        bytes.extend_from_slice(&right.to_le_bytes());
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_builtin_sound_reaches_the_target_under_the_peak_cap() {
        for category in Category::ALL {
            for variant in 0..VARIANTS {
                let (sound, normalized) = make(category, variant).unwrap();
                let id = sound_id(category, variant);
                assert!(
                    (normalized.lufs - TARGET_LUFS).abs() <= 0.1,
                    "{id}: {normalized:?}"
                );
                assert!(
                    normalized.true_peak_dbtp <= MAX_TRUE_PEAK_DBTP,
                    "{id}: {normalized:?}"
                );
                assert!(!sound.is_empty());
            }
        }
    }

    #[test]
    fn seeds_and_ids_are_distinct() {
        let mut seeds = std::collections::BTreeSet::new();
        let mut ids = std::collections::BTreeSet::new();
        for category in Category::ALL {
            for variant in 0..VARIANTS {
                assert!(seeds.insert(seed(category, variant)));
                assert!(ids.insert(sound_id(category, variant)));
            }
        }
    }
}
