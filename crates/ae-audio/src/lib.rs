//! Voice audio chain, DeepFilterNet, presets and ducking.

pub mod chain;
pub mod commands;
pub mod denoise;
pub mod external;
pub mod loudness;
pub mod prepare;
pub mod preview;
pub mod sync;

pub use chain::{AudioPreset, VoiceChain};
pub use commands::{chain_of, disable, set_chain, ChainError};
pub use external::{external_of, remove_external, set_external, ExternalError, ExternalSound};
pub use prepare::{prepare_voice, PrepareError, PrepareRequest};
pub use preview::{cached_preview, render_preview, PreviewRequest, VoicePreview};
pub use sync::{correlate, find_offset, SyncError, SyncRequest, SyncResult};
