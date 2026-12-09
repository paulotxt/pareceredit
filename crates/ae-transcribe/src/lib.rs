//! whisper.cpp transcription, model manager and word alignment.

mod whisper;

pub use whisper::{
    DtwModelPreset, Segment, TranscribeError, Transcriber, TranscriberOptions, SAMPLE_RATE,
};
