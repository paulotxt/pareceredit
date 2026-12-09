// Hides the console window in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;

fn main() -> ExitCode {
    match pareceredit_desktop::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("failed to run ParecerEdit: {error}");
            // A release build has no console: without this the app would just not open.
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title("ParecerEdit")
                .set_description(pareceredit_desktop::startup_failure_message(error.as_ref()))
                .show();
            ExitCode::FAILURE
        }
    }
}
