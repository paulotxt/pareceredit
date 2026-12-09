//! ParecerEdit desktop shell: Tauri commands, events, media protocol and window.

mod probe;
mod stream;

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde::Serialize;
use specta::Type;
use specta_typescript::Typescript;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_specta::{collect_commands, Builder};

use crate::stream::MediaRegistry;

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
    Builder::<tauri::Wry>::new().commands(collect_commands![
        app_info,
        probe::probe_request,
        probe::preview_probe_report,
        probe::layout_probe_report
    ])
}

/// Writes the TypeScript bindings for every command to `path`.
pub fn export_bindings(path: &Path) -> Result<(), String> {
    specta_builder()
        .export(Typescript::default(), path)
        .map_err(|error| error.to_string())
}

/// Folder for cache, proxies, models, logs and browser data, given the value
/// of `%LOCALAPPDATA%` (docs/ESPECIFICACAO.md section 3.2). `None` when the
/// variable is missing.
fn local_data_dir(local_app_data: Option<OsString>) -> Option<PathBuf> {
    local_app_data
        .filter(|value| !value.is_empty())
        .map(|base| PathBuf::from(base).join("ParecerEdit"))
}

/// Creates the main window. It is built here and not in `tauri.conf.json` so
/// the WebView2 data goes under the product folder instead of a folder named
/// after the app identifier.
fn open_main_window(app: &tauri::AppHandle) -> tauri::Result<()> {
    let data = match local_data_dir(std::env::var_os("LOCALAPPDATA")) {
        Some(dir) => dir,
        None => app.path().app_local_data_dir()?,
    };
    WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
        .title("ParecerEdit")
        .inner_size(1440.0, 900.0)
        .min_inner_size(1100.0, 700.0)
        .data_directory(data.join("webview"))
        // Playback is started by shortcuts and by commands from Rust, which
        // the browser does not count as user gestures. The first group of
        // flags is Tauri's own default, which setting this option replaces.
        .additional_browser_args(
            "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
             --autoplay-policy=no-user-gesture-required",
        )
        .build()?;
    Ok(())
}

/// Starts the application and blocks until the last window closes.
pub fn run() -> tauri::Result<()> {
    let builder = specta_builder();
    tauri::Builder::default()
        .manage(MediaRegistry::default())
        .register_asynchronous_uri_scheme_protocol(stream::SCHEME, |context, request, responder| {
            let app = context.app_handle().clone();
            // File reads happen on the blocking pool, never on the UI thread.
            tauri::async_runtime::spawn_blocking(move || {
                responder.respond(stream::respond(&app.state::<MediaRegistry>(), &request));
            });
        })
        .invoke_handler(builder.invoke_handler())
        .setup(|app| {
            probe::setup(app.handle());
            open_main_window(app.handle())?;
            Ok(())
        })
        .run(tauri::generate_context!())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::{export_bindings, local_data_dir};

    #[test]
    fn data_goes_under_the_product_folder() {
        let base = PathBuf::from("C:/Users/José Ação/AppData/Local");
        assert_eq!(
            local_data_dir(Some(base.clone().into_os_string())),
            Some(base.join("ParecerEdit"))
        );
        assert_eq!(local_data_dir(None), None);
        assert_eq!(local_data_dir(Some("".into())), None);
    }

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
