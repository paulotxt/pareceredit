//! Waveform, VAD, scene detection, loudness and breath detection.

mod measure;
mod vad;
mod waveform;

pub use measure::{
    detect_scenes, measure_loudness, parse_loudness, parse_scenes, Loudness, LOUDNESS_VERSION,
    SCENES_VERSION,
};
pub use vad::{
    VadError, VadParams, VoiceActivity, VoiceActivityBuilder, VAD_SAMPLE_RATE, VAD_VERSION,
};
pub use waveform::{Peak, Waveform, WaveformBuilder, WaveformError, WAVEFORM_VERSION};
