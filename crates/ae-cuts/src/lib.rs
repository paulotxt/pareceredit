//! Smart cuts engine (docs/ESPECIFICACAO.md section 9.1).
//!
//! From where the speech and the breaths are, suggests which silences to
//! remove and which breaths to turn down. Everything it produces is a
//! suggestion; nothing here touches the media or the project file.

mod engine;
mod reprocess;

pub use engine::{
    accepted_cuts, suggest, BreathHandling, CutInput, CutParams, Intensity, CUTS_MODULE,
};
pub use reprocess::{reprocess, Replacement};
