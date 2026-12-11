//! Smart cuts engine (docs/ESPECIFICACAO.md section 9.1).
//!
//! From where the speech and the breaths are, suggests which silences to
//! remove and which breaths to turn down. Everything it produces is a
//! suggestion. The engine itself (`suggest`, `reprocess`) is pure; the
//! functions that read the cached analyses and write to the project file
//! are the thin layer the desktop app and the CLI share.

mod engine;
mod project;
mod reprocess;
mod speech;
mod text;

pub use engine::{
    accepted_cuts, suggest, BreathHandling, CutInput, CutParams, Intensity, CUTS_MODULE,
};
pub use project::{
    accept_all, adjust_range, cut_range, detected, edits, set_state, subject, suggest_cuts,
    CutsError, RANGE_REASON,
};
pub use reprocess::{reprocess, Replacement};
pub use speech::{
    filler_operations, find_fillers, find_takes, take_operations, Filler, FillerKind, Take,
    FILLERS_MODULE, TAKES_MODULE,
};
pub use text::{
    adopt_transcript, correct_word, delete_words, remaining_text, removed_words, replace_text,
    restore_words, suggest_speech_cuts, words_from,
};
