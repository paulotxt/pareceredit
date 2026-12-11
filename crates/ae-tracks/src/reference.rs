//! Files that music and overlays point to (ADR 0019, item 3). They are only
//! read: never moved, written or cached next to the user's project.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::common::TracksError;

/// Still-picture codecs: a file with one of them and no sound is an image.
const IMAGE_CODECS: &[&str] = &["png", "mjpeg", "webp", "bmp", "tiff"];

/// What an operation keeps of a file it plays.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileRef {
    pub path: String,
    /// Content fingerprint: a file changed since it was added is refused.
    pub fast_hash: String,
    /// Zero for a still picture.
    pub duration_us: i64,
    pub has_audio: bool,
    /// A still picture (PNG, JPEG, WebP): it lasts as long as wanted.
    pub image: bool,
    /// Size of the picture as shown (rotation applied); zero without one.
    pub width: u32,
    pub height: u32,
}

impl FileRef {
    /// The name of the file, for messages and the interface.
    pub fn name(&self) -> String {
        Path::new(&self.path)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.path.clone())
    }

    pub fn has_picture(&self) -> bool {
        self.width > 0 && self.height > 0
    }
}

/// A file probed to be added, with what the user should be told about it.
#[derive(Debug, Clone, PartialEq)]
pub struct AddedFile {
    pub file: FileRef,
    /// In a folder that OneDrive synchronises: fine, but worth a notice.
    pub in_onedrive: bool,
}

/// Probes `path` with FFprobe and fingerprints it. A file that is only in
/// the cloud is refused before it is read, so nothing is downloaded behind
/// the user's back.
pub fn probe_file(ffprobe: &Path, path: &Path) -> Result<AddedFile, TracksError> {
    let text = path.display().to_string();
    if !path.is_file() {
        return Err(TracksError::MissingFile(text));
    }
    if ae_media::is_cloud_only(path) {
        return Err(TracksError::CloudOnly(text));
    }
    let info = ae_media::probe(ffprobe, path)?;
    let flags = ae_media::classify(&info, path);
    let (width, height, codec) = match &info.video {
        Some(video) => {
            let (width, height) = video.display_size();
            (width, height, video.codec.as_str())
        }
        None => (0, 0, ""),
    };
    let image = info.audio.is_empty()
        && IMAGE_CODECS.contains(&codec)
        && (info.container.contains("image2") || info.container.ends_with("_pipe"));
    let file = FileRef {
        path: text,
        fast_hash: ae_store::fast_hash(path)?,
        duration_us: if image { 0 } else { info.duration.0.max(0) },
        has_audio: !info.audio.is_empty(),
        image,
        width,
        height,
    };
    Ok(AddedFile {
        file,
        in_onedrive: flags.in_onedrive,
    })
}

/// Checks that `file` is still there and unchanged. A missing or changed
/// file is an error that names it, never a silence or a black picture.
pub fn check(file: &FileRef) -> Result<(), TracksError> {
    let path = Path::new(&file.path);
    if !path.is_file() {
        return Err(TracksError::MissingFile(file.path.clone()));
    }
    if ae_store::fast_hash(path)? != file.fast_hash {
        return Err(TracksError::ChangedFile(file.path.clone()));
    }
    Ok(())
}
