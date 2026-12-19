//! `stream://` protocol: serves registered media files to the webview with
//! HTTP Range support (docs/adr/0004-previa-com-pulos.md).
//!
//! Only files registered in [`MediaRegistry`] can be read, each under an
//! identifier chosen by the Rust side. The webview never names a path.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use tauri::http::{header, Request, Response, StatusCode};

/// Scheme name. On Windows the webview reaches it as `http://stream.localhost/`.
pub const SCHEME: &str = "stream";

/// Largest body returned for one request. The media element asks for the
/// next range when it needs more, so the whole file is never in memory.
const MAX_CHUNK: u64 = 4 * 1024 * 1024;

/// Media files the webview is allowed to read, by identifier.
#[derive(Default)]
pub struct MediaRegistry(Mutex<HashMap<String, PathBuf>>);

impl MediaRegistry {
    pub fn register(&self, id: &str, path: PathBuf) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id.to_owned(), path);
    }

    /// Every file registered, by identifier (the dump of the probes).
    pub fn entries(&self) -> Vec<(String, PathBuf)> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|(id, path)| (id.clone(), path.clone()))
            .collect()
    }

    fn resolve(&self, id: &str) -> Option<PathBuf> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
            .cloned()
    }
}

/// URL of a registered media file as seen from the webview.
pub fn url_for(id: &str) -> String {
    if cfg!(any(windows, target_os = "android")) {
        format!("http://{SCHEME}.localhost/{id}")
    } else {
        format!("{SCHEME}://localhost/{id}")
    }
}

/// Inclusive byte range `(first, last)` requested by a `Range` header for a
/// file of `len` bytes. `None` means the header is malformed or cannot be
/// satisfied. Only a single range is supported, which is all media elements send.
fn parse_range(header: &str, len: u64) -> Option<(u64, u64)> {
    let spec = header.trim().strip_prefix("bytes=")?;
    if spec.contains(',') || len == 0 {
        return None;
    }
    let (first, last) = spec.split_once('-')?;
    let (first, last) = (first.trim(), last.trim());
    if first.is_empty() {
        // Suffix form: the last N bytes.
        let count: u64 = last.parse().ok()?;
        if count == 0 {
            return None;
        }
        return Some((len.saturating_sub(count), len - 1));
    }
    let first: u64 = first.parse().ok()?;
    let last = if last.is_empty() {
        len - 1
    } else {
        last.parse::<u64>().ok()?.min(len - 1)
    };
    (first <= last).then_some((first, last))
}

fn content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("mp4" | "m4v") => "video/mp4",
        Some("mov") => "video/quicktime",
        Some("webm") => "video/webm",
        Some("m4a") => "audio/mp4",
        Some("wav") => "audio/wav",
        Some("jpg" | "jpeg") => "image/jpeg",
        _ => "application/octet-stream",
    }
}

fn status_only(status: StatusCode) -> Response<Vec<u8>> {
    let mut response = Response::new(Vec::new());
    *response.status_mut() = status;
    response
}

fn read_range(path: &Path, first: u64, count: u64) -> io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(first))?;
    let mut body = Vec::with_capacity(count as usize);
    file.take(count).read_to_end(&mut body)?;
    Ok(body)
}

