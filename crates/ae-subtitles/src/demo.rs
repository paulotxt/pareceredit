//! The fixed block used by the native-versus-wasm comparison.

use crate::{Block, Canvas, Rgba};

/// Family name of the font the comparison is rendered with.
pub const FONT_FAMILY: &str = "Poppins";

/// Accents, a cedilla and a hyphen, wrapping to two lines at 1080p.
pub const WORDS: [&str; 8] = [
    "Olá,",
    "pessoal,",
    "sejam",
    "bem-vindos",
    "à",
    "edição",
    "de",
    "vídeo!",
];

/// The demo block positioned for `canvas`: 80% of the width, near the bottom.
pub fn block(canvas: &Canvas, active_word: Option<usize>) -> Block<'static> {
    let (width, height) = (canvas.width() as f32, canvas.height() as f32);
    Block {
        words: &WORDS,
        active_word,
        font_family: FONT_FAMILY,
        font_size: height / 15.0,
        color: Rgba(255, 255, 255, 255),
        active_color: Rgba(0xAD, 0xAD, 0xFB, 255),
        left: width * 0.1,
        bottom: height * 0.88,
        width: width * 0.8,
    }
}
