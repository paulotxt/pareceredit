//! Runs the analyses of one media file, each with its own entry in the
//! content-addressed cache (docs/ESPECIFICACAO.md sections 5 and 8).
//!
//! An analysis is identified by a [`Job`]: its kind, the version of its
//! algorithm and its parameters give the cache key, so reopening a project
//! finds every result already made and a new version of one algorithm
//! invalidates only what that algorithm produced.

use std::path::{Path, PathBuf};

use ae_core::analysis::{AnalysisKind, AnalysisRecord, AnalysisStatus};
use ae_core::project::AssetId;
use ae_core::time::Micros;
use ae_media::{decode_mono_f32_stream, write_atomically, MediaError};
use ae_store::{cache_key, cache_path};
use ae_tasks::CancelToken;
use thiserror::Error;

use crate::breath::{BreathError, Noisiness, NoisinessBuilder, BREATHS_VERSION};
use crate::measure::{detect_scenes, measure_loudness, Loudness, LOUDNESS_VERSION, SCENES_VERSION};
use crate::vad::{VadError, VoiceActivity, VoiceActivityBuilder, VAD_SAMPLE_RATE, VAD_VERSION};
use crate::waveform::{Waveform, WaveformBuilder, WaveformError, WAVEFORM_VERSION};

#[derive(Debug, Error)]
pub enum AnalysisError {
    #[error(transparent)]
    Media(#[from] MediaError),
    #[error(transparent)]
    Vad(#[from] VadError),
    #[error(transparent)]
    Waveform(#[from] WaveformError),
    #[error(transparent)]
    Breath(#[from] BreathError),
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("stored analysis is not valid: {0}")]
    Json(#[from] serde_json::Error),
}

/// Version of each algorithm. The defaults are the current ones; a test
/// changes one to prove that nothing else is invalidated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Versions {
    pub waveform: u32,
    pub loudness: u32,
    pub vad: u32,
    pub scenes: u32,
    pub breaths: u32,
}

impl Default for Versions {
    fn default() -> Self {
        Self {
            waveform: WAVEFORM_VERSION,
            loudness: LOUDNESS_VERSION,
            vad: VAD_VERSION,
            scenes: SCENES_VERSION,
            breaths: BREATHS_VERSION,
        }
    }
}

impl Versions {
    fn of(&self, kind: AnalysisKind) -> u32 {
        match kind {
            AnalysisKind::Waveform => self.waveform,
            AnalysisKind::Loudness => self.loudness,
            AnalysisKind::Vad => self.vad,
            AnalysisKind::Scenes => self.scenes,
            AnalysisKind::Breaths => self.breaths,
        }
    }
}

/// Which picture the scene detection looks at. The result is stored apart
/// for each: a proxy is the same picture at another size, and what counts as
/// a change of scene in one is not guaranteed to count in the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picture {
    /// The original file.
    Original,
    /// The editing proxy of this height: much faster to decode.
    Proxy { height: u32 },
}

impl Picture {
    /// The picture as it goes into the cache key of the scenes.
    fn params(self) -> String {
        match self {
            Self::Original => "picture=original".to_owned(),
            Self::Proxy { height } => format!("picture=proxy;h={height}"),
        }
    }
}

/// What identifies the media being analysed.
#[derive(Debug, Clone, Copy)]
pub struct Subject<'a> {
    /// Content fingerprint of the original file.
    pub fast_hash: &'a str,
    /// The audio track that carries the voice; `None` when there is no audio.
    pub voice_track: Option<u32>,
    pub has_video: bool,
    /// Where the scenes are looked for; see [`Sources::picture`].
    pub picture: Picture,
}

/// One analysis of one media file and where its result is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub kind: AnalysisKind,
    pub algo_version: u32,
    /// The parameters the result depends on, as hashed into the key.
    pub params: String,
    pub cache_key: String,
    pub path: PathBuf,
}

impl Job {
    pub fn is_cached(&self) -> bool {
        self.path.is_file()
    }

    /// What the project stores about this analysis once it has run.
    pub fn record(&self, asset_id: AssetId, status: AnalysisStatus) -> AnalysisRecord {
        AnalysisRecord {
            asset_id,
            kind: self.kind,
            algo_version: self.algo_version,
            params_hash: blake3_hex(&self.params),
            cache_key: self.cache_key.clone(),
            status,
        }
    }
}

/// Short fingerprint of the parameters, for the project record.
fn blake3_hex(text: &str) -> String {
    // The cache key function already hashes with BLAKE3; reuse it so this
    // crate needs no hashing dependency of its own.
    cache_key("", "params", 0, text)[..16].to_owned()
}

fn extension(kind: AnalysisKind) -> &'static str {
    match kind {
        AnalysisKind::Waveform => "wf",
        AnalysisKind::Vad => "vad",
        AnalysisKind::Breaths => "br",
        AnalysisKind::Loudness | AnalysisKind::Scenes => "json",
    }
}

