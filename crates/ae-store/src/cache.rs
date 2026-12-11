//! Content-addressed cache for derived files: proxies, thumbnails, analyses
//! (docs/ESPECIFICACAO.md section 5).

use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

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

/// Default size limit of the cache (docs/ESPECIFICACAO.md section 5).
pub const DEFAULT_CACHE_LIMIT: u64 = 20 * 1024 * 1024 * 1024;

/// Files and bytes of a cache folder, or of what was taken out of it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CacheUsage {
    pub files: u64,
    pub bytes: u64,
}

struct Entry {
    path: PathBuf,
    bytes: u64,
    last_used: SystemTime,
}

/// Every file under `root`. A missing folder is an empty cache.
fn entries(root: &Path) -> io::Result<Vec<Entry>> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let listing = match std::fs::read_dir(&dir) {
            Ok(listing) => listing,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        for entry in listing {
            let entry = entry?;
            let metadata = entry.metadata()?;
            if metadata.is_dir() {
                pending.push(entry.path());
            } else {
                // Windows often leaves the access time alone, so a file in
                // use is also touched (`touch`), which moves its modification.
                let modified = metadata.modified()?;
                let accessed = metadata.accessed().unwrap_or(modified);
                found.push(Entry {
                    path: entry.path(),
                    bytes: metadata.len(),
                    last_used: modified.max(accessed),
                });
            }
        }
    }
    Ok(found)
}

pub fn usage(root: &Path) -> io::Result<CacheUsage> {
    Ok(entries(root)?
        .iter()
        .fold(CacheUsage::default(), |total, entry| CacheUsage {
            files: total.files + 1,
            bytes: total.bytes + entry.bytes,
        }))
}

/// Marks a cached file as just used, for the least-recently-used cleanup.
pub fn touch(path: &Path) -> io::Result<()> {
    std::fs::File::options()
        .write(true)
        .open(path)?
        .set_modified(SystemTime::now())
}

/// Removes the least recently used files until the cache holds at most
/// `limit` bytes. Only call it with no task running: a task may be using
/// any file here. Everything in the cache can be made again.
pub fn prune(root: &Path, limit: u64) -> io::Result<CacheUsage> {
    let mut all = entries(root)?;
    let mut bytes: u64 = all.iter().map(|entry| entry.bytes).sum();
    all.sort_by_key(|entry| entry.last_used);
    let mut removed = CacheUsage::default();
    for entry in all {
        if bytes <= limit {
            break;
        }
        std::fs::remove_file(&entry.path)?;
        bytes -= entry.bytes;
        removed.files += 1;
        removed.bytes += entry.bytes;
    }
    Ok(removed)
}

/// Empties the cache ("Limpar cache"). Same condition as `prune`.
pub fn clear(root: &Path) -> io::Result<CacheUsage> {
    prune(root, 0)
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
    fn pruning_removes_the_least_recently_used_first() {
        let root = std::env::temp_dir().join(format!("pareceredit-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let old = cache_path(&root, "proxy", "aa01", "mp4");
        let used = cache_path(&root, "análise", "bb02", "bin");
        let new = cache_path(&root, "proxy", "cc03", "mp4");
        for path in [&old, &used, &new] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, [0u8; 1000]).unwrap();
        }
        let hour_ago = SystemTime::now() - std::time::Duration::from_secs(3600);
        for path in [&old, &used, &new] {
            let file = std::fs::File::options().write(true).open(path).unwrap();
            file.set_times(
                std::fs::FileTimes::new()
                    .set_accessed(hour_ago)
                    .set_modified(hour_ago),
            )
            .unwrap();
        }
        let two_hours_ago = hour_ago - std::time::Duration::from_secs(3600);
        let file = std::fs::File::options().write(true).open(&old).unwrap();
        file.set_times(
            std::fs::FileTimes::new()
                .set_accessed(two_hours_ago)
                .set_modified(two_hours_ago),
        )
        .unwrap();
        drop(file);
        touch(&used).unwrap();

        assert_eq!(
            usage(&root).unwrap(),
            CacheUsage {
                files: 3,
                bytes: 3000
            }
        );
        let removed = prune(&root, 1500).unwrap();
        assert_eq!(
            removed,
            CacheUsage {
                files: 2,
                bytes: 2000
            }
        );
        assert!(used.is_file(), "the file just used stays");
        assert!(!old.exists() && !new.exists());
        assert_eq!(
            clear(&root).unwrap(),
            CacheUsage {
                files: 1,
                bytes: 1000
            }
        );
        assert_eq!(usage(&root).unwrap(), CacheUsage::default());
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(usage(&root).unwrap(), CacheUsage::default());
    }

    #[test]
    fn paths_are_sharded_by_key() {
        let path = cache_path(Path::new("C:/cache"), "proxy", "abcdef", "mp4");
        assert_eq!(path, Path::new("C:/cache/proxy/ab/abcdef.mp4"));
    }
}
