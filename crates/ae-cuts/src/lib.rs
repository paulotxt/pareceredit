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

pub use engine::{
    accepted_cuts, suggest, BreathHandling, CutInput, CutParams, Intensity, CUTS_MODULE,
};
pub use project::{
    accept_all, adjust_range, detected, edits, set_state, subject, suggest_cuts, CutsError,
};
pub use reprocess::{reprocess, Replacement};
