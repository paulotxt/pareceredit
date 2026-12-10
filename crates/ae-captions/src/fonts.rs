//! Fonts the user imported for the subtitles. They are copied into a folder
//! of the app (the original file is only read), and loaded with the fonts
//! that ship with it.

use std::path::{Path, PathBuf};

use ae_subtitles::fonts::{font_faces, FontFace};
use serde::{Deserialize, Serialize};

/// Extensions accepted: TrueType and OpenType.
const EXTENSIONS: [&str; 2] = ["ttf", "otf"];

/// A font file in the fonts folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedFont {
    pub path: PathBuf,
    pub faces: Vec<FontFace>,
}

#[derive(Debug, thiserror::Error)]
pub enum FontsError {
    #[error("only TTF and OTF files can be imported: {0}")]
    Extension(String),
    #[error("{path}: {source}")]
    Invalid {
        path: String,
        source: ae_subtitles::fonts::FontError,
    },
    #[error("i/o error on {path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> FontsError + '_ {
    move |source| FontsError::Io {
        path: path.display().to_string(),
        source,
    }
}

fn is_font(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str()))
}

/// Copies the font at `source` into `folder` and returns it with what it
/// says about its licence, for the warning the user must see. A file with
/// the same name and other content is kept beside it, never overwritten.
pub fn import_font(source: &Path, folder: &Path) -> Result<ImportedFont, FontsError> {
    if !is_font(source) {
        return Err(FontsError::Extension(source.display().to_string()));
    }
    let bytes = std::fs::read(source).map_err(io(source))?;
    let faces = font_faces(&bytes).map_err(|error| FontsError::Invalid {
        path: source.display().to_string(),
        source: error,
    })?;
    std::fs::create_dir_all(folder).map_err(io(folder))?;
    let name = source
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let extension = source
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    let mut copy = 1;
    let path = loop {
        let file = if copy == 1 {
            format!("{name}.{extension}")
        } else {
            format!("{name} ({copy}).{extension}")
        };
        let path = folder.join(file);
        match std::fs::read(&path) {
            Ok(existing) if existing == bytes => return Ok(ImportedFont { path, faces }),
            Ok(_) => copy += 1,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break path,
            Err(error) => return Err(io(&path)(error)),
        }
    };
    ae_media::write_atomically(&path, |part| std::fs::write(part, &bytes)).map_err(io(&path))?;
    Ok(ImportedFont { path, faces })
}

/// The fonts in `folder`, by file name. A file that cannot be read is an
/// error: the user would otherwise lose a font without being told.
pub fn imported_fonts(folder: &Path) -> Result<Vec<ImportedFont>, FontsError> {
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(io(folder)(error)),
    };
    let mut paths: Vec<PathBuf> = Vec::new();
    for entry in entries {
        let path = entry.map_err(io(folder))?.path();
        if path.is_file() && is_font(&path) {
            paths.push(path);
        }
    }
    paths.sort();
    paths
        .into_iter()
        .map(|path| {
            let bytes = std::fs::read(&path).map_err(io(&path))?;
            let faces = font_faces(&bytes).map_err(|error| FontsError::Invalid {
                path: path.display().to_string(),
                source: error,
            })?;
            Ok(ImportedFont { path, faces })
        })
        .collect()
}

/// The bytes of every font the subtitles may use: those that ship with the
/// app, then those in `folder`.
pub fn all_fonts(folder: &Path) -> Result<Vec<Vec<u8>>, FontsError> {
    let mut fonts = ae_subtitles::builtin_fonts();
    for font in imported_fonts(folder)? {
        fonts.push(std::fs::read(&font.path).map_err(io(&font.path))?);
    }
    Ok(fonts)
}
