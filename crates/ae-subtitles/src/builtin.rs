//! The templates and fonts that ship with the app.

use crate::Template;

/// The templates of v1 and the three of Sprint 10 (ADR 0022, items 20 to
/// 22), as JSON, in the order the gallery shows them.
const TEMPLATES: [&str; 9] = [
    include_str!("../templates/minimalista.json"),
    include_str!("../templates/podcast.json"),
    include_str!("../templates/social-media.json"),
    include_str!("../templates/highlight.json"),
    include_str!("../templates/cinematografico.json"),
    include_str!("../templates/institucional.json"),
    include_str!("../templates/documentario.json"),
    include_str!("../templates/kinetic.json"),
    include_str!("../templates/dinamico.json"),
];

/// The built-in templates. Each is checked by a test, so none is dropped.
pub fn builtin_templates() -> Vec<Template> {
    TEMPLATES
        .iter()
        .filter_map(|json| Template::from_json(json).ok())
        .collect()
}

/// The built-in template with `id`.
pub fn builtin_template(id: &str) -> Option<Template> {
    builtin_templates()
        .into_iter()
        .find(|template| template.id == id)
}

/// File names of the fonts the built-in templates use, under `assets/fonts`
/// (OFL-1.1, from google/fonts; checksums in `assets/fonts/SHA256SUMS`).
pub const BUILTIN_FONT_FILES: [&str; 6] = [
    "Poppins-Regular.ttf",
    "Poppins-SemiBold.ttf",
    "Poppins-Bold.ttf",
    "Poppins-ExtraBold.ttf",
    "Anton-Regular.ttf",
    "DMSerifDisplay-Regular.ttf",
];

/// The bytes of the built-in fonts, for native rendering (export). The
/// WebAssembly build does not embed them: the preview loads them itself.
#[cfg(not(target_arch = "wasm32"))]
pub fn builtin_fonts() -> Vec<Vec<u8>> {
    [
        &include_bytes!("../../../assets/fonts/Poppins-Regular.ttf")[..],
        &include_bytes!("../../../assets/fonts/Poppins-SemiBold.ttf")[..],
        &include_bytes!("../../../assets/fonts/Poppins-Bold.ttf")[..],
        &include_bytes!("../../../assets/fonts/Poppins-ExtraBold.ttf")[..],
        &include_bytes!("../../../assets/fonts/Anton-Regular.ttf")[..],
        &include_bytes!("../../../assets/fonts/DMSerifDisplay-Regular.ttf")[..],
    ]
    .iter()
    .map(|bytes| bytes.to_vec())
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_builtin_template_is_valid_and_unique() {
        for json in TEMPLATES {
            Template::from_json(json).unwrap();
        }
        let ids: Vec<_> = builtin_templates().into_iter().map(|t| t.id).collect();
        assert_eq!(
            ids,
            [
                "minimalista",
                "podcast",
                "social-media",
                "highlight",
                "cinematografico",
                "institucional",
                "documentario",
                "kinetic",
                "dinamico"
            ]
        );
    }

    #[test]
    fn the_engine_knows_every_family_the_templates_use() {
        let engine = crate::Engine::new(builtin_fonts());
        for template in builtin_templates() {
            assert!(
                engine.has_family(&template.style.font_family),
                "{} uses {}",
                template.id,
                template.style.font_family
            );
        }
        assert!(!engine.has_family("Comic Sans MS"));
    }
}
