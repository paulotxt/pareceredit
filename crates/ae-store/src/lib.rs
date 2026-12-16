//! SQLite persistence, migrations and the content-addressed cache.

mod cache;
mod edits;
mod fast_hash;
mod project;
mod relink;
mod words;

pub use cache::{
    cache_key, cache_path, clear as clear_cache, prune as prune_cache, touch as touch_cached,
    usage as cache_usage, CacheUsage, DEFAULT_CACHE_LIMIT,
};
pub use edits::{Applied, Change, CommandInfo, HistoryEntry, UndoState};
pub use fast_hash::fast_hash;
pub use project::{NewAsset, ProjectStore, StoreError, BACKUPS_KEPT, SCHEMA_VERSION};
pub use relink::{find_moved, MovedSearch, Relinked};
pub use words::{number_words, TranscriptInfo, TranscriptRecord};
