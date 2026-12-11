//! The voice chain of docs/ESPECIFICACAO.md section 9.5 and its presets.
//!
//! The high-pass filter and DeepFilterNet run in [`crate::prepare`], on the
//! source timeline, and their result is cached. Everything else is FFmpeg
//! filter text, applied by the export after the cuts (render order of
//! section 4: cuts, then the voice chain, then the final loudness and
//! limiter). ADR 0015 explains the split.

use serde::{Deserialize, Serialize};

/// Corner of the high-pass filter that opens the chain, in Hz.
pub const HIGHPASS_HZ: u32 = 80;

/// The high-pass filter as FFmpeg text: two poles, Butterworth.
pub const HIGHPASS_FILTER: &str = "highpass=f=80:poles=2";

/// DeepFilterNet attenuation limit used when nothing else is chosen, in dB.
/// Upstream applies no limit at all; 20 dB keeps a little of the room so
/// the voice does not sound cut out of it (ADR 0015).
pub const DEFAULT_DENOISE_DB: u8 = 20;

/// Highest attenuation limit offered, in dB. Above it DeepFilterNet removes
/// all it can anyway.
pub const MAX_DENOISE_DB: u8 = 100;

/// Loudness target for social media, in LUFS (section 9.5).
pub const SOCIAL_MEDIA_LUFS: f64 = -14.0;

/// Highest true peak the export may have, in dBTP (S5-A1).
pub const MAX_TRUE_PEAK_DBTP: f64 = -1.0;

/// Ceiling of the limiter, in dB below full scale, measured on the sound
/// four times oversampled. The margin below [`MAX_TRUE_PEAK_DBTP`] absorbs
/// the overshoot of the AAC encoder (ADR 0015).
pub const LIMITER_CEILING_DB: f64 = -1.5;

/// Largest correction the normalisation applies, in dB. A quieter voice is
/// raised by this much and no more, so a nearly silent track does not turn
/// into amplified hiss.
pub const MAX_GAIN_DB: f64 = 30.0;

/// Copies the mono voice to both channels at the same level. Explicit, so
/// the loudness measured before the export is the loudness of the export:
/// a mono measurement reads 3 LU below the same sound on two channels.
pub const TO_STEREO: &str = "pan=stereo|c0=c0|c1=c0";

/// One band of the equaliser.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Band {
    /// Bell around `hz`, `q` wide.
    Peak { hz: u32, gain_db: f32, q: f32 },
    /// Shelf below `hz`.
    LowShelf { hz: u32, gain_db: f32 },
    /// Shelf above `hz`.
    HighShelf { hz: u32, gain_db: f32 },
}

impl Band {
    fn filter(self) -> String {
        match self {
            Self::Peak { hz, gain_db, q } => {
                format!("equalizer=f={hz}:t=q:w={q}:g={gain_db}")
            }
            Self::LowShelf { hz, gain_db } => format!("lowshelf=f={hz}:g={gain_db}"),
            Self::HighShelf { hz, gain_db } => format!("highshelf=f={hz}:g={gain_db}"),
        }
    }
}

/// Settings of the compressor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Compression {
    pub ratio: f32,
    /// Threshold, in dB above the integrated loudness of the voice. Tied to
    /// the voice and not to full scale, so a quiet recording and a loud one
    /// are compressed alike.
    pub above_loudness_db: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
}

/// What a preset does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PresetSpec {
    pub bands: &'static [Band],
    pub compression: Compression,
    /// Integrated loudness of the export, in LUFS.
    pub target_lufs: f64,
}

/// The audio presets of section 9.5. All of them are light: a few dB of
/// equalisation and a compressor that touches only the loudest syllables.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioPreset {
    /// "Voz natural": the voice as recorded, a little clearer.
    #[default]
    NaturalVoice,
    /// "Podcast": closer and denser, at -16 LUFS.
    Podcast,
    /// "Entrevista": speech intelligibility first.
    Interview,
    /// "Institucional": clean and even.
    Corporate,
    /// "Cinematográfico": fuller low end, more dynamics, quieter target.
    Cinematic,
}

