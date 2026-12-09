//! Small process and path helpers shared by the xtask commands.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};

/// Repository root, derived from the xtask manifest location so the commands
/// work from any current directory.
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Builds a command for a tool that may be a `.cmd` shim on Windows (pnpm, npm).
pub fn shim(program: &str) -> Command {
    if cfg!(windows) {
        let mut command = Command::new("cmd");
        command.args(["/C", program]);
        command
    } else {
        Command::new(program)
    }
}

/// Runs a command and returns stdout followed by stderr, or `None` when the
/// program is missing or exits with an error.
pub fn capture(mut command: Command) -> Option<String> {
    let output = command.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    Some(text)
}

/// First non-empty line of a tool's version output.
pub fn first_line(program: &str, args: &[&str]) -> Option<String> {
    let mut command = Command::new(program);
    command.args(args);
    let text = capture(command)?;
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_owned)
}

/// Runs a PowerShell snippet with UTF-8 output and returns its stdout.
pub fn powershell(script: &str) -> Result<String> {
    let wrapped = format!(
        "$ErrorActionPreference='SilentlyContinue';\
         [Console]::OutputEncoding=[Text.Encoding]::UTF8;{script}"
    );
    let output = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &wrapped])
        .output()
        .context("failed to start powershell")?;
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}
