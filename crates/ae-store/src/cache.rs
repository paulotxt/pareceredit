//! Content-addressed cache for derived files: proxies, thumbnails, analyses
//! (docs/ESPECIFICACAO.md section 5).

use std::path::{Path, PathBuf};

/// Key of a derived file: BLAKE3 of the source fingerprint, the kind of
/// result, the version of the algorithm and its parameters.
///
/// Bumping `algo_version` therefore invalidates only what that algorithm
/// produced. Each field is hashed with its length, so no two different
/// inputs can produce the same byte stream.
pub fn cache_key(fast_hash: &str, kind: &str, algo_version: u32, params: &str) -> String {
    let mut hasher = blake3::Hasher::new();
    for field in [fast_hash, kind, params] {
        hasher.update(&(field.len() as u64).to_le_bytes());
        hasher.update(field.as_bytes());
    }
    hasher.update(&algo_version.to_le_bytes());
    hasher.finalize().to_hex().to_string()
}

/// Where the file for `key` lives under the cache `root`. Files are spread
/// over 256 folders so no folder grows huge.
pub fn cache_path(root: &Path, kind: &str, key: &str, extension: &str) -> PathBuf {
    let shard = key.get(..2).unwrap_or("00");
    root.join(kind)
        .join(shard)
        .join(format!("{key}.{extension}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_input_changes_the_key() {
        let base = cache_key("hash", "proxy", 1, "h=720");
        assert_eq!(base, cache_key("hash", "proxy", 1, "h=720"));
        assert_ne!(base, cache_key("hash2", "proxy", 1, "h=720"));
        assert_ne!(base, cache_key("hash", "thumbs", 1, "h=720"));
        assert_ne!(base, cache_key("hash", "proxy", 2, "h=720"));
        assert_ne!(base, cache_key("hash", "proxy", 1, "h=540"));
        // Field boundaries are part of the key.
        assert_ne!(cache_key("ab", "c", 1, ""), cache_key("a", "bc", 1, ""));
    }

    #[test]
    fn paths_are_sharded_by_key() {
        let path = cache_path(Path::new("C:/cache"), "proxy", "abcdef", "mp4");
        assert_eq!(path, Path::new("C:/cache/proxy/ab/abcdef.mp4"));
    }
}
