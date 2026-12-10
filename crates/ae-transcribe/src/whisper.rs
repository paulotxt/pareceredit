//! Thin, path-free wrapper over whisper.cpp (docs/adr/0006-transcricao.md).

use std::sync::Once;

use ae_core::time::Micros;
use ae_media::MediaError;
use thiserror::Error;
pub use whisper_rs::DtwModelPreset;
use whisper_rs::{
    DtwMode, DtwParameters, FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters,
};

/// Sample rate whisper.cpp expects: mono `f32` at 16 kHz.
pub const SAMPLE_RATE: u32 = 16_000;

/// whisper.cpp reports time in hundredths of a second.
const MICROS_PER_TICK: i64 = 10_000;

#[derive(Debug, Error)]
pub enum TranscribeError {
    #[error("failed to load the model: {0}")]
    Model(whisper_rs::WhisperError),
    #[error("transcription failed: {0}")]
    Inference(whisper_rs::WhisperError),
    #[error("whisper returned text that is not valid UTF-8")]
    InvalidText,
    #[error(transparent)]
    ModelFile(#[from] crate::models::ModelError),
    #[error("the audio could not be read: {0}")]
    Media(MediaError),
    #[error("the stored transcript is not valid: {0}")]
    Stored(String),
    #[error("cancelled")]
    Cancelled,
}

/// How a [`Transcriber`] is created.
#[derive(Debug, Clone)]
pub struct TranscriberOptions {
    /// Use the GPU when the build has a GPU backend. Ignored otherwise.
    pub use_gpu: bool,
    /// Alignment-head preset matching the model, for DTW token timestamps.
    pub dtw: Option<DtwModelPreset>,
}

/// One segment of recognised speech, in the time of the audio given to
/// [`Transcriber::transcribe`].
#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    pub start: Micros,
    pub end: Micros,
    pub text: String,
    /// How many tokens of the segment carry a DTW timestamp.
    pub dtw_tokens: usize,
}

/// A loaded whisper model.
pub struct Transcriber {
    context: WhisperContext,
}

impl Transcriber {
    /// Loads a model from the bytes of a `ggml` file.
    ///
    /// The model is given as bytes and not as a path on purpose: whisper.cpp
    /// opens files with a narrow-character API, which fails on Windows for
    /// paths with characters outside the active code page.
    pub fn from_model_bytes(
        model: &[u8],
        options: TranscriberOptions,
    ) -> Result<Self, TranscribeError> {
        silence_native_logs();
        let mut parameters = WhisperContextParameters::new();
        parameters.use_gpu(options.use_gpu);
        if let Some(model_preset) = options.dtw {
            parameters.dtw_parameters(DtwParameters {
                mode: DtwMode::ModelPreset { model_preset },
                ..DtwParameters::default()
            });
        }
        let context = WhisperContext::new_from_buffer_with_params(model, parameters)
            .map_err(TranscribeError::Model)?;
        Ok(Self { context })
    }

    pub(crate) fn context(&self) -> &WhisperContext {
        &self.context
    }

    /// Transcribes mono audio sampled at [`SAMPLE_RATE`].
    pub fn transcribe(
        &self,
        pcm: &[f32],
        language: &str,
        threads: u16,
    ) -> Result<Vec<Segment>, TranscribeError> {
        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_language(Some(language));
        params.set_n_threads(i32::from(threads.max(1)));
        params.set_token_timestamps(true);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_special(false);
        params.set_print_timestamps(false);

        let mut state = self
            .context
            .create_state()
            .map_err(TranscribeError::Inference)?;
        state
            .full(params, pcm)
            .map_err(TranscribeError::Inference)?;

        let mut segments = Vec::new();
        for segment in state.as_iter() {
            let text = segment.to_str().map_err(|_| TranscribeError::InvalidText)?;
            let dtw_tokens = (0..segment.n_tokens())
                .filter_map(|index| segment.get_token(index))
                .filter(|token| token.token_data().t_dtw >= 0)
                .count();
            segments.push(Segment {
                start: Micros(segment.start_timestamp() * MICROS_PER_TICK),
                end: Micros(segment.end_timestamp() * MICROS_PER_TICK),
                text: text.trim().to_owned(),
                dtw_tokens,
            });
        }
        Ok(segments)
    }
}

/// whisper.cpp and ggml print to stderr by default. Route their messages to
/// the crate's logging hooks, which discard them when no logger is installed.
fn silence_native_logs() {
    static ONCE: Once = Once::new();
    ONCE.call_once(whisper_rs::install_logging_hooks);
}
