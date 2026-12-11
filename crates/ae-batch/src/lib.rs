//! Recipes and the batch (docs/ESPECIFICACAO.md section 9.6): the whole edit
//! of a file, from the analyses to the validated export, without
//! interaction. The CLI and the desktop app run the same code.

mod batch;
mod pipeline;
mod recipe;

pub use batch::{describe, run_batch, BatchReport, FileReport, FileStatus};
pub use pipeline::{
    analyse, export_asset, export_edits, find_voice, process_asset, read_edits, transcribe_asset,
    AssetEdits, BatchError, Environment, Exported, Failure, Processed, Steps,
};
pub use recipe::{Listed, Recipe, RecipeError, RecipeStore, RECIPE_VERSION};
