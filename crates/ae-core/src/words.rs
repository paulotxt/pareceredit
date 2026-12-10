//! The words of a transcript (docs/ESPECIFICACAO.md sections 4 and 9.2).
//!
//! The words of a media file come from a transcription, in the time of the
//! original. They live in the project, where the user corrects their text;
//! a cut made by deleting words is an operation anchored to them.

use serde::{Deserialize, Serialize};

use crate::ops::SourceRange;
use crate::project::AssetId;
use crate::time::Micros;

/// Identifier of a word inside one project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WordId(pub i64);

/// One word of a transcript.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Word {
    /// Zero until the project stores the word.
    pub id: WordId,
    pub asset_id: AssetId,
    /// The text as it is now: the transcription, or the user's correction.
    pub text: String,
    /// The text as the model heard it.
    pub heard: String,
    pub start: Micros,
    pub end: Micros,
    /// How sure the model was, 0 to 1. A word the user confirmed or
    /// corrected is certain.
    pub confidence: f32,
    pub speaker: Option<u8>,
    /// A hesitation or a filler word, as the detector judged it.
    pub is_filler: bool,
}

impl Word {
    pub fn range(&self) -> SourceRange {
        SourceRange::new(self.start, self.end)
    }

    /// The text without punctuation and in lower case, to compare words.
    pub fn normalized(&self) -> String {
        normalize(&self.text)
    }
}

/// `text` without the punctuation around it and in lower case:
/// `"Câmera."` gives `"câmera"`. Hyphens and apostrophes inside a word stay.
pub fn normalize(text: &str) -> String {
    text.trim_matches(|character: char| !character.is_alphanumeric())
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_compared_without_case_and_punctuation() {
        assert_eq!(normalize("Câmera."), "câmera");
        assert_eq!(normalize("¿Bem-vindos?!"), "bem-vindos");
        assert_eq!(normalize("d'água,"), "d'água");
        assert_eq!(normalize("..."), "");
        assert_eq!(normalize("É"), "é");
    }
}
