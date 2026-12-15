//! Folders the app writes to (docs/ESPECIFICACAO.md section 5).

use std::ffi::OsString;
use std::path::PathBuf;

const PRODUCT_DIR: &str = "ParecerEdit";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    /// `%LOCALAPPDATA%\ParecerEdit`: everything below can be deleted and rebuilt.
    pub local: PathBuf,
    /// Proxies, thumbnails and analyses, addressed by content.
    pub cache: PathBuf,
    pub logs: PathBuf,
    /// WebView2 profile.
    pub webview: PathBuf,
    /// `%APPDATA%\ParecerEdit`: settings that should survive a cache wipe.
    pub config: PathBuf,
}

impl AppPaths {
    /// Derives the folders from the values of `%LOCALAPPDATA%` and `%APPDATA%`.
    ///
    /// There is no fallback on purpose: the default of the framework is a
    /// folder named after the app identifier, which the product must not use.
    pub fn resolve(local: Option<OsString>, roaming: Option<OsString>) -> Result<Self, String> {
        let base = |value: Option<OsString>, name: &str| {
            value
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .ok_or_else(|| format!("the environment variable {name} is not set"))
        };
        let local = base(local, "LOCALAPPDATA")?.join(PRODUCT_DIR);
        let config = base(roaming, "APPDATA")?.join(PRODUCT_DIR);
        Ok(Self {
            cache: local.join("cache"),
            logs: local.join("logs"),
            webview: local.join("webview"),
            local,
            config,
        })
    }

    /// Fonts the user imported for the subtitles: settings, not cache.
    pub fn fonts(&self) -> PathBuf {
        self.config.join("fonts")
    }

    /// The `.cube` files the user imported: user content, like the fonts
    /// (docs/adr/0020-decisoes-da-sprint-9.md, item 18).
    pub fn luts(&self) -> PathBuf {
        self.config.join("luts")
    }

    /// The built-in sound effects, written on first use: rebuilt at will.
    pub fn effects_library(&self) -> PathBuf {
        self.local.join("effects")
    }

    /// The sound effects the user imported, with their licenses: user
    /// content, like the fonts (docs/adr/0017-decisoes-da-sprint-7.md).
    pub fn imported_effects(&self) -> PathBuf {
        self.config.join("effects")
    }

    /// The brand kits, with their logos and openers: user content
    /// (docs/adr/0022-decisoes-da-sprint-10.md, item 14).
    pub fn brands(&self) -> PathBuf {
        self.config.join("brands")
    }

    pub fn from_environment() -> Result<Self, String> {
        Self::resolve(
            std::env::var_os("LOCALAPPDATA"),
            std::env::var_os("APPDATA"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_goes_under_the_product_folder() {
        let local = PathBuf::from("C:/Users/José Ação/AppData/Local");
        let roaming = PathBuf::from("C:/Users/José Ação/AppData/Roaming");
        let paths =
            AppPaths::resolve(Some(local.clone().into()), Some(roaming.clone().into())).unwrap();
        assert_eq!(paths.local, local.join("ParecerEdit"));
        assert_eq!(paths.config, roaming.join("ParecerEdit"));
        for dir in [&paths.cache, &paths.logs, &paths.webview] {
            assert!(dir.starts_with(&paths.local), "{dir:?}");
        }
    }

    #[test]
    fn a_missing_variable_is_an_error_not_another_folder() {
        let some = || Some(OsString::from("C:/x"));
        assert!(AppPaths::resolve(None, some())
            .unwrap_err()
            .contains("LOCALAPPDATA"));
        assert!(AppPaths::resolve(Some("".into()), some())
            .unwrap_err()
            .contains("LOCALAPPDATA"));
        assert!(AppPaths::resolve(some(), None)
            .unwrap_err()
            .contains("APPDATA"));
    }
}
