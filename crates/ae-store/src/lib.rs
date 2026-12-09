//! SQLite persistence, migrations and the content-addressed cache.

mod fast_hash;
mod project;

pub use fast_hash::fast_hash;
pub use project::{NewAsset, ProjectStore, StoreError, BACKUPS_KEPT};
