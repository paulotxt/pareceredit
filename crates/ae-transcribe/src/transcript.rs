//! From the sound of a media file to its words, with the time of each one
//! (docs/ESPECIFICACAO.md section 9.2, docs/adr/0013).
//!
//! The sound is read once, as it is decoded, and only the stretches where
//! the voice detector heard speech go to the model, a window of up to about
//! half a minute at a time. Long silences are never transcribed, which saves
//! time and keeps the model from making up words in them. Memory stays at
//! one window, whatever the length of the media.

use std::ffi::c_void;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use ae_core::ops::SourceRange;
use ae_core::time::Micros;
use ae_media::{decode_mono_f32_stream, write_atomically, MediaError};
use ae_store::{cache_key, cache_path};
use ae_tasks::CancelToken;
use serde::{Deserialize, Serialize};
use whisper_rs::{FullParams, SamplingStrategy};

use crate::models::{ModelSpec, ModelStore};
use crate::whisper::{TranscribeError, Transcriber, TranscriberOptions, SAMPLE_RATE};

/// Part of the cache key: bump when the way the words are made changes.
pub const TRANSCRIPT_VERSION: u32 = 1;

/// Longest stretch given to the model at once, unless a single stretch of
/// speech is longer (the model then goes through it in its own windows).
const WINDOW: Micros = Micros::from_millis(28_000);
/// A pause this long or longer starts a new window.
const LONG_PAUSE: Micros = Micros::from_millis(2_000);
/// Sound kept around each stretch of speech, so its first and last words
/// are whole.
const PADDING: Micros = Micros::from_millis(200);
/// How far a word edge may move to meet the edge of the speech the detector
/// found (docs/ESPECIFICACAO.md section 9.2).
const SNAP: Micros = Micros::from_millis(150);
/// Shortest a word can be.
const SHORTEST_WORD: Micros = Micros::from_millis(20);
/// whisper.cpp reports time in hundredths of a second.
const MICROS_PER_TICK: i64 = 10_000;

/// Hesitations written out in the prompt, so the model writes them out too
/// instead of leaving them out (docs/ESPECIFICACAO.md section 9.1).
const HESITATIONS: &str = "Hã, é... hum, então, tipo, ahn, né?";

/// One word as the model heard it, in the time of the media.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeardWord {
    pub text: String,
    pub start: Micros,
    pub end: Micros,
    /// How sure the model is of the word, 0 to 1: the mean probability of
    /// its tokens.
    pub confidence: f32,
}

/// What a transcription keeps in the cache.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transcript {
    /// Id of the model in the manifest.
    pub model: String,
    pub language: String,
    pub words: Vec<HeardWord>,
}

