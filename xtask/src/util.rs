//! Small process and path helpers shared by the xtask commands.

use std::ffi::{OsStr, OsString};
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

/// `path_var` without the entries that point inside `target_dir`.
fn without_build_dirs(path_var: &OsStr, target_dir: &Path) -> Option<OsString> {
    let kept = std::env::split_paths(path_var).filter(|entry| !entry.starts_with(target_dir));
    std::env::join_paths(kept).ok()
}

/// Removes cargo's build directories from this process's PATH.
///
/// `cargo run` prepends every native link-search directory of the dependency
/// graph to PATH, and whisper-rs-sys alone registers over a hundred. The
/// result is around 14 000 characters, and `cmd.exe` and the pnpm launcher
/// stop finding programs when PATH is longer than about 8 000. Nothing this
/// tool starts needs those directories.
///
/// Call once at the start of `main`, before any thread exists.
pub fn trim_path() {
    let trimmed = std::env::var_os("PATH")
        .and_then(|path_var| without_build_dirs(&path_var, &repo_root().join("target")));
    if let Some(trimmed) = trimmed {
        std::env::set_var("PATH", trimmed);
    }
}

/// Full path of `program` found in `path_var`, trying the Windows script and
/// executable extensions.
fn find_in(path_var: &OsStr, program: &str) -> Option<PathBuf> {
    std::env::split_paths(path_var)
        .flat_map(|dir| ["cmd", "exe"].map(|extension| dir.join(format!("{program}.{extension}"))))
        .find(|candidate| candidate.is_file())
}

/// Builds a command for a tool that may be a `.cmd` shim on Windows (pnpm, npm).
///
/// The program is located here instead of through `cmd /C <name>`, so the
/// lookup does not depend on how much of a long PATH `cmd.exe` searches.
pub fn shim(program: &str) -> Command {
    let found = if cfg!(windows) {
        std::env::var_os("PATH").and_then(|path_var| find_in(&path_var, program))
    } else {
        None
    };
    Command::new(found.unwrap_or_else(|| PathBuf::from(program)))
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

/// Mean luma (0 to 255, limited-range 8-bit scale) of a video, sampled twice
/// per second. `input` holds the FFmpeg input arguments, for example
/// `["-i", path]` or `["-f", "lavfi", "-t", "15", "-i", "testsrc2"]`.
pub fn mean_luma(input: &[OsString]) -> Result<f64> {
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-v", "error", "-nostdin"])
        .args(input)
        .args([
            "-vf",
            "fps=2,scale=320:180,format=yuv420p,signalstats,\
             metadata=print:key=lavfi.signalstats.YAVG:file=-",
            "-f",
            "null",
            "-",
        ])
        .output()
        .context("failed to start ffmpeg")?;
    if !output.status.success() {
        anyhow::bail!(
            "luma measurement failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let values: Vec<f64> = text
        .lines()
        .filter_map(|line| line.trim().strip_prefix("lavfi.signalstats.YAVG="))
        .filter_map(|value| value.parse().ok())
        .collect();
    if values.is_empty() {
        anyhow::bail!("luma measurement produced no frames");
    }
    Ok(values.iter().sum::<f64>() / values.len() as f64)
}
#[cfg(test)]
mod tests {
    use std::fs;

    use std::path::Path;

    use super::{find_in, without_build_dirs};

    #[test]
    fn drops_only_the_build_directories() {
        let target = Path::new("C:/repo/target");
        let entries = [
            "C:/repo/target/debug/build/whisper-rs-sys/abc/out/build",
            "C:/Windows/system32",
            "C:/repo/target/debug/deps",
            "C:/repo/targets-are-not-target",
        ];
        let path_var = std::env::join_paths(entries).unwrap();
        let trimmed = without_build_dirs(&path_var, target).unwrap();
        let kept: Vec<_> = std::env::split_paths(&trimmed).collect();
        assert_eq!(
            kept,
            [
                Path::new("C:/Windows/system32"),
                Path::new("C:/repo/targets-are-not-target")
            ]
        );
    }

    #[test]
    fn finds_a_script_at_the_end_of_a_very_long_path() {
        let dir = std::env::temp_dir().join(format!("xtask-shim-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("some-tool.cmd"), "@echo off\n").unwrap();

        // Longer than what cmd.exe searches.
        let mut entries: Vec<_> = (0..200)
            .map(|index| dir.join(format!("missing-directory-number-{index}")))
            .collect();
        entries.push(dir.clone());
        let path_var = std::env::join_paths(entries).unwrap();
        assert!(path_var.len() > 4096);

        assert_eq!(
            find_in(&path_var, "some-tool"),
            Some(dir.join("some-tool.cmd"))
        );
        assert_eq!(find_in(&path_var, "another-tool"), None);
        fs::remove_dir_all(&dir).unwrap();
    }
}