/// Answers one request. Does blocking file I/O: call it off the main thread.
pub fn respond(registry: &MediaRegistry, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let id = request.uri().path().trim_start_matches('/');
    let Some(path) = registry.resolve(id) else {
        return status_only(StatusCode::NOT_FOUND);
    };
    let len = match std::fs::metadata(&path) {
        Ok(metadata) => metadata.len(),
        Err(error) => {
            tracing::warn!(%error, file = %path.display(), "a media file of the player cannot be read");
            return status_only(StatusCode::NOT_FOUND);
        }
    };

    let range = request
        .headers()
        .get(header::RANGE)
        .and_then(|value| value.to_str().ok());
    let (status, first, last) = match range {
        Some(range) => match parse_range(range, len) {
            Some((first, last)) => (StatusCode::PARTIAL_CONTENT, first, last),
            None => {
                let mut response = status_only(StatusCode::RANGE_NOT_SATISFIABLE);
                if let Ok(value) = format!("bytes */{len}").parse() {
                    response.headers_mut().insert(header::CONTENT_RANGE, value);
                }
                return response;
            }
        },
        // Without a Range header the answer must be the whole file, so it is
        // only given for files that fit in one chunk.
        None if len <= MAX_CHUNK => (StatusCode::OK, 0, len.saturating_sub(1)),
        None => return status_only(StatusCode::PAYLOAD_TOO_LARGE),
    };

    let count = if len == 0 {
        0
    } else {
        (last - first + 1).min(MAX_CHUNK)
    };
    let body = match read_range(&path, first, count) {
        Ok(body) => body,
        Err(error) => {
            tracing::warn!(%error, file = %path.display(), first, count, "a media file of the player cannot be read");
            return status_only(StatusCode::INTERNAL_SERVER_ERROR);
        }
    };

    let mut builder = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type(&path))
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, body.len())
        // Web Audio only receives samples from media it may read across
        // origins. The handler exists only inside this app's webview.
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*");
    if status == StatusCode::PARTIAL_CONTENT {
        let last = first + body.len() as u64 - 1;
        builder = builder.header(header::CONTENT_RANGE, format!("bytes {first}-{last}/{len}"));
    }
    builder
        .body(body)
        .unwrap_or_else(|_| status_only(StatusCode::INTERNAL_SERVER_ERROR))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_range_forms_media_elements_send() {
        assert_eq!(parse_range("bytes=0-", 1000), Some((0, 999)));
        assert_eq!(parse_range("bytes=100-199", 1000), Some((100, 199)));
        assert_eq!(parse_range("bytes=900-5000", 1000), Some((900, 999)));
        assert_eq!(parse_range("bytes=-100", 1000), Some((900, 999)));
        assert_eq!(parse_range("bytes=-5000", 1000), Some((0, 999)));
    }

    #[test]
    fn rejects_ranges_it_cannot_satisfy() {
        assert_eq!(parse_range("bytes=1000-", 1000), None);
        assert_eq!(parse_range("bytes=200-100", 1000), None);
        assert_eq!(parse_range("bytes=0-10,20-30", 1000), None);
        assert_eq!(parse_range("bytes=-0", 1000), None);
        assert_eq!(parse_range("items=0-10", 1000), None);
        assert_eq!(parse_range("bytes=abc-", 1000), None);
        assert_eq!(parse_range("bytes=0-", 0), None);
    }

    fn request(path: &str, range: Option<&str>) -> Request<Vec<u8>> {
        let mut builder = Request::builder().uri(format!("http://stream.localhost/{path}"));
        if let Some(range) = range {
            builder = builder.header(header::RANGE, range);
        }
        builder.body(Vec::new()).unwrap()
    }

    /// A registry that serves one file, and the folder to remove afterwards.
    fn registry_with_file(name: &str, content: &[u8]) -> (MediaRegistry, PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("pareceredit-stream-{}-{name}", std::process::id()));
        std::fs::create_dir_all(dir.join("ação e vídeos")).unwrap();
        let path = dir.join("ação e vídeos").join(name);
        std::fs::write(&path, content).unwrap();
        let registry = MediaRegistry::default();
        registry.register("clip", path);
        (registry, dir)
    }

    #[test]
    fn serves_a_partial_range_from_a_path_with_accents() {
        let (registry, dir) = registry_with_file("parcial.mp4", b"0123456789");
        let response = respond(&registry, &request("clip", Some("bytes=2-5")));
        assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(response.body(), b"2345");
        assert_eq!(response.headers()[header::CONTENT_RANGE], "bytes 2-5/10");
        assert_eq!(response.headers()[header::CONTENT_TYPE], "video/mp4");
        assert_eq!(response.headers()[header::ACCEPT_RANGES], "bytes");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn serves_a_small_file_whole_without_a_range() {
        let (registry, dir) = registry_with_file("inteiro.mp4", b"0123456789");
        let response = respond(&registry, &request("clip", None));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.body(), b"0123456789");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn refuses_unknown_ids_and_bad_ranges() {
        let (registry, dir) = registry_with_file("erros.mp4", b"0123456789");
        assert_eq!(
            respond(&registry, &request("other", None)).status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            respond(&registry, &request("../clip", None)).status(),
            StatusCode::NOT_FOUND
        );
        let response = respond(&registry, &request("clip", Some("bytes=50-")));
        assert_eq!(response.status(), StatusCode::RANGE_NOT_SATISFIABLE);
        assert_eq!(response.headers()[header::CONTENT_RANGE], "bytes */10");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
