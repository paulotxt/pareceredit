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
    /// Mode of the last run of the sound effects engine (`automatic`,
    /// `suggestions`, `manual`); `None` is Suggestions.
    pub effects_mode: Option<String>,
    /// Its intensity (`low`, `medium`, `high`); `None` is Medium.
    pub effects_intensity: Option<String>,
}

/// Reads the preferences. A missing file gives the defaults. A damaged one
/// too, since losing a preference must never stop the app, but it is logged
/// and kept beside as `.damaged`, since the next save replaces it; the
/// settings screen tells the user about the copy ([`damaged_copies`]).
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
        let kept = file.with_extension("json.damaged");
        if let Err(error) = std::fs::copy(file, &kept) {
            tracing::error!(%error, "the damaged settings could not be kept");
        }
        Settings::default()
    })
}

/// The copies of damaged configuration files in `config`: the user is told
/// about them until they delete them.
pub fn damaged_copies(config: &Path) -> Vec<String> {
    ["settings.json.damaged", "recent.json.damaged"]
        .iter()
        .map(|name| config.join(name))
        .filter(|path| path.is_file())
        .map(|path| path.to_string_lossy().into_owned())
        .collect()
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
            effects_mode: Some("automatic".into()),
            effects_intensity: Some("high".into()),
        };
        save(&file, &chosen).unwrap();
        assert_eq!(load(&file), chosen);

        assert!(damaged_copies(file.parent().unwrap()).is_empty());
        std::fs::write(&file, "{ not json").unwrap();
        assert_eq!(load(&file), Settings::default());
        // The damaged file is kept and reported, since the next save replaces it.
        let kept = file.with_extension("json.damaged");
        assert_eq!(std::fs::read_to_string(&kept).unwrap(), "{ not json");
        assert_eq!(
            damaged_copies(file.parent().unwrap()),
            vec![kept.to_string_lossy().into_owned()]
        );
        // A file from a newer version, with fields this one does not know.
        std::fs::write(&file, r#"{"transcription_model":"small-q5_1","later":1}"#).unwrap();
        assert_eq!(
            load(&file).transcription_model.as_deref(),
            Some("small-q5_1")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// S11-A2 (ADR 0023, note on item 15): the file the v1 writes, as its
    /// `save` lays it out (`to_string_pretty` of its four fields), is read by
    /// this version with every value and without a `.damaged` copy. The
    /// upgrade test cannot show this through the installed app, which reads
    /// the settings after the log line it waits for.
    #[test]
    fn the_settings_file_of_the_v1_is_read_with_its_values() {
        let dir =
            std::env::temp_dir().join(format!("pareceredit-settings-v1-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        let v1 = "{\n  \"transcription_model\": \"base-q5_1\",\n  \"ffmpeg_folder\": \"C:/ferramentas/ffmpeg ação\",\n  \"cache_limit_gb\": 7,\n  \"encoder\": \"libx264\"\n}";
        std::fs::write(&file, v1).unwrap();
        assert_eq!(
            load(&file),
            Settings {
                transcription_model: Some("base-q5_1".into()),
                ffmpeg_folder: Some("C:/ferramentas/ffmpeg ação".into()),
                cache_limit_gb: Some(7),
                encoder: Some("libx264".into()),
                effects_mode: None,
                effects_intensity: None,
            }
        );
        assert!(damaged_copies(&dir).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
