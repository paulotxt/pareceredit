//! `cargo xtask verify`: every quality gate of the project in one command.

use std::fs::{self, File};
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::Instant;

use anyhow::{bail, Context, Result};

use crate::util::{repo_root, shim};

struct Step {
    name: &'static str,
    command: Command,
}

fn cargo(args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO"));
    command.args(args);
    command
}

fn pnpm(args: &[&str]) -> Command {
    let mut command = shim("pnpm");
    command.args(args);
    command
}

fn steps(quick: bool) -> Vec<Step> {
    let root = repo_root();
    let mut steps = vec![
        Step {
            name: "rustfmt",
            command: cargo(&["fmt", "--all", "--check"]),
        },
        Step {
            name: "clippy",
            command: cargo(&[
                "clippy",
                "--workspace",
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ]),
        },
        Step {
            name: "cargo test",
            command: cargo(&["test", "--workspace", "--no-fail-fast"]),
        },
    ];
    if root.join("apps/desktop/package.json").is_file() {
        steps.push(Step {
            name: "eslint",
            command: pnpm(&["-C", "apps/desktop", "run", "lint"]),
        });
        steps.push(Step {
            name: "typecheck",
            command: pnpm(&["-C", "apps/desktop", "run", "typecheck"]),
        });
        if !quick {
            steps.push(Step {
                name: "prettier",
                command: pnpm(&["-C", "apps/desktop", "run", "format:check"]),
            });
            steps.push(Step {
                name: "vitest",
                command: pnpm(&["-C", "apps/desktop", "run", "test"]),
            });
            steps.push(Step {
                name: "playwright",
                command: pnpm(&["-C", "apps/desktop", "run", "e2e"]),
            });
            steps.push(Step {
                name: "npm licenses",
                command: pnpm(&["-C", "apps/desktop", "run", "licenses:check"]),
            });
        }
    }
    if !quick {
        steps.push(Step {
            name: "cargo deny",
            command: cargo(&["deny", "check"]),
        });
        // This same program, which is built: THIRD_PARTY.md lists every
        // package that ships (S6-A4).
        let mut licenses = Command::new(std::env::current_exe().unwrap_or_else(|_| "xtask".into()));
        licenses.args(["licenses", "--check"]);
        steps.push(Step {
            name: "third-party list",
            command: licenses,
        });
    }
    steps
}

/// The `failures:` sections of a `cargo test` output (the panics of the
/// failed tests, one section per failed test binary), at most 200 lines.
fn failure_section(stdout: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut inside = false;
    for line in stdout.lines() {
        if line.trim() == "failures:" && !inside {
            inside = true;
        }
        if inside {
            if line.starts_with("test result:") {
                inside = false;
            } else {
                lines.push(line);
            }
        }
    }
    lines.truncate(200);
    lines
}

/// Runs every step even after a failure so one run reports all problems.
/// Full output goes to `logs/verify.log`; the console gets one line per step.
pub fn run(quick: bool) -> Result<()> {
    let root = repo_root();
    let log_dir = root.join("logs");
    fs::create_dir_all(&log_dir).context("failed to create logs/")?;
    let log_path = log_dir.join("verify.log");
    let mut log = File::create(&log_path).context("failed to create logs/verify.log")?;

    let mut failed = Vec::new();
    for mut step in steps(quick) {
        let started = Instant::now();
        let output = step
            .command
            .current_dir(&root)
            .stdin(Stdio::null())
            .output()
            .with_context(|| format!("failed to start step `{}`", step.name))?;
        writeln!(log, "===== {} =====", step.name)?;
        log.write_all(&output.stdout)?;
        log.write_all(&output.stderr)?;
        let seconds = started.elapsed().as_secs_f32();
        if output.status.success() {
            println!("[ok]   {} ({seconds:.1}s)", step.name);
        } else {
            println!("[FAIL] {} ({seconds:.1}s)", step.name);
            // The cause of a failed test is in the "failures:" section of
            // stdout, which the tail below would miss: the CI shows only
            // this console.
            let stdout = String::from_utf8_lossy(&output.stdout);
            for line in failure_section(&stdout) {
                println!("       {line}");
            }
            let text = stdout.into_owned() + &String::from_utf8_lossy(&output.stderr);
            let lines: Vec<&str> = text.lines().collect();
            for line in &lines[lines.len().saturating_sub(30)..] {
                println!("       {line}");
            }
            failed.push(step.name);
        }
    }

    let mode = if quick { "quick" } else { "full" };
    if failed.is_empty() {
        println!("verify ({mode}): all steps passed");
        Ok(())
    } else {
        bail!(
            "verify ({mode}) failed: {} (see {})",
            failed.join(", "),
            log_path.display()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_failures_of_a_test_run_are_found() {
        let stdout = "running 2 tests\ntest a ... ok\ntest b ... FAILED\n\nfailures:\n\n---- b stdout ----\nthread 'b' panicked at src/lib.rs:3:5:\nno encoder\n\nfailures:\n    b\n\ntest result: FAILED. 1 passed; 1 failed\n";
        let section = failure_section(stdout);
        assert_eq!(section.first(), Some(&"failures:"));
        assert!(section.contains(&"no encoder"));
        assert!(!section.iter().any(|line| line.starts_with("test result")));
        assert!(failure_section("test a ... ok\n").is_empty());
        let two = format!("{stdout}running 1 test\n\nfailures:\n\n---- c stdout ----\nslow cancel\n\ntest result: FAILED. 0 passed; 1 failed\n");
        let both = failure_section(&two);
        assert!(both.contains(&"no encoder") && both.contains(&"slow cancel"));
    }
}