impl AudioPreset {
    pub const ALL: [Self; 5] = [
        Self::NaturalVoice,
        Self::Podcast,
        Self::Interview,
        Self::Corporate,
        Self::Cinematic,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::NaturalVoice => "natural_voice",
            Self::Podcast => "podcast",
            Self::Interview => "interview",
            Self::Corporate => "corporate",
            Self::Cinematic => "cinematic",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|preset| preset.as_str() == text)
    }

    pub fn spec(self) -> PresetSpec {
        match self {
            Self::NaturalVoice => PresetSpec {
                bands: &[
                    Band::Peak {
                        hz: 250,
                        gain_db: -1.0,
                        q: 1.0,
                    },
                    Band::Peak {
                        hz: 4000,
                        gain_db: 1.0,
                        q: 1.0,
                    },
                ],
                compression: Compression {
                    ratio: 1.5,
                    above_loudness_db: 6.0,
                    attack_ms: 20.0,
                    release_ms: 250.0,
                },
                target_lufs: -16.0,
            },
            Self::Podcast => PresetSpec {
                bands: &[
                    Band::Peak {
                        hz: 300,
                        gain_db: -2.0,
                        q: 1.0,
                    },
                    Band::Peak {
                        hz: 3500,
                        gain_db: 2.0,
                        q: 1.0,
                    },
                    Band::HighShelf {
                        hz: 10_000,
                        gain_db: 1.0,
                    },
                ],
                compression: Compression {
                    ratio: 3.0,
                    above_loudness_db: 2.0,
                    attack_ms: 10.0,
                    release_ms: 150.0,
                },
                target_lufs: -16.0,
            },
            Self::Interview => PresetSpec {
                bands: &[
                    Band::Peak {
                        hz: 300,
                        gain_db: -1.5,
                        q: 1.0,
                    },
                    Band::Peak {
                        hz: 3000,
                        gain_db: 2.0,
                        q: 1.0,
                    },
                ],
                compression: Compression {
                    ratio: 2.0,
                    above_loudness_db: 4.0,
                    attack_ms: 15.0,
                    release_ms: 200.0,
                },
                target_lufs: -16.0,
            },
            Self::Corporate => PresetSpec {
                bands: &[
                    Band::Peak {
                        hz: 250,
                        gain_db: -1.0,
                        q: 1.0,
                    },
                    Band::Peak {
                        hz: 3000,
                        gain_db: 1.5,
                        q: 1.0,
                    },
                    Band::HighShelf {
                        hz: 10_000,
                        gain_db: 1.0,
                    },
                ],
                compression: Compression {
                    ratio: 2.0,
                    above_loudness_db: 4.0,
                    attack_ms: 15.0,
                    release_ms: 200.0,
                },
                target_lufs: -16.0,
            },
            Self::Cinematic => PresetSpec {
                bands: &[
                    Band::LowShelf {
                        hz: 120,
                        gain_db: 2.0,
                    },
                    Band::Peak {
                        hz: 400,
                        gain_db: -1.0,
                        q: 1.0,
                    },
                    Band::Peak {
                        hz: 5000,
                        gain_db: 1.0,
                        q: 1.0,
                    },
                ],
                compression: Compression {
                    ratio: 1.5,
                    above_loudness_db: 8.0,
                    attack_ms: 30.0,
                    release_ms: 300.0,
                },
                target_lufs: -18.0,
            },
        }
    }
}

/// The voice chain chosen for a source: the parameters of an `AudioChain`
/// operation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct VoiceChain {
    pub preset: AudioPreset,
    /// DeepFilterNet attenuation limit, in dB; zero turns noise reduction off.
    pub denoise_db: u8,
    /// Loudness of the export, in LUFS; `None` takes the preset's.
    #[serde(default)]
    pub target_lufs: Option<f64>,
}

impl Default for VoiceChain {
    fn default() -> Self {
        Self {
            preset: AudioPreset::default(),
            denoise_db: DEFAULT_DENOISE_DB,
            target_lufs: None,
        }
    }
}

impl VoiceChain {
    pub fn target_lufs(&self) -> f64 {
        self.target_lufs
            .unwrap_or_else(|| self.preset.spec().target_lufs)
    }

