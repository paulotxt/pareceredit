//! Subtitle templates: a versioned JSON description of how blocks look, move
//! and are cut into blocks (docs/ESPECIFICACAO.md section 9.4).
//!
//! Sizes are relative so one template fits every resolution: font sizes are
//! fractions of the frame height, outlines, shadows and paddings fractions of
//! the font size, and positions fractions of the frame.

use serde::{de, Deserialize, Deserializer, Serialize, Serializer};

use crate::Rgba;

/// Version of the template format. A template with another version is
/// refused instead of being read with the wrong meaning.
pub const TEMPLATE_VERSION: u32 = 1;

/// Margin of the title-safe area on each side, as a fraction of the frame.
/// Blocks are always kept inside it.
pub const SAFE_MARGIN: f32 = 0.05;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Template {
    pub version: u32,
    /// Stable identifier, also the file name of a built-in template.
    pub id: String,
    /// Name shown to the user.
    pub name: String,
    pub style: Style,
    pub animation: Animation,
    pub segmentation: Segmentation,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Style {
    pub font_family: String,
    /// CSS-style weight: 400 regular, 700 bold.
    pub font_weight: u16,
    /// Font size as a fraction of the frame height.
    pub font_size: f32,
    pub color: Rgba,
    #[serde(default)]
    pub uppercase: bool,
    #[serde(default)]
    pub outline: Option<Outline>,
    #[serde(default)]
    pub shadow: Option<Shadow>,
    #[serde(default)]
    pub background: Option<Background>,
    pub position: Position,
    #[serde(default)]
    pub highlight: Option<Highlight>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Outline {
    pub color: Rgba,
    /// Width as a fraction of the font size.
    pub width: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Shadow {
    pub color: Rgba,
    /// Offsets as fractions of the font size; positive goes right and down.
    pub offset_x: f32,
    pub offset_y: f32,
    /// Blur radius as a fraction of the font size.
    #[serde(default)]
    pub blur: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundShape {
    /// A rectangle behind each line.
    Box,
    /// A rectangle with fully rounded ends behind each line.
    Pill,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Background {
    pub shape: BackgroundShape,
    pub color: Rgba,
    /// Space around the text, as a fraction of the font size.
    pub padding: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Position {
    pub align: Align,
    /// Where the bottom edge of the block sits, as a fraction of the frame
    /// height from the top. Clamped to the safe area.
    pub bottom: f32,
    /// Widest a line may be, as a fraction of the frame width. Clamped to
    /// the safe area.
    pub max_width: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HighlightKind {
    /// The word being spoken takes `color`.
    Color,
    /// The word being spoken is drawn larger, in `color`.
    Scale,
    /// A pill of `color` behind the word being spoken.
    Background,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Highlight {
    pub kind: HighlightKind,
    pub color: Rgba,
    /// Size of the word being spoken relative to the others (`Scale` only).
    #[serde(default = "one")]
    pub scale: f32,
    /// Colour of the word being spoken over its pill (`Background` only);
    /// the block's colour when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_color: Option<Rgba>,
}

fn one() -> f32 {
    1.0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    None,
    Fade,
    /// Grows from smaller than its size, slightly past it, then settles.
    Pop,
    /// Moves up into place (and down on the way out).
    Slide,
    /// Letters appear one after the other (entry only).
    Typewriter,
    /// Each word appears when it starts being spoken (entry only).
    WordByWord,
    /// Each word appears with its own pop when it starts being spoken
    /// (entry only; ADR 0022, item 21).
    WordPop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct Animation {
    pub enter: Effect,
    pub exit: Effect,
    /// Length of the entry and of the exit, in milliseconds.
    pub duration_ms: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "mode", deny_unknown_fields)]
pub enum Segmentation {
    /// Classic subtitles: lines of a few dozen characters, up to two lines.
    Traditional {
        max_chars_per_line: u32,
        max_lines: u32,
        /// Reading speed the block must allow, in characters per second.
        max_chars_per_second: f32,
        min_duration_ms: u32,
        max_duration_ms: u32,
    },
    /// Social video captions: a few words at a time, on one line.
    Dynamic {
        max_words: u32,
        max_chars_per_line: u32,
        min_duration_ms: u32,
        max_duration_ms: u32,
    },
}

impl Style {
    /// Checks the ranges the renderer supposes. A block style goes through
    /// here too.
    pub fn validate(&self) -> Result<(), TemplateError> {
        let invalid = |what: &str| Err(TemplateError::Invalid(what.to_owned()));
        let style = self;
        if style.font_family.trim().is_empty() {
            return invalid("font_family must not be empty");
        }
        if !(100..=900).contains(&style.font_weight) {
            return invalid("font_weight must be between 100 and 900");
        }
        if !(0.01..=0.25).contains(&style.font_size) {
            return invalid("font_size must be between 0.01 and 0.25 of the frame height");
        }
        if !(0.0..=1.0).contains(&style.position.bottom)
            || !(0.1..=1.0).contains(&style.position.max_width)
        {
            return invalid("position.bottom must be in 0..1 and max_width in 0.1..1");
        }
        if style
            .outline
            .is_some_and(|o| !(0.0..=0.3).contains(&o.width))
        {
            return invalid("outline.width must be between 0 and 0.3 of the font size");
        }
        if style.shadow.is_some_and(|s| {
            !(0.0..=0.5).contains(&s.blur) || s.offset_x.abs() > 0.5 || s.offset_y.abs() > 0.5
        }) {
            return invalid("shadow offsets and blur must be within 0.5 of the font size");
        }
        if style
            .background
            .is_some_and(|b| !(0.0..=1.0).contains(&b.padding))
        {
            return invalid("background.padding must be between 0 and 1 of the font size");
        }
        if style
            .highlight
            .is_some_and(|h| !(1.0..=2.0).contains(&h.scale))
        {
            return invalid("highlight.scale must be between 1 and 2");
        }
        Ok(())
    }
}

impl Segmentation {
    /// The shortest time a block stays on screen, in microseconds.
    pub fn min_duration_us(&self) -> i64 {
        let (Self::Traditional {
            min_duration_ms, ..
        }
        | Self::Dynamic {
            min_duration_ms, ..
        }) = self;
        i64::from(*min_duration_ms) * 1000
    }
}

/// Why a template cannot be used.
#[derive(Debug, thiserror::Error)]
pub enum TemplateError {
    #[error("the template is not valid JSON for this version: {0}")]
    Json(#[from] serde_json::Error),
    #[error("template version {found} is not supported (expected {TEMPLATE_VERSION})")]
    Version { found: u32 },
    #[error("invalid template: {0}")]
    Invalid(String),
}

impl Template {
    /// Reads and checks a template.
    pub fn from_json(json: &str) -> Result<Self, TemplateError> {
        let template: Template = serde_json::from_str(json)?;
        template.validate()?;
        Ok(template)
    }

    pub fn to_json(&self) -> String {
        // A template only holds strings, numbers and enums: serializing it
        // cannot fail.
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// Checks the ranges that the renderer and the segmenter rely on.
    pub fn validate(&self) -> Result<(), TemplateError> {
        if self.version != TEMPLATE_VERSION {
            return Err(TemplateError::Version {
                found: self.version,
            });
        }
        let invalid = |what: &str| Err(TemplateError::Invalid(what.to_owned()));
        if self.id.trim().is_empty() || self.name.trim().is_empty() {
            return invalid("id and name must not be empty");
        }
        self.style.validate()?;
        if self.animation.duration_ms > 2000 {
            return invalid("animation.duration_ms must be at most 2000");
        }
        if matches!(
            self.animation.exit,
            Effect::Typewriter | Effect::WordByWord | Effect::WordPop
        ) {
            return invalid("typewriter, word_by_word and word_pop are entry effects only");
        }
        let (min, max) = match self.segmentation {
            Segmentation::Traditional {
                max_chars_per_line,
                max_lines,
                max_chars_per_second,
                min_duration_ms,
                max_duration_ms,
            } => {
                if !(10..=80).contains(&max_chars_per_line)
                    || !(1..=3).contains(&max_lines)
                    || !(5.0..=40.0).contains(&max_chars_per_second)
                {
                    return invalid("traditional segmentation limits are out of range");
                }
                (min_duration_ms, max_duration_ms)
            }
            Segmentation::Dynamic {
                max_words,
                max_chars_per_line,
                min_duration_ms,
                max_duration_ms,
            } => {
                if !(1..=8).contains(&max_words) || !(5..=80).contains(&max_chars_per_line) {
                    return invalid("dynamic segmentation limits are out of range");
                }
                (min_duration_ms, max_duration_ms)
            }
        };
        if min == 0 || max < min || max > 15_000 {
            return invalid("durations must satisfy 0 < min <= max <= 15000 ms");
        }
        Ok(())
    }
}

impl Serialize for Rgba {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let Rgba(r, g, b, a) = *self;
        serializer.serialize_str(&format!("#{r:02X}{g:02X}{b:02X}{a:02X}"))
    }
}

impl<'de> Deserialize<'de> for Rgba {
    /// `#RRGGBB` (opaque) or `#RRGGBBAA`.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        parse_hex(&text).ok_or_else(|| {
            de::Error::custom(format!("`{text}` is not a colour (#RRGGBB or #RRGGBBAA)"))
        })
    }
}

fn parse_hex(text: &str) -> Option<Rgba> {
    let hex = text.strip_prefix('#')?;
    if !matches!(hex.len(), 6 | 8) || !hex.is_ascii() {
        return None;
    }
    let byte = |index: usize| u8::from_str_radix(hex.get(index..index + 2)?, 16).ok();
    let alpha = if hex.len() == 8 { byte(6)? } else { 255 };
    Some(Rgba(byte(0)?, byte(2)?, byte(4)?, alpha))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_read_both_forms_and_write_with_alpha() {
        assert_eq!(parse_hex("#ADADFB"), Some(Rgba(0xAD, 0xAD, 0xFB, 255)));
        assert_eq!(parse_hex("#00000080"), Some(Rgba(0, 0, 0, 0x80)));
        assert_eq!(parse_hex("ADADFB"), None);
        assert_eq!(parse_hex("#ADADF"), None);
        assert_eq!(parse_hex("#GGGGGG"), None);
        let json = serde_json::to_string(&Rgba(1, 2, 3, 4)).unwrap();
        assert_eq!(json, "\"#01020304\"");
    }
}