/// The analyses that apply to `subject`, with their place under `cache_root`.
pub fn jobs(cache_root: &Path, subject: &Subject<'_>, versions: &Versions) -> Vec<Job> {
    AnalysisKind::ALL
        .into_iter()
        .filter_map(|kind| {
            let params = match kind {
                AnalysisKind::Scenes => subject.has_video.then(|| subject.picture.params())?,
                // Everything else listens to the voice track.
                _ => format!("track={}", subject.voice_track?),
            };
            let algo_version = versions.of(kind);
            let key = cache_key(subject.fast_hash, kind.as_str(), algo_version, &params);
            Some(Job {
                kind,
                algo_version,
                path: cache_path(cache_root, kind.as_str(), &key, extension(kind)),
                params,
                cache_key: key,
            })
        })
        .collect()
}

/// Where the analyses read the media from.
#[derive(Debug, Clone, Copy)]
pub struct Sources<'a> {
    pub ffmpeg: &'a Path,
    /// The original file: the audio is always taken from it.
    pub original: &'a Path,
    /// What to look at for scene changes: the file [`Subject::picture`]
    /// names, the proxy (same picture, faster to decode) or the original.
    pub picture: &'a Path,
    /// Length of the media, for the progress report.
    pub duration: Micros,
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), AnalysisError> {
    write_atomically(path, |part| -> Result<(), AnalysisError> {
        std::fs::write(part, bytes)?;
        Ok(())
    })
}

/// Share of the whole work given to the pass over the audio.
const AUDIO_SHARE: f32 = 0.6;

/// Runs the `pending` jobs and stores their results. The three analyses that
/// listen to the audio share one decoding pass.
///
/// `on_progress` receives the fraction done and the name of the stage. On
/// failure or cancellation no partial file is left; results finished before
/// that stay in the cache.
pub fn run(
    pending: &[Job],
    subject: &Subject<'_>,
    sources: &Sources<'_>,
    cancel: &CancelToken,
    mut on_progress: impl FnMut(f32, &str),
) -> Result<(), AnalysisError> {
    let find = |kind: AnalysisKind| pending.iter().find(|job| job.kind == kind);
    let (waveform_job, vad_job, breaths_job) = (
        find(AnalysisKind::Waveform),
        find(AnalysisKind::Vad),
        find(AnalysisKind::Breaths),
    );

    if let (true, Some(track)) = (
        waveform_job.is_some() || vad_job.is_some() || breaths_job.is_some(),
        subject.voice_track,
    ) {
        on_progress(0.0, "audio");
        let mut waveform = waveform_job.map(|_| WaveformBuilder::new(VAD_SAMPLE_RATE));
        let mut voice = vad_job.map(|_| VoiceActivityBuilder::new()).transpose()?;
        let mut noisiness = breaths_job.map(|_| NoisinessBuilder::new());
        let mut model_error = None;
        let total = (sources.duration.0.max(1) as f64) * f64::from(VAD_SAMPLE_RATE) / 1e6;
        let mut seen = 0u64;
        let mut reported = 0.0f32;
        decode_mono_f32_stream(
            sources.ffmpeg,
            sources.original,
            track,
            VAD_SAMPLE_RATE,
            cancel,
            |samples| {
                if let Some(builder) = &mut waveform {
                    builder.push(samples);
                }
                if let (Some(builder), None) = (&mut voice, &model_error) {
                    model_error = builder.push(samples).err();
                }
                if let Some(builder) = &mut noisiness {
                    builder.push(samples);
                }
                seen += samples.len() as u64;
                let fraction = (seen as f64 / total).min(1.0) as f32 * AUDIO_SHARE;
                // About a hundred reports, however small the chunks.
                if fraction - reported >= 0.01 {
                    reported = fraction;
                    on_progress(fraction, "audio");
                }
            },
        )?;
        if let Some(error) = model_error {
            return Err(error.into());
        }
        if let (Some(job), Some(builder)) = (waveform_job, waveform) {
            write_file(&job.path, &builder.finish().to_bytes())?;
        }
        if let (Some(job), Some(builder)) = (vad_job, voice) {
            write_file(&job.path, &builder.finish()?.to_bytes())?;
        }
        if let (Some(job), Some(builder)) = (breaths_job, noisiness) {
            write_file(&job.path, &builder.finish().to_bytes())?;
        }
    }

    if let (Some(job), Some(track)) = (find(AnalysisKind::Loudness), subject.voice_track) {
        on_progress(AUDIO_SHARE, "loudness");
        let loudness = measure_loudness(sources.ffmpeg, sources.original, track, cancel)?;
        write_file(&job.path, &serde_json::to_vec(&loudness)?)?;
    }
    if let Some(job) = find(AnalysisKind::Scenes) {
        on_progress(0.75, "scenes");
        let scenes = detect_scenes(sources.ffmpeg, sources.picture, cancel)?;
        write_file(&job.path, &serde_json::to_vec(&scenes)?)?;
    }
    on_progress(1.0, "done");
    Ok(())
}

