//! ParecerEdit desktop shell: Tauri commands, events, media protocol and window.

mod audio;
mod batch;
mod brand;
mod captions;
mod commands;
mod diagnostics;
mod dto;
mod edits;
mod effects;
mod frame;
mod interchange;
mod monitor;
mod paths;
mod preferences;
mod probe;
mod recent;
mod sequence;
mod settings;
mod state;
mod stream;
mod tracks;
mod transcription;
mod updater;

use std::path::Path;

use serde::Serialize;
use specta::Type;
use specta_typescript::Typescript;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_specta::{collect_commands, Builder};

use crate::paths::AppPaths;
use crate::state::AppState;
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
        commands::subscribe,
        commands::recent_projects,
        commands::default_project_dir,
        commands::create_project,
        commands::open_project,
        commands::current_project,
        commands::close_project,
        commands::project_settings,
        commands::rename_project,
        commands::import_paths,
        commands::prepare_asset,
        commands::set_voice_track,
        commands::relink_asset,
        commands::relink_from_folder,
        commands::tasks_snapshot,
        commands::cancel_task,
        commands::export_asset,
        commands::export_diagnostics,
        audio::audio_view,
        audio::set_audio_chain,
        audio::disable_audio_chain,
        audio::remove_external_audio,
        interchange::export_interchange,
        interchange::export_sequence_interchange,
        interchange::export_caption_video,
        interchange::sync_external_audio,
        brand::brand_kits,
        brand::create_brand_kit,
        brand::save_brand_kit,
        brand::delete_brand_kit,
        brand::import_brand_file,
        brand::remove_brand_file,
        brand::asset_brand,
        brand::apply_brand_kit,
        brand::remove_brand_kit,
        audio::render_voice_preview,
        batch::recipes,
        batch::save_recipe,
        batch::delete_recipe,
        batch::start_batch,
        batch::default_batch_folder,
        edits::edit_view,
        edits::suggest_cuts,
        edits::set_operation_state,
        edits::accept_all_cuts,
        edits::adjust_operation,
        edits::cut_range,
        edits::undo,
        edits::redo,
        edits::edit_history,
        sequence::sequence_view,
        sequence::sequence_preview,
        sequence::assemble_sequence,
        sequence::start_sequence,
        sequence::clear_sequence,
        sequence::insert_clip,
        sequence::move_clip,
        sequence::trim_clip,
        sequence::split_clip,
        sequence::set_transition,
        sequence::clear_transition,
        sequence::delete_clips,
        sequence::cut_sequence,
        sequence::undo_sequence,
        sequence::redo_sequence,
        sequence::sequence_format,
        sequence::set_sequence_format,
        sequence::export_sequence,
        transcription::models_view,
        transcription::select_model,
        transcription::download_model,
        transcription::import_model,
        transcription::remove_model,
        transcription::transcribe_asset,
        transcription::transcript_view,
        transcription::delete_words,
        transcription::restore_words,
        transcription::correct_word,
        transcription::replace_text,
        transcription::project_glossary,
        transcription::set_project_glossary,
        edits::waveform_window,
        captions::captions_view,
        effects::effects_library,
        effects::import_effect,
        effects::effects_view,
        effects::suggest_effects,
        effects::add_effect,
        effects::set_effect_state,
        effects::set_effect_enabled,
        effects::replace_effect_sound,
        effects::set_effect_volume,
        effects::set_effect_timing,
        effects::delete_effect,
        effects::mark_word,
        tracks::tracks_view,
        tracks::add_music,
        tracks::set_music_span,
        tracks::set_music_volume,
        tracks::set_music_fades,
        tracks::set_music_ducked,
        tracks::delete_music,
        tracks::set_ducking,
        tracks::adjust_duck_region,
        tracks::add_overlay,
        tracks::set_overlay_span,
        tracks::set_overlay_placement,
        tracks::delete_overlay,
        tracks::sequence_tracks_view,
        tracks::add_sequence_music,
        tracks::set_sequence_music_span,
        tracks::set_sequence_music_volume,
        tracks::set_sequence_music_fades,
        tracks::set_sequence_music_ducked,
        tracks::delete_sequence_music,
        tracks::add_sequence_image,
        tracks::add_sequence_text,
        tracks::set_sequence_overlay_span,
        tracks::set_sequence_overlay_placement,
        tracks::set_sequence_overlay_fades,
        tracks::set_sequence_overlay_text,
        tracks::delete_sequence_overlay,
        tracks::set_sequence_ducking,
        tracks::adjust_sequence_duck_region,
        frame::frame_view,
        frame::set_frame_format,
        frame::add_frame_hold,
        frame::set_frame_hold,
        frame::delete_frame_hold,
        frame::add_word_zoom,
        frame::set_word_zoom,
        frame::delete_word_zoom,
        frame::zoom_marked_words,
        frame::set_colour,
        frame::import_lut,
        captions::set_caption_template,
        captions::disable_captions,
        captions::edit_caption_blocks,
        captions::unpin_caption_block,
        captions::caption_templates,
        captions::caption_fonts,
        captions::import_caption_font,
        probe::probe_request,
        probe::preview_probe_report,
        probe::layout_probe_report,
        probe::flow_probe_report,
        probe::captions_probe_report,
        probe::sequence_probe_report,
        probe::stress_probe_journal,
        preferences::preferences_view,
        preferences::set_cache_limit,
        preferences::clear_cache,
        preferences::set_ffmpeg_folder,
        preferences::set_preferred_encoder,
        preferences::open_app_folder,
        updater::updater_view,
        updater::check_for_update,
        updater::install_update,
        commands::log_webview_error
    ])
}

