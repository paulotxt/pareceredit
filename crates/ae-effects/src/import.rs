//! Sounds the user brings in (ADR 0017, item 6): decoded by FFmpeg, made
//! stereo at 48 kHz, normalised like the library and copied into the app's
//! folder with the license the user declared. The chosen file is only read.

use std::path::{Path, PathBuf};

use ae_media::{capture_stdout, MediaError};
use ae_tasks::CancelToken;
use serde::{Deserialize, Serialize};

use crate::dsp::SAMPLE_RATE;
use crate::generate::{Category, Stereo, MIN_SECONDS};
use crate::library::{wav_bytes, write_atomic, MAX_TRUE_PEAK_DBTP, TARGET_LUFS};
use crate::loudness::{integrated_lufs, normalize};

/// Longest sound accepted: an effect, not a music bed.
pub const MAX_IMPORT_SECONDS: f64 = 30.0;
/// Ids of imported sounds start with it; built-in ones never do.
pub const USER_PREFIX: &str = "user-";
/// Longest name and license kept.
pub const MAX_TEXT: usize = 200;

const INDEX: &str = "index.json";

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("could not write the imported sound: {0}")]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Media(#[from] MediaError),
    #[error("the license of the sound is required")]
    NoLicense,
    #[error("the file has no sound")]
    NoSound,
    #[error("the sound is silent: there is nothing to normalise")]
    Silent,
    #[error("the sound is longer than {MAX_IMPORT_SECONDS} s")]
    TooLong,
    #[error("the sound cannot be brought to the loudness of the library")]
    Unnormalisable,
    #[error("the list of imported sounds cannot be read: {0}")]
    Index(String),
}

/// One imported sound, as the list keeps it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportedSound {
    /// `user-<hash>`: projects refer to the sound by it.
    pub id: String,
    pub name: String,
    pub category: Category,
    /// What the user declared: "CC0", "bought from ...", "own recording".
    pub license: String,
    /// The file it came from, for the record.
    pub origin: String,
    /// The normalised copy.
    pub path: PathBuf,
    pub duration_us: i64,
    pub lufs: f64,
    pub true_peak_dbtp: f64,
}

/// What the list stores: the copy by file name, so the folder can move.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    id: String,
    name: String,
    category: Category,
    license: String,
    origin: String,
    file: String,
    duration_us: i64,
    lufs: f64,
    true_peak_dbtp: f64,
}

fn read_index(dir: &Path) -> Result<Vec<Entry>, ImportError> {
    match std::fs::read(dir.join(INDEX)) {
        Ok(bytes) => {
            serde_json::from_slice(&bytes).map_err(|error| ImportError::Index(error.to_string()))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error.into()),
    }
}

fn write_index(dir: &Path, entries: &[Entry]) -> Result<(), ImportError> {
    let json = serde_json::to_vec_pretty(entries)
        .map_err(|error| ImportError::Index(error.to_string()))?;
    Ok(write_atomic(&dir.join(INDEX), &json)?)
}

fn sound_of(dir: &Path, entry: Entry) -> ImportedSound {
    ImportedSound {
        path: dir.join(&entry.file),
        id: entry.id,
        name: entry.name,
        category: entry.category,
        license: entry.license,
        origin: entry.origin,
        duration_us: entry.duration_us,
        lufs: entry.lufs,
        true_peak_dbtp: entry.true_peak_dbtp,
    }
}

/// The sounds imported into `dir` whose copy is still there. A missing copy
/// is logged and left out.
pub fn imported(dir: &Path) -> Result<Vec<ImportedSound>, ImportError> {
    Ok(read_index(dir)?
        .into_iter()
        .map(|entry| sound_of(dir, entry))
        .filter(|sound| {
            let present = sound.path.is_file();
            if !present {
                tracing::warn!(id = %sound.id, path = %sound.path.display(), "imported sound missing");
            }
            present
        })
        .collect())
}

