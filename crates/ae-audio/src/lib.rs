//! Voice audio chain, DeepFilterNet, presets and ducking.

pub mod chain;
pub mod commands;
pub mod denoise;
pub mod loudness;
pub mod prepare;

pub use chain::{AudioPreset, VoiceChain};
pub use commands::{chain_of, disable, set_chain, ChainError};
pub use prepare::{prepare_voice, PrepareError, PrepareRequest};
