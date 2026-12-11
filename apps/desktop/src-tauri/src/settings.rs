//! Preferences of the app that are not part of a project, kept in the
//! configuration folder (`%APPDATA%\ParecerEdit\settings.json`).

use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Model chosen for transcription; `None` follows the hardware profile.
    pub transcription_model: Option<String>,
    /// Folder with the user's own `ffmpeg.exe` and `ffprobe.exe`.
    pub ffmpeg_folder: Option<String>,
    /// Size limit of the cache in GB; `None` is the default of 20 GB.
    pub cache_limit_gb: Option<u32>,
    /// FFmpeg name of the encoder to try first; `None` lets the app choose.
    pub encoder: Option<String>,
}

/// Reads the preferences. A missing file gives the defaults; a damaged one
/// too, after a line in the log: losing a preference must never stop the app.
pub fn load(file: &Path) -> Settings {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Settings::default(),
        Err(error) => {
            tracing::warn!(%error, file = %file.display(), "could not read the settings");
            return Settings::default();
        }
    };
    serde_json::from_str(&text).unwrap_or_else(|error| {
        tracing::warn!(%error, file = %file.display(), "the settings file is damaged");
        Settings::default()
    })
}

pub fn save(file: &Path, settings: &Settings) -> std::io::Result<()> {
    let json = serde_json::to_string_pretty(settings).map_err(std::io::Error::other)?;
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    ae_media::write_atomically(file, |part| std::fs::write(part, json))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_round_trip_and_a_damaged_file_gives_the_defaults() {
        let dir = std::env::temp_dir().join(format!("pareceredit-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("ação").join("settings.json");
        assert_eq!(load(&file), Settings::default());

        let chosen = Settings {
            transcription_model: Some("base-q5_1".into()),
            ffmpeg_folder: Some("C:/ferramentas/ffmpeg ação".into()),
            cache_limit_gb: Some(50),
            encoder: Some("h264_nvenc".into()),
        };
        save(&file, &chosen).unwrap();
        assert_eq!(load(&file), chosen);

        std::fs::write(&file, "{ not json").unwrap();
        assert_eq!(load(&file), Settings::default());
        // A file from a newer version, with fields this one does not know.
        std::fs::write(&file, r#"{"transcription_model":"small-q5_1","later":1}"#).unwrap();
        assert_eq!(
            load(&file).transcription_model.as_deref(),
            Some("small-q5_1")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
