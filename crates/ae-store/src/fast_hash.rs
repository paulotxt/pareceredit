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

    fn temp_file(name: &str, content: &[u8]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("ae-store-hash-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("ação e vídeos")).unwrap();
        let path = dir.join("ação e vídeos").join(name);
        File::create(&path).unwrap().write_all(content).unwrap();
        path
    }

    #[test]
    fn same_content_same_hash_whatever_the_name() {
        let a = temp_file("a.bin", b"conteudo");
        let b = temp_file("b renomeado.bin", b"conteudo");
        let c = temp_file("c.bin", b"conteudO");
        assert_eq!(fast_hash(&a).unwrap(), fast_hash(&b).unwrap());
        assert_ne!(fast_hash(&a).unwrap(), fast_hash(&c).unwrap());
        assert_eq!(fast_hash(&a).unwrap().len(), 64);
    }

    #[test]
    fn large_files_are_sampled() {
        let mut content = vec![0u8; 16 * MIB as usize];
        let path = temp_file("grande.bin", &content);
        let original = fast_hash(&path).unwrap();

        // A change inside a sampled region (the last 4 MiB) is seen.
        let last = content.len() - 1;
        content[last] = 1;
        assert_ne!(
            fast_hash(&temp_file("grande.bin", &content)).unwrap(),
            original
        );

        // A change between the sampled regions is not: that is the trade-off.
        content[last] = 0;
        content[6 * MIB as usize] = 1;
        assert_eq!(
            fast_hash(&temp_file("grande.bin", &content)).unwrap(),
            original
        );
    }

    #[test]
    fn size_is_part_of_the_hash() {
        let a = temp_file("zeros-1.bin", &[0u8; 10]);
        let b = temp_file("zeros-2.bin", &[0u8; 11]);
        assert_ne!(fast_hash(&a).unwrap(), fast_hash(&b).unwrap());
        assert!(fast_hash(Path::new("não existe.bin")).is_err());
    }
}
