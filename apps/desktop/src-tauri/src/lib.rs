//! ParecerEdit desktop shell: Tauri commands, events, media protocol and window.

use std::path::Path;

use serde::Serialize;
use specta::Type;
use specta_typescript::Typescript;
use tauri_specta::{collect_commands, Builder};

/// Product name and version shown in the interface.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub name: String,
    pub version: String,
}

/// Returns the product name and version of the running build.
#[tauri::command]
fn app_info(app: tauri::AppHandle) -> AppInfo {
    let package = app.package_info();
    AppInfo {
        name: package.name.clone(),
        version: package.version.to_string(),
    }
}

/// Single registry of commands: the invoke handler and the TypeScript
/// bindings are both derived from it, so they cannot drift apart.
fn specta_builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new().commands(collect_commands![app_info])
}

/// Writes the TypeScript bindings for every command to `path`.
pub fn export_bindings(path: &Path) -> Result<(), String> {
    specta_builder()
        .export(Typescript::default(), path)
        .map_err(|error| error.to_string())
}

/// Starts the application and blocks until the last window closes.
pub fn run() -> tauri::Result<()> {
    let builder = specta_builder();
    tauri::Builder::default()
        .invoke_handler(builder.invoke_handler())
        .run(tauri::generate_context!())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::export_bindings;

    fn committed_bindings() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../src/bindings.ts")
    }

    /// Fails when `apps/desktop/src/bindings.ts` no longer matches the Rust
    /// commands. Run with `UPDATE_BINDINGS=1` to regenerate the file.
    #[test]
    fn bindings_are_up_to_date() {
        let committed = committed_bindings();
        if std::env::var_os("UPDATE_BINDINGS").is_some() {
            export_bindings(&committed).unwrap();
            return;
        }
        let fresh = std::env::temp_dir().join(format!("bindings-{}.ts", std::process::id()));
        export_bindings(&fresh).unwrap();
        let expected = fs::read_to_string(&fresh).unwrap().replace("\r\n", "\n");
        let _ = fs::remove_file(&fresh);
        let actual = fs::read_to_string(&committed)
            .unwrap_or_default()
            .replace("\r\n", "\n");
        assert!(
            expected == actual,
            "bindings.ts is out of date; run: \
             UPDATE_BINDINGS=1 cargo test -p pareceredit-desktop bindings_are_up_to_date"
        );
    }
}