impl Transcript {
    pub fn to_bytes(&self) -> Result<Vec<u8>, TranscribeError> {
        serde_json::to_vec(self).map_err(|error| TranscribeError::Stored(error.to_string()))
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, TranscribeError> {
        serde_json::from_slice(bytes).map_err(|error| TranscribeError::Stored(error.to_string()))
    }

    /// The words, one space apart.
    pub fn text(&self) -> String {
        self.words
            .iter()
            .map(|word| word.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// How to transcribe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscribeOptions {
    /// Language code, `pt` by default.
    pub language: String,
    /// Names and terms to be written as the user writes them.
    pub glossary: Vec<String>,
    pub threads: u16,
}

impl TranscribeOptions {
    /// What each window starts from: the hesitations, then the glossary.
    pub fn prompt(&self) -> String {
        let terms: Vec<&str> = self
            .glossary
            .iter()
            .map(|term| term.trim())
            .filter(|term| !term.is_empty())
            .collect();
        if terms.is_empty() {
            HESITATIONS.to_owned()
        } else {
            format!("{HESITATIONS} {}.", terms.join(", "))
        }
    }

    /// Everything the words depend on, as it goes into the cache key.
    pub fn params(&self, model: &str, voice_track: u32) -> String {
        format!(
            "model={model};language={};track={voice_track};prompt={}",
            self.language,
            self.prompt()
        )
    }
}

fn midpoint(a: Micros, b: Micros) -> Micros {
    Micros(a.0 + (b.0 - a.0) / 2)
}

/// The stretches of the media given to the model: the stretches of speech,
/// with a little sound around them, grouped into windows of up to
/// [`WINDOW`] that never take in a long pause.
pub fn windows(speech: &[SourceRange], duration: Micros) -> Vec<SourceRange> {
    let mut windows: Vec<SourceRange> = Vec::new();
    for (index, range) in speech.iter().enumerate() {
        // The padding stops half-way to the neighbouring speech.
        let floor = match index.checked_sub(1).and_then(|before| speech.get(before)) {
            Some(previous) => midpoint(previous.end, range.start),
            None => Micros::ZERO,
        };
        let ceiling = speech
            .get(index + 1)
            .map_or(duration, |next| midpoint(range.end, next.start));
        let start = (range.start - PADDING).max(floor).max(Micros::ZERO);
        let end = (range.end + PADDING).min(ceiling).min(duration);
        if end <= start {
            continue;
        }
        let previous_end = index
            .checked_sub(1)
            .and_then(|before| speech.get(before))
            .map(|previous| previous.end);
        match windows.last_mut() {
            Some(window)
                if end - window.start <= WINDOW
                    && previous_end.is_some_and(|end| range.start - end < LONG_PAUSE) =>
            {
                window.end = end;
            }
            _ => windows.push(SourceRange::new(start, end)),
        }
    }
    windows
}

/// One token of the model, with times relative to its window.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Token {
    /// Raw bytes: a token can hold half of a character.
    pub bytes: Vec<u8>,
    pub probability: f32,
    pub start: Micros,
    pub end: Micros,
    /// Time from the alignment of the model's attention (DTW), when known.
    pub aligned: Option<Micros>,
    /// First token of a segment: it always starts a word.
    pub segment_start: bool,
}

fn is_punctuation(bytes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim();
    !text.is_empty() && text.chars().all(|character| !character.is_alphanumeric())
}

/// Groups tokens into words. A word starts at a token that begins with a
/// space or opens a segment; punctuation goes with the word before it.
///
/// The time the model's attention gives a token (DTW) falls at the end of
/// the token's sound, a little early if anything: measured on the fixture,
/// the first token of a word was aligned 100 to 600 ms after the word began,
/// and the token before it within 50 ms of that start for most words. So a
/// word starts where the token before it was aligned, and ends where its
/// own last token was.
pub(crate) fn words_from_tokens(tokens: &[Token], offset: Micros) -> Vec<HeardWord> {
    struct Building {
        bytes: Vec<u8>,
        start: Micros,
        end: Micros,
        probabilities: Vec<f32>,
    }
    let finish = |building: Building| -> Option<HeardWord> {
        let text = String::from_utf8_lossy(&building.bytes).trim().to_owned();
        if text.is_empty() || is_punctuation(text.as_bytes()) {
            return None;
        }
        let count = building.probabilities.len().max(1) as f32;
        Some(HeardWord {
            text,
            start: offset + building.start,
            end: offset + building.end.max(building.start),
            confidence: (building.probabilities.iter().sum::<f32>() / count).clamp(0.0, 1.0),
        })
    };

    let mut words = Vec::new();
    let mut current: Option<Building> = None;
    // Where the sound of the token before ends.
    let mut before: Option<Micros> = None;
    for token in tokens {
        let punctuation = is_punctuation(&token.bytes);
        let starts_word =
            (token.segment_start || token.bytes.first() == Some(&b' ')) && !punctuation;
        let ends_at = token.aligned.unwrap_or(token.end);
        if starts_word || current.is_none() {
            if let Some(word) = current.take().and_then(finish) {
                words.push(word);
            }
            current = Some(Building {
                bytes: Vec::new(),
                start: before.unwrap_or(token.start).min(ends_at),
                end: ends_at,
                probabilities: Vec::new(),
            });
        }
        if let Some(building) = current.as_mut() {
            building.bytes.extend_from_slice(&token.bytes);
            if !punctuation {
                building.end = building.end.max(ends_at);
                building.probabilities.push(token.probability);
            }
        }
        // Times never go back, even for a token the model could not align.
        before = Some(before.map_or(ends_at, |previous| previous.max(ends_at)));
    }
    if let Some(word) = current.and_then(finish) {
        words.push(word);
    }
    words
}

/// Puts the words in order and fits their edges to the speech the voice
/// detector found. No word starts or ends in a pause: a start in a pause
/// moves to where the next stretch of speech begins, an end in a pause back
/// to where the last one ended. The first word of a stretch starts with it
/// when its start is within [`SNAP`] of it; the last one ends with it.
/// Inside a stretch, a short gap between two words stays: it is a pause the
/// detector did not split the speech at.
pub fn place_words(mut words: Vec<HeardWord>, speech: &[SourceRange]) -> Vec<HeardWord> {
    words.sort_by_key(|word| word.start);
    for index in 1..words.len() {
        let floor = words[index - 1].start;
        if words[index].start < floor {
            words[index].start = floor;
        }
    }
    let count = words.len();
    for index in 0..count {
        let (start, end) = (words[index].start, words[index].end.max(words[index].start));
        let previous_start = index
            .checked_sub(1)
            .and_then(|before| words.get(before))
            .map(|previous| previous.start);
        let next_start = words.get(index + 1).map(|next| next.start);

        // The first stretch that is not over when the word starts.
        let new_start = match speech.iter().find(|range| range.end > start) {
            // In a pause, and the word reaches into the speech after it.
            Some(range) if start < range.start && range.start < end.max(start + SNAP) => {
                range.start
            }
            // Just inside a stretch, with no word of the stretch before it.
            Some(range)
                if range.start <= start
                    && start - range.start <= SNAP
                    && previous_start.is_none_or(|previous| previous < range.start) =>
            {
                range.start
            }
            _ => start,
        };
        // The last stretch that began before the word ends.
        let new_end = match speech.iter().rev().find(|range| range.start < end) {
            // In a pause after the speech.
            Some(range) if end > range.end && range.end > new_start => range.end,
            // The last word of its stretch ends with it.
            Some(range) if end <= range.end && next_start.is_none_or(|next| next >= range.end) => {
                range.end
            }
            _ => end,
        };
        words[index].start = new_start;
        words[index].end = new_end;
    }
    for index in 0..count {
        let start = words[index].start;
        let limit = words.get(index + 1).map(|next| next.start);
        let mut end = words[index].end.max(start + SHORTEST_WORD);
        if let Some(limit) = limit {
            end = end.min(limit.max(start));
        }
        words[index].end = end;
    }
    words
}

/// Called by whisper.cpp between steps of its computation: `true` stops it.
///
/// whisper-rs 0.16 has `set_abort_callback_safe`, but it hands whisper a
/// boxed closure and reads it back as the bare closure type, which is
/// undefined behaviour (in practice it aborted every call). This callback
/// reads the flag of a [`CancelToken`] instead.
unsafe extern "C" fn abort_when_cancelled(flag: *mut c_void) -> bool {
    // SAFETY: `flag` is the flag of the token borrowed by `window_tokens`,
    // which outlives the call to whisper that uses this callback.
    let flag = unsafe { &*(flag as *const AtomicBool) };
    flag.load(Ordering::SeqCst)
}

fn tick(value: i64) -> Micros {
    Micros(value.max(0) * MICROS_PER_TICK)
}

/// Runs the model on one window of 16 kHz samples.
fn window_tokens(
    transcriber: &Transcriber,
    pcm: &[f32],
    options: &TranscribeOptions,
    prompt: &str,
    cancel: &CancelToken,
) -> Result<Vec<Token>, TranscribeError> {
    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    params.set_language(Some(&options.language));
    params.set_n_threads(i32::from(options.threads.max(1)));
    params.set_token_timestamps(true);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_special(false);
    params.set_print_timestamps(false);
    params.set_initial_prompt(prompt);
    // "[Música]" and the like are not words of the speaker.
    params.set_suppress_nst(true);
    // SAFETY: the flag stays alive for the whole `full` call below, since
    // `cancel` is borrowed for the whole function.
    unsafe {
        params.set_abort_callback(Some(abort_when_cancelled));
        params.set_abort_callback_user_data(cancel.flag() as *const AtomicBool as *mut c_void);
    }

    let mut state = transcriber
        .context()
        .create_state()
        .map_err(TranscribeError::Inference)?;
    let outcome = state.full(params, pcm);
    if cancel.is_cancelled() {
        return Err(TranscribeError::Cancelled);
    }
    outcome.map_err(TranscribeError::Inference)?;

    let special = transcriber.context().token_eot();
    let mut tokens = Vec::new();
    for segment in state.as_iter() {
        let mut first = true;
        for index in 0..segment.n_tokens() {
            let Some(token) = segment.get_token(index) else {
                continue;
            };
            // Ids from the end of text on are control and timestamp tokens.
            if token.token_id() >= special {
                continue;
            }
            let data = token.token_data();
            let bytes = token
                .to_bytes()
                .map_err(TranscribeError::Inference)?
                .to_vec();
            tokens.push(Token {
                bytes,
                probability: data.p,
                start: tick(data.t0),
                end: tick(data.t1),
                aligned: (data.t_dtw >= 0).then(|| tick(data.t_dtw)),
                segment_start: first,
            });
            first = false;
        }
    }
    Ok(tokens)
}

fn to_sample(time: Micros) -> usize {
    let sample = u128::try_from(time.0.max(0)).unwrap_or(0) * u128::from(SAMPLE_RATE) / 1_000_000;
    usize::try_from(sample).unwrap_or(usize::MAX)
}

/// The audio decoded so far and the windows still to transcribe.
struct Runner<'a> {
    transcriber: &'a Transcriber,
    options: &'a TranscribeOptions,
    prompt: String,
    cancel: &'a CancelToken,
    windows: Vec<SourceRange>,
    next: usize,
    /// Samples from `buffer_start` on.
    buffer: Vec<f32>,
    buffer_start: usize,
    words: Vec<HeardWord>,
    done: i64,
    total: i64,
}

impl Runner<'_> {
    /// Takes more samples and transcribes every window they complete. With
    /// `finished`, the windows that reach past the end of the sound too.
    fn feed(
        &mut self,
        samples: &[f32],
        finished: bool,
        on_progress: &mut dyn FnMut(f32),
    ) -> Result<(), TranscribeError> {
        self.buffer.extend_from_slice(samples);
        while let Some(window) = self.windows.get(self.next).copied() {
            let available = self.buffer_start + self.buffer.len();
            let (first, last) = (to_sample(window.start), to_sample(window.end));
            if available < last && !finished {
                break;
            }
            let from = first
                .saturating_sub(self.buffer_start)
                .min(self.buffer.len());
            let to = last
                .saturating_sub(self.buffer_start)
                .min(self.buffer.len());
            if to > from {
                let tokens = window_tokens(
                    self.transcriber,
                    &self.buffer[from..to],
                    self.options,
                    &self.prompt,
                    self.cancel,
                )?;
                // The window was cut from the sample it starts at.
                let offset = Micros(
                    i64::try_from(
                        (self.buffer_start + from) as u128 * 1_000_000 / u128::from(SAMPLE_RATE),
                    )
                    .unwrap_or(i64::MAX),
                );
                self.words.extend(words_from_tokens(&tokens, offset));
            }
            self.done += window.duration().0;
            on_progress((self.done as f64 / self.total.max(1) as f64) as f32);
            self.next += 1;
        }
        // Nothing before the next window is needed any more.
        let keep_from = self
            .windows
            .get(self.next)
            .map_or(usize::MAX, |window| to_sample(window.start));
        let drop = keep_from
            .saturating_sub(self.buffer_start)
            .min(self.buffer.len());
        if drop > 0 {
            self.buffer.drain(..drop);
            self.buffer_start += drop;
        }
        Ok(())
    }
}

