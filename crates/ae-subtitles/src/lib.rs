//! Subtitle engine (native and wasm), templates and segmentation.
//!
//! The same code renders subtitles for the export (native) and for the
//! preview (WebAssembly), so both show the same pixels
//! (docs/adr/0005-motor-de-legendas.md).

mod animate;
mod builtin;
mod caption;
pub mod demo;
mod draw;
mod engine;
pub mod fonts;
pub mod formats;
mod raster;
pub mod segment;
pub mod template;
#[cfg(target_arch = "wasm32")]
mod wasm;

#[cfg(not(target_arch = "wasm32"))]
pub use builtin::builtin_fonts;
pub use builtin::{builtin_template, builtin_templates, BUILTIN_FONT_FILES};
pub use caption::{Caption, CaptionWord, Scene};
pub use draw::{FrameKey, Rect};
pub use engine::{Block, Canvas, Engine, Rgba};
pub use template::{Template, TemplateError, TEMPLATE_VERSION};