/// Writes the TypeScript bindings for every command to `path`.
pub fn export_bindings(path: &Path) -> Result<(), String> {
    specta_builder()
        .export(Typescript::default(), path)
        .map_err(|error| error.to_string())
}

/// Creates the main window. It is built here and not in `tauri.conf.json` so
/// the WebView2 data goes under the product folder instead of a folder named
/// after the app identifier.
fn open_main_window(app: &tauri::AppHandle) -> tauri::Result<()> {
    let webview_data = app.state::<AppState>().paths.webview.clone();
    WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
        .title("ParecerEdit")
        .inner_size(1440.0, 900.0)
        .min_inner_size(1100.0, 700.0)
        .data_directory(webview_data)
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

/// Texts of the interface, for the one message shown before there is a webview.
const CATALOGUE: &str = include_str!("../../src/i18n/locales/pt-BR.json");

/// What to tell the user when the app cannot start: the sentence from the
/// catalogue followed by the technical cause.
pub fn startup_failure_message(error: &dyn std::error::Error) -> String {
    let catalogue: serde_json::Value = serde_json::from_str(CATALOGUE).unwrap_or_default();
    let text = |pointer: &str| {
        catalogue
            .pointer(pointer)
            .and_then(|value| value.as_str())
            .unwrap_or_default()
    };
    let detail = text("/errors/detail").replace("{{detail}}", &error.to_string());
    format!(
        "{}

{detail}",
        text("/errors/startup")
    )
}

/// The FFmpeg installed with the program: a `ffmpeg` folder next to it.
pub(crate) fn bundled_ffmpeg() -> Option<std::path::PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("ffmpeg")))
}

/// Starts the application and blocks until the last window closes.
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let paths = AppPaths::from_environment()?;
    // GPU drivers keep their caches with the other derived data, not in
    // `%APPDATA%` (invariant 7).
    ae_media::set_driver_cache_dir(paths.cache.join("gpu-driver"));
    // Dropping the guard flushes the log file.
    let mut log_guard = Some(diagnostics::init_logging(&paths.logs)?);
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "starting");
    // A release build has no console: a panic anywhere goes to the log.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!(%info, "panic");
        default_hook(info);
    }));

    let preferences = settings::load(&paths.config.join("settings.json"));
    let tools = ae_media::locate_tools(
        preferences
            .ffmpeg_folder
            .as_deref()
            .map(std::path::Path::new),
        bundled_ffmpeg().as_deref(),
    );
    tracing::info!(ffmpeg = %tools.ffmpeg.display(), origin = ?tools.origin, "FFmpeg");
    if let Some(skipped) = &tools.skipped {
        tracing::warn!(%skipped, "the FFmpeg folder of the settings was skipped");
    }
    // The least recently used files go before any task can use the cache.
    let limit = preferences
        .cache_limit_gb
        .map_or(ae_store::DEFAULT_CACHE_LIMIT, |gb| u64::from(gb) << 30);
    match ae_store::prune_cache(&paths.cache, limit) {
        Ok(removed) if removed.files > 0 => {
            tracing::info!(files = removed.files, bytes = removed.bytes, "cache pruned");
        }
        Ok(_) => {}
        Err(error) => tracing::warn!(%error, "the cache could not be pruned"),
    }

    let context = tauri::generate_context!();
    // The updater plugin refuses to start without a public key: a build with
    // none does not offer updates (docs/adr/0016, item 16).
    let updates = updater::configured(context.config());
    let builder = specta_builder();
    let mut app = tauri::Builder::default().plugin(tauri_plugin_dialog::init());
    if updates {
        app = app.plugin(tauri_plugin_updater::Builder::new().build());
    }
    let built = app
        .manage(updater::UpdaterReady(updates))
        .manage(MediaRegistry::default())
        .manage(AppState::new(paths, tools, preferences.encoder))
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
            // Finding the working encoders takes a few seconds: do it now, in
            // the background, so the first proxy does not wait for it.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                handle.state::<AppState>().encoders();
            });
            Ok(())
        })
        .build(context);
    let app = match built {
        Ok(app) => app,
        Err(error) => {
            tracing::error!(%error, "the app could not start");
            return Err(error.into());
        }
    };
    // The event loop ends the process without returning, so the log is
    // closed here and not after `run`.
    app.run(move |_app, event| {
        if let tauri::RunEvent::Exit = event {
            tracing::info!("closed");
            drop(log_guard.take());
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::{export_bindings, startup_failure_message};

    #[test]
    fn the_startup_failure_message_comes_from_the_catalogue() {
        let error = std::io::Error::other("LOCALAPPDATA is not set");
        assert_eq!(
            startup_failure_message(&error),
            "O ParecerEdit não conseguiu iniciar.

Detalhe técnico: LOCALAPPDATA is not set"
        );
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
