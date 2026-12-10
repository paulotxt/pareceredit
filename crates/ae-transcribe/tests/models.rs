//! Criterion S3-A6: a model download that stops is resumed, a file with the
//! wrong SHA-256 is refused, and a model can be imported from a file without
//! any network. The server is a few lines of HTTP on this machine, so the
//! tests download nothing from outside.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, BufReader, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;

use ae_tasks::CancelToken;
use ae_transcribe::{identify, DtwPreset, ModelError, ModelSpec, ModelStore};
use sha2::{Digest, Sha256};

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("models")
        .join(test)
        .join("modelos e ação");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Bytes that do not repeat, so a piece in the wrong place changes the hash.
fn blob(length: usize) -> Vec<u8> {
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    (0..length)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 24) as u8
        })
        .collect()
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// What the server saw in one request and what it sent back.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Served {
    /// First byte asked for with `Range: bytes=N-`.
    range: Option<u64>,
    status: u16,
    /// Bytes of the body sent before the connection was closed.
    sent: usize,
}

struct Server {
    url: String,
    log: Arc<Mutex<Vec<Served>>>,
}

struct Behaviour {
    content: Vec<u8>,
    /// Whether `Range` is honoured (206) or ignored (200 with everything).
    ranges: bool,
    /// For the n-th connection: close it after this many bytes of the body.
    drops: Vec<Option<usize>>,
}

/// Answers one request. What is about to be sent is logged first: once the
/// client has the answer, the log already has it.
fn answer(
    stream: &mut TcpStream,
    behaviour: &Behaviour,
    connection: usize,
    log: &Mutex<Vec<Served>>,
) {
    let mut range = None;
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
            break;
        }
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
            range = value.trim().trim_end_matches('-').parse::<u64>().ok();
        }
    }
    let total = behaviour.content.len();
    let (status, from, head) = match range {
        Some(start) if behaviour.ranges && (start as usize) < total => (
            206,
            start as usize,
            format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{}/{total}\r\n",
                total - 1
            ),
        ),
        Some(_) if behaviour.ranges => (
            416,
            total,
            format!("HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total}\r\n"),
        ),
        _ => (200, 0, "HTTP/1.1 200 OK\r\n".to_owned()),
    };
    let body = &behaviour.content[from..];
    let head = format!(
        "{head}Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let limit = behaviour
        .drops
        .get(connection)
        .copied()
        .flatten()
        .unwrap_or(body.len())
        .min(body.len());
    log.lock().unwrap().push(Served {
        range,
        status,
        sent: limit,
    });
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(&body[..limit]);
    let _ = stream.flush();
    // Closing before the announced length is what a dropped connection looks like.
    let _ = stream.shutdown(Shutdown::Both);
}

fn serve(behaviour: Behaviour) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let log = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&log);
    // Ends with the test process.
    thread::spawn(move || {
        for (connection, stream) in listener.incoming().enumerate() {
            let Ok(mut stream) = stream else { continue };
            answer(&mut stream, &behaviour, connection, &seen);
        }
    });
    Server { url, log }
}

impl Server {
    fn log(&self) -> Vec<Served> {
        self.log.lock().unwrap().clone()
    }
}

fn spec(url: &str, content: &[u8]) -> ModelSpec {
    ModelSpec {
        id: "teste".into(),
        file: "ggml-teste ação.bin".into(),
        url: format!("{url}/ggml-teste.bin"),
        sha256: sha256(content),
        size_bytes: content.len() as u64,
        license: "MIT".into(),
        min_ram_gb: 1,
        min_vram_gb: 1,
        dtw: DtwPreset::Small,
    }
}

const SIZE: usize = 300_000;

#[test]
fn a_download_stopped_half_way_goes_on_from_where_it_was() {
    let content = blob(SIZE);
    let server = serve(Behaviour {
        content: content.clone(),
        ranges: true,
        drops: Vec::new(),
    });
    let spec = spec(&server.url, &content);
    let store = ModelStore::new(scratch("resume"));

    // The app is closed, or the user cancels, with half of it on disk.
    let cancel = CancelToken::new();
    let first = store.download(&spec, &cancel, |done, total| {
        assert_eq!(total, SIZE as u64);
        if done >= 150_000 {
            cancel.cancel();
        }
    });
    assert!(matches!(first, Err(ModelError::Cancelled)), "{first:?}");
    let kept = store.downloaded(&spec);
    assert!((150_000..SIZE as u64).contains(&kept), "{kept}");
    assert!(!store.is_installed(&spec));
    assert!(!store.path(&spec).exists());

    // Later: only what was missing is asked for, and the file is whole.
    let mut progress = Vec::new();
    store
        .download(&spec, &CancelToken::new(), |done, _| progress.push(done))
        .unwrap();
    assert!(store.is_installed(&spec));
    assert_eq!(store.read(&spec).unwrap(), content);
    assert_eq!(store.downloaded(&spec), 0);
    let log = server.log();
    assert_eq!(log.len(), 2, "{log:?}");
    assert_eq!((log[0].range, log[0].status), (None, 200));
    assert_eq!(
        log[1],
        Served {
            range: Some(kept),
            status: 206,
            sent: SIZE - kept as usize
        }
    );
    // The progress starts from what was on disk and never goes back.
    assert_eq!(progress.first(), Some(&kept));
    assert!(progress.windows(2).all(|pair| pair[0] <= pair[1]));
    assert_eq!(progress.last(), Some(&(SIZE as u64)));
}

