//! What a font file says about itself: its families and its licence.

use serde::{Deserialize, Serialize};

/// What the font's maker allows when the font is embedded in a document
/// (the `fsType` field of its OS/2 table). Burning text into a video is
/// closest to embedding it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Embedding {
    /// No restriction stated.
    Installable,
    Editable,
    PreviewAndPrint,
    /// The maker forbids embedding without permission.
    Restricted,
    /// The file has no OS/2 table.
    Unknown,
}

/// One face of a font file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FontFace {
    pub family: String,
    pub weight: u16,
    pub italic: bool,
    pub embedding: Embedding,
    /// The licence description (name 13), if the file has one.
    pub license: Option<String>,
    /// The licence address (name 14), if the file has one.
    pub license_url: Option<String>,
    /// The copyright notice (name 0), if the file has one.
    pub copyright: Option<String>,
}

#[derive(Debug, thiserror::Error)]
#[error("the file is not a TrueType or OpenType font: {0}")]
pub struct FontError(String);

fn name(face: &ttf_parser::Face<'_>, id: u16) -> Option<String> {
    let names = face.names();
    let mut fallback = None;
    for index in 0..names.len() {
        let Some(entry) = names.get(index) else {
            continue;
        };
        if entry.name_id != id {
            continue;
        }
        if let Some(text) = entry.to_string() {
            let text = text.trim().to_owned();
            if text.is_empty() {
                continue;
            }
            // English (United States) first, as font tools do.
            if entry.language_id == 0x0409 {
                return Some(text);
            }
            fallback.get_or_insert(text);
        }
    }
    fallback
}

/// The faces of `bytes` (one, or several for a collection).
pub fn font_faces(bytes: &[u8]) -> Result<Vec<FontFace>, FontError> {
    let count = ttf_parser::fonts_in_collection(bytes).unwrap_or(1);
    let mut faces = Vec::new();
    for index in 0..count {
        let face =
            ttf_parser::Face::parse(bytes, index).map_err(|error| FontError(error.to_string()))?;
        // Typographic family (16) when present, else the family (1).
        let Some(family) = name(&face, 16).or_else(|| name(&face, 1)) else {
            return Err(FontError("it has no family name".into()));
        };
        let embedding = match face.permissions() {
            Some(ttf_parser::Permissions::Installable) => Embedding::Installable,
            Some(ttf_parser::Permissions::Editable) => Embedding::Editable,
            Some(ttf_parser::Permissions::PreviewAndPrint) => Embedding::PreviewAndPrint,
            Some(ttf_parser::Permissions::Restricted) => Embedding::Restricted,
            None => Embedding::Unknown,
        };
        faces.push(FontFace {
            family,
            weight: face.weight().to_number(),
            italic: face.is_italic(),
            embedding,
            license: name(&face, 13),
            license_url: name(&face, 14),
            copyright: name(&face, 0),
        });
    }
    if faces.is_empty() {
        return Err(FontError("it has no faces".into()));
    }
    Ok(faces)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn the_builtin_fonts_say_they_are_ofl_and_installable() {
        let fonts = crate::builtin_fonts();
        let families: Vec<String> = fonts
            .iter()
            .map(|bytes| font_faces(bytes).unwrap().remove(0).family)
            .collect();
        assert_eq!(
            families,
            [
                "Poppins",
                "Poppins",
                "Poppins",
                "Poppins",
                "Anton",
                "DM Serif Display"
            ]
        );
        let anton = font_faces(&fonts[4]).unwrap().remove(0);
        assert_eq!(anton.embedding, Embedding::Installable);
        assert!(anton.license.unwrap().contains("Open Font License"));
        assert_eq!(font_faces(&fonts[3]).unwrap()[0].weight, 800);
    }

    #[test]
    fn something_else_is_refused() {
        assert!(font_faces(b"not a font at all").is_err());
        assert!(font_faces(&[]).is_err());
    }
}
