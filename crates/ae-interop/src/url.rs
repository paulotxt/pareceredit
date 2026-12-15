//! `file:` URLs of a Windows path, as the interchange files name the media
//! (ADR 0022, item 6): UTF-8 with percent escapes, accents and spaces
//! included.

use std::path::Path;

/// The URL of `path`: `file:///C:/...` for a drive, `file://server/share/...`
/// for a network share. With `localhost`, a drive gives
/// `file://localhost/C:/...`, the form Premiere writes in its XML.
pub fn file_url(path: &Path, localhost: bool) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    // The long-path prefix is for the Windows API, not for other programs.
    let text = text
        .strip_prefix("//?/UNC/")
        .map(|rest| format!("//{rest}"))
        .or_else(|| text.strip_prefix("//?/").map(str::to_owned))
        .unwrap_or(text);
    let (host, rest) = match text.strip_prefix("//") {
        Some(share) => share
            .split_once('/')
            .map_or((share, ""), |(host, rest)| (host, rest)),
        None if localhost => ("localhost", text.as_str()),
        None => ("", text.as_str()),
    };
    let rest = rest.trim_start_matches('/');
    format!("file://{host}/{}", escape_path(rest))
}

/// Percent escapes for every byte of `path` outside the unreserved set,
/// the slash and the colon of a drive.
fn escape_path(path: &str) -> String {
    let mut escaped = String::with_capacity(path.len());
    for byte in path.bytes() {
        let keep =
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/' | b':');
        if keep {
            escaped.push(char::from(byte));
        } else {
            escaped.push_str(&format!("%{byte:02X}"));
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drives_shares_and_accents() {
        let path = Path::new(r"C:\Vídeos\ação e vídeos\fala base.mp4");
        assert_eq!(
            file_url(path, false),
            "file:///C:/V%C3%ADdeos/a%C3%A7%C3%A3o%20e%20v%C3%ADdeos/fala%20base.mp4"
        );
        assert!(file_url(path, true).starts_with("file://localhost/C:/V%C3%ADdeos/"));
        assert_eq!(
            file_url(Path::new(r"\\nas\clips\a#1.mov"), true),
            "file://nas/clips/a%231.mov"
        );
        assert_eq!(
            file_url(Path::new(r"\\?\C:\a b.mp4"), false),
            "file:///C:/a%20b.mp4"
        );
        assert_eq!(
            file_url(Path::new(r"\\?\UNC\nas\c\x.mp4"), false),
            "file://nas/c/x.mp4"
        );
    }
}