/// Where the sound comes from.
#[derive(Debug, Clone, Copy)]
pub struct Audio<'a> {
    pub ffmpeg: &'a Path,
    pub media: &'a Path,
    /// Audio track, counted among the audio tracks.
    pub track: u32,
    pub duration: Micros,
}

/// Transcribes the stretches of `speech` of a media file.
///
/// `on_progress` receives the fraction of the speech done. The words come in
/// order, in the time of the media, with their edges fitted to `speech`.
pub fn transcribe(
    transcriber: &Transcriber,
    audio: &Audio<'_>,
    speech: &[SourceRange],
    options: &TranscribeOptions,
    cancel: &CancelToken,
    mut on_progress: impl FnMut(f32),
) -> Result<Vec<HeardWord>, TranscribeError> {
    let windows = windows(speech, audio.duration);
    let total = windows.iter().map(|window| window.duration().0).sum();
    let mut runner = Runner {
        transcriber,
        options,
        prompt: options.prompt(),
        cancel,
        windows,
        next: 0,
        buffer: Vec::new(),
        buffer_start: 0,
        words: Vec::new(),
        done: 0,
        total,
    };
    if runner.windows.is_empty() {
        on_progress(1.0);
        return Ok(Vec::new());
    }
    // The decoding stops as soon as the transcription fails or is cancelled.
    let decoding = CancelToken::new();
    let mut failure: Option<TranscribeError> = None;
    let decoded = decode_mono_f32_stream(
        audio.ffmpeg,
        audio.media,
        audio.track,
        SAMPLE_RATE,
        &decoding,
        |samples| {
            if failure.is_some() {
                return;
            }
            if cancel.is_cancelled() {
                decoding.cancel();
                return;
            }
            if let Err(error) = runner.feed(samples, false, &mut on_progress) {
                failure = Some(error);
                decoding.cancel();
            }
        },
    );
    if let Some(error) = failure {
        return Err(error);
    }
    match decoded {
        Err(MediaError::Cancelled) => return Err(TranscribeError::Cancelled),
        Err(error) => return Err(TranscribeError::Media(error)),
        Ok(()) => {}
    }
    runner.feed(&[], true, &mut on_progress)?;
    Ok(place_words(runner.words, speech))
}