/// Decodes the first sound of `file` to stereo at 48 kHz, up to a little
/// past [`MAX_IMPORT_SECONDS`].
fn decode(ffmpeg: &Path, file: &Path, cancel: &CancelToken) -> Result<Stereo, ImportError> {
    let limit = format!("{}", MAX_IMPORT_SECONDS + 0.5);
    let mut args: Vec<std::ffi::OsString> = vec!["-i".into(), file.into()];
    for arg in [
        "-vn",
        "-t",
        &limit,
        "-af",
        &format!("aresample={SAMPLE_RATE}:async=1:first_pts=0"),
        "-ar",
        &SAMPLE_RATE.to_string(),
        "-ac",
        "2",
        "-f",
        "f32le",
        "pipe:1",
    ] {
        args.push(arg.into());
    }
    let bytes = capture_stdout(ffmpeg, &args, cancel)?;
    let mut left = Vec::with_capacity(bytes.len() / 8);
    let mut right = Vec::with_capacity(bytes.len() / 8);
    for frame in bytes.chunks_exact(8) {
        left.push(f32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]));
        right.push(f32::from_le_bytes([frame[4], frame[5], frame[6], frame[7]]));
    }
    Ok(Stereo { left, right })
}

fn clean(text: &str) -> String {
    text.trim().chars().take(MAX_TEXT).collect()
}

/// Imports `file` into `dir` under `name` and `category`, with the license
/// the user declared. Importing the same file again updates its name,
/// category and license and keeps its id.
pub fn import_sound(
    ffmpeg: &Path,
    file: &Path,
    dir: &Path,
    name: &str,
    category: Category,
    license: &str,
    cancel: &CancelToken,
) -> Result<ImportedSound, ImportError> {
    let license = clean(license);
    if license.is_empty() {
        return Err(ImportError::NoLicense);
    }
    let hash = ae_store::fast_hash(file)?;
    let id = format!("{USER_PREFIX}{}", hash.chars().take(16).collect::<String>());

    let mut sound = decode(ffmpeg, file, cancel)?;
    if sound.is_empty() {
        return Err(ImportError::NoSound);
    }
    let longest = (MAX_IMPORT_SECONDS * f64::from(SAMPLE_RATE)).round() as usize;
    if sound.len() > longest {
        return Err(ImportError::TooLong);
    }
    // Under 400 ms there is no integrated loudness: silence after it.
    let shortest = (f64::from(MIN_SECONDS) * f64::from(SAMPLE_RATE)).round() as usize;
    if sound.len() < shortest {
        sound.left.resize(shortest, 0.0);
        sound.right.resize(shortest, 0.0);
    }
    if integrated_lufs(&sound.left, &sound.right).is_none() {
        return Err(ImportError::Silent);
    }
    let Stereo { left, right } = &mut sound;
    let normalized = normalize(left, right, TARGET_LUFS, MAX_TRUE_PEAK_DBTP)
        .ok_or(ImportError::Unnormalisable)?;

    std::fs::create_dir_all(dir)?;
    let file_name = format!("{id}.wav");
    write_atomic(&dir.join(&file_name), &wav_bytes(&sound))?;
    let entry = Entry {
        id: id.clone(),
        name: {
            let name = clean(name);
            if name.is_empty() {
                file.file_stem()
                    .map(|stem| clean(&stem.to_string_lossy()))
                    .unwrap_or_else(|| id.clone())
            } else {
                name
            }
        },
        category,
        license,
        origin: file.display().to_string(),
        file: file_name,
        duration_us: (sound.len() as i64 * 1_000_000) / i64::from(SAMPLE_RATE),
        lufs: normalized.lufs,
        true_peak_dbtp: normalized.true_peak_dbtp,
    };
    let mut entries = read_index(dir)?;
    entries.retain(|other| other.id != id);
    entries.push(entry.clone());
    write_index(dir, &entries)?;
    tracing::info!(id = %id, "sound imported");
    Ok(sound_of(dir, entry))
}