    /// Equaliser and compressor, for a voice whose integrated loudness is
    /// `voice_lufs` (`None`: too quiet to measure, and nothing to compress).
    pub fn shaping_filters(&self, voice_lufs: Option<f64>) -> String {
        let spec = self.preset.spec();
        let mut filters: Vec<String> = spec.bands.iter().map(|band| band.filter()).collect();
        if let Some(lufs) = voice_lufs {
            let compression = spec.compression;
            // acompressor takes the threshold as a linear level in
            // [2^-10, 1].
            let threshold = 10f64
                .powf((lufs + f64::from(compression.above_loudness_db)) / 20.0)
                .clamp(1.0 / 1024.0, 1.0);
            filters.push(format!(
                "acompressor=threshold={threshold:.6}:ratio={}:attack={}:release={}:makeup=1",
                compression.ratio, compression.attack_ms, compression.release_ms
            ));
        }
        filters.join(",")
    }
}

/// Gain that brings `measured` LUFS to `target`, within [`MAX_GAIN_DB`];
/// none when there was nothing to measure.
pub fn normalization_gain(target_lufs: f64, measured_lufs: Option<f64>) -> f64 {
    measured_lufs.map_or(0.0, |measured| {
        (target_lufs - measured).clamp(-MAX_GAIN_DB, MAX_GAIN_DB)
    })
}

/// [`finishing_filters`] for a sound that already has two channels: the
/// voice after the effects were added to it.
pub fn finishing_filters_stereo(gain_db: f64) -> String {
    let ceiling = 10f64.powf(LIMITER_CEILING_DB / 20.0);
    format!(
        "volume={gain_db:.2}dB,aresample=192000,\
         alimiter=limit={ceiling:.6}:attack=1:release=50:level=false:latency=true,\
         aresample=48000"
    )
}

/// The end of the chain: the linear gain of the normalisation, the limiter
/// and the copy to two channels.
///
/// The limiter works on the sound oversampled four times, so it holds the
/// peaks between samples too (true peak). `level=false` keeps it from
/// raising the sound back to full scale on its own, and `latency=true`
/// removes its look-ahead delay, so the sound stays on the picture.
pub fn finishing_filters(gain_db: f64) -> String {
    let ceiling = 10f64.powf(LIMITER_CEILING_DB / 20.0);
    format!(
        "volume={gain_db:.2}dB,aresample=192000,\
         alimiter=limit={ceiling:.6}:attack=1:release=50:level=false:latency=true,\
         aresample=48000,{TO_STEREO}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_round_trip_through_their_names() {
        for preset in AudioPreset::ALL {
            assert_eq!(AudioPreset::parse(preset.as_str()), Some(preset));
            let json = serde_json::to_string(&preset).unwrap();
            assert_eq!(json, format!("\"{}\"", preset.as_str()));
        }
    }

    #[test]
    fn the_podcast_preset_aims_at_minus_16() {
        let chain = VoiceChain {
            preset: AudioPreset::Podcast,
            ..VoiceChain::default()
        };
        assert_eq!(chain.target_lufs(), -16.0);
        let social = VoiceChain {
            target_lufs: Some(SOCIAL_MEDIA_LUFS),
            ..chain
        };
        assert_eq!(social.target_lufs(), -14.0);
    }

    #[test]
    fn the_compressor_threshold_follows_the_voice() {
        let chain = VoiceChain::default();
        let filters = chain.shaping_filters(Some(-26.0));
        // -26 + 6 dB = -20 dBFS = 0.1.
        assert!(
            filters.contains("acompressor=threshold=0.100000:ratio=1.5"),
            "{filters}"
        );
        assert!(
            filters.starts_with("equalizer=f=250:t=q:w=1:g=-1"),
            "{filters}"
        );
        assert!(!chain.shaping_filters(None).contains("acompressor"));
    }

    #[test]
    fn the_gain_is_bounded_and_skipped_for_silence() {
        assert_eq!(normalization_gain(-16.0, Some(-23.5)), 7.5);
        assert_eq!(normalization_gain(-16.0, Some(-70.0)), MAX_GAIN_DB);
        assert_eq!(normalization_gain(-16.0, None), 0.0);
    }

    #[test]
    fn the_limiter_never_levels_on_its_own() {
        let filters = finishing_filters(3.0);
        assert!(filters.starts_with("volume=3.00dB,"));
        assert!(filters.contains("level=false"));
        assert!(filters.contains("latency=true"));
        assert!(filters.contains("limit=0.841395"));
        assert!(filters.ends_with(TO_STEREO));
    }

    #[test]
    fn the_default_chain_is_stored_as_plain_json() {
        let json = serde_json::to_value(VoiceChain::default()).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"preset": "natural_voice", "denoise_db": 20, "target_lufs": null})
        );
    }
}