#[test]
fn a_connection_that_drops_is_picked_up_again_by_itself() {
    let content = blob(SIZE);
    let server = serve(Behaviour {
        content: content.clone(),
        ranges: true,
        // Twice the connection dies in the middle of the file.
        drops: vec![Some(100_000), Some(50_000)],
    });
    let spec = spec(&server.url, &content);
    let store = ModelStore::new(scratch("dropped"));
    store
        .download(&spec, &CancelToken::new(), |_, _| {})
        .unwrap();
    assert_eq!(store.read(&spec).unwrap(), content);

    let log = server.log();
    let ranges: Vec<Option<u64>> = log.iter().map(|served| served.range).collect();
    assert_eq!(ranges.len(), 3, "{log:?}");
    assert_eq!(ranges[0], None);
    // Each new request starts where the bytes on disk ended, which is at
    // most what the server had sent.
    let second = ranges[1].unwrap();
    assert!(second > 0 && second <= 100_000, "{second}");
    let third = ranges[2].unwrap();
    assert!(third > second && third <= second + 50_000, "{third}");
    assert_eq!(log[2].sent, SIZE - third as usize);
}

#[test]
fn a_file_with_the_wrong_sha256_is_refused_and_removed() {
    let content = blob(SIZE);
    let server = serve(Behaviour {
        content: content.clone(),
        ranges: true,
        drops: Vec::new(),
    });
    // The manifest expects other bytes of the same length.
    let mut tampered = content.clone();
    tampered[SIZE / 2] ^= 1;
    let expected = spec(&server.url, &tampered);
    let dir = scratch("checksum");
    let store = ModelStore::new(&dir);

    let outcome = store.download(&expected, &CancelToken::new(), |_, _| {});
    assert!(
        matches!(&outcome, Err(ModelError::WrongFile { reason, .. }) if reason.contains("SHA-256")),
        "{outcome:?}"
    );
    assert!(!store.is_installed(&expected));
    // Nothing is left to be taken for the model, or to resume from.
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);

    // With the right checksum the same bytes are accepted.
    let right = spec(&server.url, &content);
    store
        .download(&right, &CancelToken::new(), |_, _| {})
        .unwrap();
    assert_eq!(store.read(&right).unwrap(), content);
}

#[test]
fn a_server_that_sends_too_much_or_too_little_is_refused() {
    let content = blob(SIZE);
    let server = serve(Behaviour {
        content: content.clone(),
        ranges: true,
        drops: Vec::new(),
    });
    let dir = scratch("length");
    let store = ModelStore::new(&dir);

    // The manifest says the model is shorter than what arrives.
    let mut shorter = spec(&server.url, &content[..SIZE - 10]);
    shorter.url = spec(&server.url, &content).url;
    let outcome = store.download(&shorter, &CancelToken::new(), |_, _| {});
    assert!(
        matches!(outcome, Err(ModelError::WrongFile { .. })),
        "{outcome:?}"
    );
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);

    // The manifest says the model is longer: the server's file is another one.
    let mut longer = spec(&server.url, &content);
    longer.size_bytes += 10;
    let outcome = store.download(&longer, &CancelToken::new(), |_, _| {});
    assert!(
        matches!(&outcome, Err(ModelError::WrongFile { reason, .. }) if reason.contains("server")),
        "{outcome:?}"
    );
    assert!(!store.is_installed(&longer));
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    // Each refusal took one request: the size is known before the body.
    assert_eq!(server.log().len(), 2);
}

#[test]
fn a_server_without_ranges_makes_the_download_start_over() {
    let content = blob(SIZE);
    let server = serve(Behaviour {
        content: content.clone(),
        ranges: false,
        drops: Vec::new(),
    });
    let spec = spec(&server.url, &content);
    let store = ModelStore::new(scratch("no_ranges"));
    let cancel = CancelToken::new();
    let first = store.download(&spec, &cancel, |done, _| {
        if done >= 150_000 {
            cancel.cancel();
        }
    });
    assert!(matches!(first, Err(ModelError::Cancelled)));
    let kept = store.downloaded(&spec);
    assert!(kept >= 150_000);

    store
        .download(&spec, &CancelToken::new(), |_, _| {})
        .unwrap();
    // The rest was asked for, everything came, and everything was used.
    let log = server.log();
    assert_eq!(
        log[1],
        Served {
            range: Some(kept),
            status: 200,
            sent: SIZE
        }
    );
    assert_eq!(store.read(&spec).unwrap(), content);
}