/// One media file to transcribe, and where its transcript is kept.
#[derive(Debug, Clone, Copy)]
pub struct Job<'a> {
    pub audio: Audio<'a>,
    /// Content fingerprint of the media, for the cache key.
    pub fast_hash: &'a str,
    pub cache_root: &'a Path,
    pub model: &'static ModelSpec,
    pub models: &'a ModelStore,
    pub use_gpu: bool,
    pub options: &'a TranscribeOptions,
}

/// A transcript, and where it is in the cache.
#[derive(Debug, Clone, PartialEq)]
pub struct Done {
    pub transcript: Transcript,
    pub cache_key: String,
    /// Found in the cache: nothing was transcribed.
    pub from_cache: bool,
}

impl Job<'_> {
    /// Key of the transcript in the cache: the media, the voice track, the
    /// model, the language and the prompt.
    pub fn cache_key(&self) -> String {
        cache_key(
            self.fast_hash,
            "transcript",
            TRANSCRIPT_VERSION,
            &self.options.params(&self.model.id, self.audio.track),
        )
    }

    /// The transcript of the cache, or a new one, which then goes to the
    /// cache. `on_progress` receives the fraction done and the stage.
    pub fn run(
        &self,
        speech: &[SourceRange],
        cancel: &CancelToken,
        mut on_progress: impl FnMut(f32, &str),
    ) -> Result<Done, TranscribeError> {
        let key = self.cache_key();
        let path = cache_path(self.cache_root, "transcript", &key, "json");
        if path.is_file() {
            let bytes =
                std::fs::read(&path).map_err(|error| TranscribeError::Stored(error.to_string()))?;
            return Ok(Done {
                transcript: Transcript::from_bytes(&bytes)?,
                cache_key: key,
                from_cache: true,
            });
        }
        on_progress(0.0, "loading");
        let bytes = self.models.read(self.model)?;
        let transcriber = Transcriber::from_model_bytes(
            &bytes,
            TranscriberOptions {
                use_gpu: self.use_gpu,
                dtw: Some(self.model.dtw.whisper()),
            },
        )?;
        // The bytes are no longer needed: whisper has its own copy.
        drop(bytes);
        let words = transcribe(
            &transcriber,
            &self.audio,
            speech,
            self.options,
            cancel,
            |fraction| {
                on_progress(fraction, "transcribing");
            },
        )?;
        let transcript = Transcript {
            model: self.model.id.clone(),
            language: self.options.language.clone(),
            words,
        };
        let stored = transcript.to_bytes()?;
        write_atomically(&path, |part| std::fs::write(part, &stored))
            .map_err(|error: std::io::Error| TranscribeError::Stored(error.to_string()))?;
        Ok(Done {
            transcript,
            cache_key: key,
            from_cache: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(value: i64) -> Micros {
        Micros::from_millis(value)
    }

    fn range(start: i64, end: i64) -> SourceRange {
        SourceRange::new(ms(start), ms(end))
    }

    #[test]
    fn windows_skip_long_pauses_and_stay_under_the_limit() {
        let speech = [
            range(1_000, 3_000),
            range(3_400, 5_000),
            // A long pause: a new window.
            range(9_000, 12_000),
            range(12_300, 36_500),
            range(36_700, 37_500),
        ];
        let found = windows(&speech, ms(40_000));
        assert_eq!(
            found,
            [
                // Padding of 200 ms, stopping half-way to the neighbours.
                range(800, 5_200),
                // 27.8 s: still one window.
                range(8_800, 36_600),
                // Adding this one would make 28.9 s.
                range(36_600, 37_700),
            ]
        );
        // A single stretch longer than a window is given whole.
        assert_eq!(windows(&[range(0, 60_000)], ms(60_000)), [range(0, 60_000)]);
        assert!(windows(&[], ms(10_000)).is_empty());
    }

    fn token(text: &str, start: i64, aligned: Option<i64>, probability: f32) -> Token {
        Token {
            bytes: text.as_bytes().to_vec(),
            probability,
            start: ms(start),
            end: ms(start + 100),
            aligned: aligned.map(ms),
            segment_start: false,
        }
    }

    #[test]
    fn tokens_become_words_with_their_punctuation() {
        // Aligned times fall at the end of each token's sound.
        let mut tokens = vec![
            token(" Ol", 0, Some(150), 0.9),
            token("á", 100, Some(400), 0.7),
            token(",", 200, Some(700), 0.2),
            token(" pessoal", 300, Some(1_300), 0.8),
            token(".", 400, None, 0.5),
        ];
        // "ção" split in the middle of the "ç" (two bytes in UTF-8).
        let cedilla = "ç".as_bytes();
        tokens.push(Token {
            bytes: [b" edi".as_slice(), &cedilla[..1]].concat(),
            ..token("", 1_600, Some(1_900), 0.6)
        });
        tokens.push(Token {
            bytes: [&cedilla[1..], "ão".as_bytes()].concat(),
            ..token("", 1_900, Some(2_300), 0.4)
        });
        let words = words_from_tokens(&tokens, ms(5_000));
        let texts: Vec<&str> = words.iter().map(|word| word.text.as_str()).collect();
        assert_eq!(texts, ["Olá,", "pessoal.", "edição"]);
        // The first word has no token before it: its own start.
        assert_eq!((words[0].start, words[0].end), (ms(5_000), ms(5_400)));
        // A word starts where the token before it ends, the comma included.
        assert_eq!((words[1].start, words[1].end), (ms(5_700), ms(6_300)));
        // The full stop has no aligned time, and its end comes before the
        // word it follows: times never go back.
        assert_eq!((words[2].start, words[2].end), (ms(6_300), ms(7_300)));
        // Punctuation does not count in the confidence.
        assert!((words[0].confidence - 0.8).abs() < 1e-6);
        assert!((words[2].confidence - 0.5).abs() < 1e-6);
    }

    #[test]
    fn a_segment_always_starts_a_word() {
        let tokens = vec![
            token("Hoje", 0, None, 1.0),
            Token {
                segment_start: true,
                ..token("vamos", 300, None, 1.0)
            },
        ];
        let words = words_from_tokens(&tokens, Micros::ZERO);
        assert_eq!(words.len(), 2);
        assert_eq!(words[0].start, ms(0));
        assert!(words_from_tokens(&[token(" .", 0, None, 1.0)], Micros::ZERO).is_empty());
    }

    fn heard(text: &str, start: i64, end: i64) -> HeardWord {
        HeardWord {
            text: text.into(),
            start: ms(start),
            end: ms(end),
            confidence: 1.0,
        }
    }

    fn edges(words: &[HeardWord]) -> Vec<(&str, Micros, Micros)> {
        words
            .iter()
            .map(|word| (word.text.as_str(), word.start, word.end))
            .collect()
    }

    #[test]
    fn no_word_starts_or_ends_in_a_pause() {
        // Speech 1-2.4 s and 3-3.5 s: the pause between them is 2.4-3 s.
        let speech = [range(1_000, 2_400), range(3_000, 3_500)];
        let words = place_words(
            vec![
                // 80 ms late, first of its stretch: moved to where the speech starts.
                heard("Olá", 1_080, 1_400),
                heard("pessoal", 1_500, 2_000),
                // Out of order from two windows: put back in order.
                heard("sejam", 1_450, 1_480),
                // Starts in the pause and reaches into the next speech.
                heard("tchau", 2_700, 3_350),
            ],
            &speech,
        );
        assert_eq!(
            edges(&words),
            [
                ("Olá", ms(1_000), ms(1_400)),
                ("sejam", ms(1_450), ms(1_480)),
                // The last word of a stretch ends with it, however early it seemed to.
                ("pessoal", ms(1_500), ms(2_400)),
                ("tchau", ms(3_000), ms(3_500)),
            ]
        );
    }

    #[test]
    fn a_start_well_inside_the_speech_is_kept() {
        // Something not written down opens the stretch: the word starts later.
        let words = place_words(vec![heard("bom", 1_400, 1_800)], &[range(1_000, 2_000)]);
        assert_eq!(edges(&words), [("bom", ms(1_400), ms(2_000))]);
        // An end in the pause comes back to where the speech ended.
        let words = place_words(vec![heard("dia", 1_000, 2_600)], &[range(1_000, 2_000)]);
        assert_eq!(edges(&words), [("dia", ms(1_000), ms(2_000))]);
    }

    #[test]
    fn a_word_far_from_any_speech_keeps_its_times() {
        let words = place_words(
            vec![heard("um", 500, 700), heard("dois", 5_000, 5_300)],
            &[range(4_000, 4_500)],
        );
        assert_eq!(
            edges(&words),
            [("um", ms(500), ms(700)), ("dois", ms(5_000), ms(5_300))]
        );
    }

    #[test]
    fn the_prompt_and_the_cache_key_follow_the_options() {
        let options = TranscribeOptions {
            language: "pt".into(),
            glossary: vec![" ParecerEdit ".into(), String::new(), "Insta 4K".into()],
            threads: 4,
        };
        assert_eq!(
            options.prompt(),
            format!("{HESITATIONS} ParecerEdit, Insta 4K.")
        );
        let plain = TranscribeOptions {
            glossary: Vec::new(),
            ..options.clone()
        };
        assert_eq!(plain.prompt(), HESITATIONS);
        assert_ne!(
            options.params("small-q5_1", 0),
            plain.params("small-q5_1", 0)
        );
        assert_ne!(plain.params("small-q5_1", 0), plain.params("small-q5_1", 1));
        assert_ne!(plain.params("small-q5_1", 0), plain.params("base-q5_1", 0));
        // The number of threads changes the speed, not the words.
        let threads = TranscribeOptions {
            threads: 8,
            ..plain.clone()
        };
        assert_eq!(
            threads.params("small-q5_1", 0),
            plain.params("small-q5_1", 0)
        );
    }
}
