//! whisper.cpp transcription, model manager and word alignment.

mod models;
mod platform;
mod transcript;
mod whisper;

pub use models::{
    identify, manifest, model, recommended, Choice, DtwPreset, Hardware, ModelError, ModelSpec,
    ModelStore,
};

pub use transcript::{
    place_words, transcribe, windows, Audio, Done, HeardWord, Job, TranscribeOptions, Transcript,
    TRANSCRIPT_VERSION,
};
pub use whisper::{
    DtwModelPreset, Segment, TranscribeError, Transcriber, TranscriberOptions, SAMPLE_RATE,
};

/// What this machine offers to run a model, as the system reports it.
pub fn detect_hardware() -> Hardware {
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    Hardware {
        ram_gb: platform::ram_bytes().map_or(0.0, |bytes| bytes as f64 / GB),
        dedicated_vram_gb: platform::dedicated_vram_bytes().map(|bytes| bytes as f64 / GB),
        gpu_build: cfg!(feature = "vulkan"),
    }
}