#[test]
fn an_unreachable_server_is_an_error_after_a_few_attempts() {
    // A port nothing listens on: bound, read and closed again.
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let content = blob(1000);
    let spec = spec(&format!("http://127.0.0.1:{port}"), &content);
    let store = ModelStore::new(scratch("unreachable"));
    let outcome = store.download(&spec, &CancelToken::new(), |_, _| {});
    assert!(
        matches!(outcome, Err(ModelError::Network(_))),
        "{outcome:?}"
    );
    assert!(!store.is_installed(&spec));

    // An address that is not https is refused before any connection.
    let mut plain = spec.clone();
    plain.url = "http://example.org/ggml-teste.bin".into();
    assert!(matches!(
        store.download(&plain, &CancelToken::new(), |_, _| {}),
        Err(ModelError::InsecureUrl(_))
    ));
}

#[test]
fn a_model_is_imported_from_a_file_without_any_network() {
    let content = blob(SIZE);
    // Nothing listens at this address: an import must not need it.
    let spec = spec("http://127.0.0.1:9", &content);
    let dir = scratch("import");
    let store = ModelStore::new(dir.join("modelos"));
    let source = dir.join("baixado em outro computador.bin");
    std::fs::write(&source, &content).unwrap();

    let mut progress = Vec::new();
    store
        .import(&spec, &source, &CancelToken::new(), |done, total| {
            progress.push((done, total));
        })
        .unwrap();
    assert!(store.is_installed(&spec));
    assert_eq!(store.read(&spec).unwrap(), content);
    assert_eq!(progress.last(), Some(&(SIZE as u64, SIZE as u64)));
    // The file of the user is copied, not moved or changed.
    assert_eq!(std::fs::read(&source).unwrap(), content);

    // Removing it leaves nothing, and says whether there was anything.
    assert!(store.remove(&spec).unwrap());
    assert!(!store.is_installed(&spec));
    assert!(!store.remove(&spec).unwrap());
    assert_eq!(std::fs::read_dir(dir.join("modelos")).unwrap().count(), 0);

    // The same size with one bit changed: refused, and nothing is kept.
    let mut tampered = content.clone();
    tampered[7] ^= 0x80;
    let bad = dir.join("corrompido.bin");
    std::fs::write(&bad, &tampered).unwrap();
    let outcome = store.import(&spec, &bad, &CancelToken::new(), |_, _| {});
    assert!(
        matches!(&outcome, Err(ModelError::WrongFile { reason, .. }) if reason.contains("SHA-256")),
        "{outcome:?}"
    );
    assert!(!store.is_installed(&spec));
    assert_eq!(std::fs::read_dir(dir.join("modelos")).unwrap().count(), 0);

    // Another size is refused before anything is copied.
    std::fs::write(&bad, &content[..SIZE - 1]).unwrap();
    let outcome = store.import(&spec, &bad, &CancelToken::new(), |_, _| {
        panic!("nothing should be copied")
    });
    assert!(
        matches!(&outcome, Err(ModelError::WrongFile { reason, .. }) if reason.contains("bytes")),
        "{outcome:?}"
    );
    // A file that is not there is an i/o error, not a wrong file.
    let missing = store.import(&spec, &dir.join("nada.bin"), &CancelToken::new(), |_, _| {});
    assert!(matches!(missing, Err(ModelError::Io(_))), "{missing:?}");

    // A cancelled import leaves nothing behind either.
    let cancel = CancelToken::new();
    cancel.cancel();
    let outcome = store.import(&spec, &source, &cancel, |_, _| {});
    assert!(matches!(outcome, Err(ModelError::Cancelled)), "{outcome:?}");
    assert_eq!(std::fs::read_dir(dir.join("modelos")).unwrap().count(), 0);
}

#[test]
fn a_file_is_recognised_by_its_size_and_still_checked_on_import() {
    let dir = scratch("identify");
    let base = ae_transcribe::model("base-q5_1").unwrap();
    // As long as the real model, and empty: a sparse file takes no time.
    let impostor = dir.join("parece o base.bin");
    std::fs::File::create(&impostor)
        .unwrap()
        .set_len(base.size_bytes)
        .unwrap();
    assert_eq!(
        identify(&impostor).unwrap().map(|spec| spec.id.as_str()),
        Some("base-q5_1")
    );
    assert!(identify(&dir.join("nada.bin")).is_err());
    std::fs::write(dir.join("pequeno.bin"), b"x").unwrap();
    assert!(identify(&dir.join("pequeno.bin")).unwrap().is_none());

    let store = ModelStore::new(dir.join("modelos"));
    let outcome = store.import(base, &impostor, &CancelToken::new(), |_, _| {});
    assert!(
        matches!(&outcome, Err(ModelError::WrongFile { reason, .. }) if reason.contains("SHA-256")),
        "{outcome:?}"
    );
    assert!(!store.is_installed(base));
}
