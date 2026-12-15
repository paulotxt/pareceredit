//! Brand kits (ADR 0022, items 14 to 19): what a client's videos share,
//! kept apart from any project, and applied to a video in one undoable
//! command.

pub mod apply;
pub mod kit;

pub use apply::{apply_kit, brand_of, check_brand, glossary_with, remove_kit, BrandParams};
pub use kit::{BrandKit, Colours, KitFile, KitTemplate, Kits, Logo, KIT_VERSION, MAX_GLOSSARY};

#[derive(Debug, thiserror::Error)]
pub enum BrandError {
    #[error(transparent)]
    Store(#[from] ae_store::StoreError),
    #[error(transparent)]
    Captions(#[from] ae_captions::CaptionsError),
    #[error(transparent)]
    Tracks(#[from] ae_tracks::TracksError),
    #[error("i/o error on {path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
    #[error("the brand kit \"{0}\" no longer exists: apply another kit or take it off the video")]
    KitMissing(String),
    #[error("the file {file} of the brand kit \"{kit}\" is missing: import it into the kit again")]
    MissingFile { kit: String, file: String },
    #[error("the brand kit \"{kit}\" cannot be read: {reason}")]
    Corrupt { kit: String, reason: String },
    #[error("the brand kit is not valid: {0}")]
    Invalid(String),
    #[error("there is no built-in subtitle template \"{0}\"")]
    UnknownTemplate(String),
}
