//! Sound effects (v2): the procedural library, its loudness, and the rules
//! that place effects on an edit (docs/ESPECIFICACAO.md §10, ADR 0017).

pub mod bus;
pub mod catalog;
pub mod dsp;
pub mod generate;
pub mod import;
pub mod library;
pub mod loudness;
pub mod place;
pub mod project;
pub mod suggest;

pub use catalog::{Catalog, CatalogEntry, CatalogError};
pub use generate::{render, Category, Stereo, MIN_SECONDS};
pub use import::{
    import_sound, imported, ImportError, ImportedSound, MAX_IMPORT_SECONDS, USER_PREFIX,
};
pub use library::{
    builtin_dir, ensure_builtin, sound_id, BuiltinSound, LibraryError, GENERATOR_VERSION,
    MAX_TRUE_PEAK_DBTP, TARGET_LUFS, VARIANTS,
};
pub use place::{place, Fixed, Intensity, Placement, Sound, Trigger, TriggerKind};
