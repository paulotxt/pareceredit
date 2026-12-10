use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

const MIB: u64 = 1024 * 1024;
const EDGE: u64 = 4 * MIB;
const SAMPLE: u64 = MIB;
/// Files up to this size are hashed whole: the regions below would overlap.
const WHOLE_FILE_LIMIT: u64 = 2 * EDGE + 3 * SAMPLE;

fn feed(hasher: &mut blake3::Hasher, file: &mut File, start: u64, len: u64) -> io::Result<()> {
    file.seek(SeekFrom::Start(start))?;
    let copied = io::copy(&mut file.take(len), hasher)?;
    if copied == len {
        Ok(())
    } else {
        // The file shrank while it was being read.
        Err(io::ErrorKind::UnexpectedEof.into())
    }
}

/// Fingerprint of a file's content that costs at most 11 MiB of reading:
/// BLAKE3 of the size, the first 4 MiB, the last 4 MiB and three 1 MiB
/// samples from the middle (docs/ESPECIFICACAO.md section 5).
///
/// It identifies a media file for cache keys and for finding it again after
/// it was moved or renamed. It is not a proof that two files are identical.
pub fn fast_hash(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    let mut hasher = blake3::Hasher::new();
    hasher.update(&len.to_le_bytes());
    if len <= WHOLE_FILE_LIMIT {
        feed(&mut hasher, &mut file, 0, len)?;
    } else {
        feed(&mut hasher, &mut file, 0, EDGE)?;
        for quarter in 1..=3 {
            feed(&mut hasher, &mut file, len / 4 * quarter, SAMPLE)?;
        }
        feed(&mut hasher, &mut file, len - EDGE, EDGE)?;
    }
    Ok(hasher.finalize().to_hex().to_string())
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    /// A folder of its own for one test, removed when the test ends.
    struct Scratch(std::path::PathBuf);

    impl Scratch {
        fn new(test: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("ae-store-hash-{}-{test}", std::process::id()))
                .join("ação e vídeos");
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn file(&self, name: &str, content: &[u8]) -> std::path::PathBuf {
            let path = self.0.join(name);
            File::create(&path).unwrap().write_all(content).unwrap();
            path
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            if let Some(root) = self.0.parent() {
                let _ = std::fs::remove_dir_all(root);
            }
        }
    }

    #[test]
    fn same_content_same_hash_whatever_the_name() {
        let scratch = Scratch::new("names");
        let a = scratch.file("a.bin", b"conteudo");
        let b = scratch.file("b renomeado.bin", b"conteudo");
        let c = scratch.file("c.bin", b"conteudO");
        assert_eq!(fast_hash(&a).unwrap(), fast_hash(&b).unwrap());
        assert_ne!(fast_hash(&a).unwrap(), fast_hash(&c).unwrap());
        assert_eq!(fast_hash(&a).unwrap().len(), 64);
    }

    #[test]
    fn large_files_are_sampled() {
        let scratch = Scratch::new("sampled");
        let mut content = vec![0u8; 16 * MIB as usize];
        let path = scratch.file("grande.bin", &content);
        let original = fast_hash(&path).unwrap();

        // A change inside a sampled region (the last 4 MiB) is seen.
        let last = content.len() - 1;
        content[last] = 1;
        assert_ne!(
            fast_hash(&scratch.file("grande.bin", &content)).unwrap(),
            original
        );

        // A change between the sampled regions is not: that is the trade-off.
        content[last] = 0;
        content[6 * MIB as usize] = 1;
        assert_eq!(
            fast_hash(&scratch.file("grande.bin", &content)).unwrap(),
            original
        );
    }

    #[test]
    fn size_is_part_of_the_hash() {
        let scratch = Scratch::new("size");
        let a = scratch.file("zeros-1.bin", &[0u8; 10]);
        let b = scratch.file("zeros-2.bin", &[0u8; 11]);
        assert_ne!(fast_hash(&a).unwrap(), fast_hash(&b).unwrap());
        assert!(fast_hash(Path::new("não existe.bin")).is_err());
    }
}
