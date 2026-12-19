//! What lives on the edited timeline of a media file (v2): music, its
//! ducking under the speech, and the video overlays, B-roll and logo
//! (docs/ESPECIFICACAO.md §10, ADR 0019).
//!
//! These operations are anchored on the timeline: their range is in output
//! time, so they stay in place when the cuts change (ADR 0019, item 2).

pub mod beats;
mod common;
pub mod ducking;
pub mod mix;
pub mod music;
pub mod overlay;
pub mod reference;
pub mod sequence_overlay;

pub use common::{sequence_operations, Track, TracksError};
pub use reference::{check, probe_file, AddedFile, FileRef};