pub fn load_waveform(path: &Path) -> Result<Waveform, AnalysisError> {
    Ok(Waveform::from_bytes(&std::fs::read(path)?)?)
}

pub fn load_voice_activity(path: &Path) -> Result<VoiceActivity, AnalysisError> {
    Ok(VoiceActivity::from_bytes(&std::fs::read(path)?)?)
}

pub fn load_noisiness(path: &Path) -> Result<Noisiness, AnalysisError> {
    Ok(Noisiness::from_bytes(&std::fs::read(path)?)?)
}

pub fn load_loudness(path: &Path) -> Result<Loudness, AnalysisError> {
    Ok(serde_json::from_slice(&std::fs::read(path)?)?)
}

pub fn load_scenes(path: &Path) -> Result<Vec<Micros>, AnalysisError> {
    Ok(serde_json::from_slice(&std::fs::read(path)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUBJECT: Subject<'static> = Subject {
        fast_hash: "abc",
        voice_track: Some(0),
        has_video: true,
        picture: Picture::Original,
    };

    #[test]
    fn a_new_version_of_one_algorithm_invalidates_only_its_result() {
        let root = Path::new("cache");
        let current = jobs(root, &SUBJECT, &Versions::default());
        assert_eq!(current.len(), 5);
        let newer_vad = Versions {
            vad: VAD_VERSION + 1,
            ..Versions::default()
        };
        let changed: Vec<AnalysisKind> = jobs(root, &SUBJECT, &newer_vad)
            .iter()
            .zip(&current)
            .filter(|(after, before)| after.cache_key != before.cache_key)
            .map(|(after, _)| after.kind)
            .collect();
        assert_eq!(changed, [AnalysisKind::Vad]);
    }

    #[test]
    fn keys_follow_the_file_and_the_voice_track() {
        let root = Path::new("cache");
        let keys = |subject: &Subject<'_>| -> Vec<(AnalysisKind, String)> {
            jobs(root, subject, &Versions::default())
                .into_iter()
                .map(|job| (job.kind, job.cache_key))
                .collect()
        };
        let base = keys(&SUBJECT);
        assert_eq!(base, keys(&SUBJECT));
        // Another file: everything changes.
        let other = keys(&Subject {
            fast_hash: "xyz",
            ..SUBJECT
        });
        assert!(base.iter().zip(&other).all(|(a, b)| a.1 != b.1));
        // Another voice track: only the scenes, which do not listen, stay.
        let second_track = keys(&Subject {
            voice_track: Some(1),
            ..SUBJECT
        });
        let same: Vec<AnalysisKind> = base
            .iter()
            .zip(&second_track)
            .filter(|(a, b)| a.1 == b.1)
            .map(|(a, _)| a.0)
            .collect();
        assert_eq!(same, [AnalysisKind::Scenes]);
        // Another picture: only the scenes, which are the ones that look, change.
        let from_proxy = keys(&Subject {
            picture: Picture::Proxy { height: 720 },
            ..SUBJECT
        });
        let changed: Vec<AnalysisKind> = base
            .iter()
            .zip(&from_proxy)
            .filter(|(a, b)| a.1 != b.1)
            .map(|(a, _)| a.0)
            .collect();
        assert_eq!(changed, [AnalysisKind::Scenes]);
        let smaller_proxy = keys(&Subject {
            picture: Picture::Proxy { height: 540 },
            ..SUBJECT
        });
        assert_ne!(from_proxy[3], smaller_proxy[3]);
    }

    #[test]
    fn only_what_applies_to_the_media_is_listed() {
        let root = Path::new("cache");
        let kinds = |subject: &Subject<'_>| -> Vec<AnalysisKind> {
            jobs(root, subject, &Versions::default())
                .into_iter()
                .map(|job| job.kind)
                .collect()
        };
        assert_eq!(
            kinds(&Subject {
                voice_track: None,
                ..SUBJECT
            }),
            [AnalysisKind::Scenes]
        );
        assert_eq!(
            kinds(&Subject {
                has_video: false,
                ..SUBJECT
            }),
            [
                AnalysisKind::Waveform,
                AnalysisKind::Loudness,
                AnalysisKind::Vad,
                AnalysisKind::Breaths
            ]
        );
    }

    #[test]
    fn results_are_spread_by_kind_under_the_cache() {
        let all = jobs(Path::new("cache"), &SUBJECT, &Versions::default());
        let vad = &all[2];
        assert_eq!(vad.kind, AnalysisKind::Vad);
        assert_eq!(
            vad.path,
            Path::new("cache")
                .join("vad")
                .join(&vad.cache_key[..2])
                .join(format!("{}.vad", vad.cache_key))
        );
        let record = vad.record(AssetId(4), AnalysisStatus::Done);
        assert_eq!(record.cache_key, vad.cache_key);
        assert_eq!(record.algo_version, VAD_VERSION);
        assert_eq!(record.params_hash.len(), 16);
    }
}
