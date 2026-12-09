//! Subtitle engine (native and wasm), templates and segmentation.
//!
//! The same code renders subtitles for the export (native) and for the
//! preview (WebAssembly), so both show the same pixels
//! (docs/adr/0005-motor-de-legendas.md).

pub mod demo;
mod engine;
#[cfg(target_arch = "wasm32")]
mod wasm;

pub use engine::{Block, Canvas, Engine, Rgba};
