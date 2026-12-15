//! Waveform, VAD, scene detection, loudness, breath detection and faces.

mod breath;
pub mod faces;
mod measure;
mod run;
mod vad;
mod voice;
mod waveform;

pub use breath::{BreathError, Noisiness, NoisinessBuilder, BREATHS_VERSION};
pub use measure::{
    detect_scenes, measure_loudness, measure_loudness_between, parse_loudness, parse_scenes,
    Loudness, LOUDNESS_VERSION, SCENES_VERSION,
};
pub use run::{
    jobs, load_loudness, load_noisiness, load_scenes, load_voice_activity, load_waveform, run,
    AnalysisError, Job, Picture, Sources, Subject, Versions,
};
pub use vad::{
    VadError, VadParams, VoiceActivity, VoiceActivityBuilder, VAD_SAMPLE_RATE, VAD_VERSION,
};
pub use voice::{most_speech, speech_per_track};
pub use waveform::{Peak, Waveform, WaveformBuilder, WaveformError, WAVEFORM_VERSION};
