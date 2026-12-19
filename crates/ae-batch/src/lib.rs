//! Recipes and the batch (docs/ESPECIFICACAO.md section 9.6): the whole edit
//! of a file, from the analyses to the validated export, without
//! interaction. The CLI and the desktop app run the same code.

mod batch;
mod interchange;
mod pipeline;
mod recipe;
mod sequence;

pub use batch::{describe, run_batch, BatchReport, FileReport, FileStatus};
pub use interchange::{interchange, sequence_interchange};
pub use pipeline::{
    analyse, export_asset, export_caption_video_of, export_edits, find_voice, process_asset,
    read_edits, transcribe_asset, AssetEdits, BatchError, Environment, Exported, Failure,
    Processed, Steps,
};
pub use recipe::{Listed, Recipe, RecipeError, RecipeStore, RECIPE_VERSION};
pub use sequence::{
    clip_edits, export_sequence, export_sequence_edits, export_sequence_edits_with,
    read_sequence_edits, sequence_format, sequence_preview, set_sequence_format, ClipPreview,
    SequenceEdits, SequenceExported, SequenceFormat, SequencePreview, SliceRule,
    DEFAULT_TARGET_LUFS, FORMAT_KEY,
};
