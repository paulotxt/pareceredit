//! Project automation: doctor, verify, accept and fixtures.

mod accept;
mod doctor;
mod fixtures;
mod licenses;
mod memory;
mod sprint00;
mod sprint01;
mod sprint02;
mod sprint03;
mod sprint04;
mod sprint05;
mod sprint06;
mod sprint07;
mod sprint08;
mod sprint09;
mod sprint10;
mod sprint11;
mod sprint12;
mod sprint13;
mod sprint14;
mod sprint15;
mod sprint16;
mod sprint17;
mod sprint18;
mod upgrade;
mod util;
mod verify;
mod wer;

use std::process::ExitCode;

const USAGE: &str = "\
usage: cargo xtask <command>

commands:
  doctor                 print the environment and hardware profile and write docs/ambiente.md
  verify [--quick]       fmt, clippy, tests, frontend checks and cargo deny
  accept --sprint NN     measure the sprint acceptance criteria and write the metrics file
  fixtures [--force]     generate the synthetic test media and its ground truth
  licenses [--check]     write (or check) the full package list of THIRD_PARTY.md
  installer [--check]    build the NSIS installer; with --check, install it into
                         target/, open the app, import and export with the installed
                         CLI, and uninstall it (S6-A3)
  upgrade [--from 2.0]   install the old version into target/, make a project with it,
                         install this version over it and check what was kept
                         (from 1.0: S11-A2; from 2.0: R21-A1)";

fn main() -> ExitCode {
    util::trim_path();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("doctor") => doctor::run(),
        Some("verify") => verify::run(args.iter().any(|a| a == "--quick")),
        Some("accept") => accept::run(&args[1..]),
        // Internal: used by `accept` to test that ffmpeg dies with its parent.
        Some("__ffmpeg-host") => sprint00::ffmpeg_host(),
        Some("fixtures") => fixtures::run(args.iter().any(|a| a == "--force")),
        Some("installer") => {
            sprint06::installer(&util::repo_root(), args.iter().any(|a| a == "--check"))
        }
        Some("upgrade") => {
            let from = args
                .iter()
                .position(|a| a == "--from")
                .and_then(|i| args.get(i + 1))
                .map_or("2.0", String::as_str);
            upgrade::run_from(&util::repo_root(), from)
        }
        Some("licenses") => licenses::run(&util::repo_root(), args.iter().any(|a| a == "--check")),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    /// Criterion S0-A9: ADRs 0001 to 0008 exist and have every section.
    #[test]
    fn sprint_zero_adrs_are_complete() {
        let dir = crate::util::repo_root().join("docs/adr");
        for number in 1..=8 {
            let prefix = format!("{number:04}-");
            let path = fs::read_dir(&dir)
                .unwrap()
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .find(|path| {
                    path.file_name()
                        .is_some_and(|name| name.to_string_lossy().starts_with(&prefix))
                })
                .unwrap_or_else(|| panic!("ADR {prefix} is missing"));
            let text = fs::read_to_string(&path).unwrap();
            for section in [
                "## Contexto",
                "## Decisão",
                "## Alternativas consideradas",
                "## Consequências",
            ] {
                assert!(
                    text.contains(section),
                    "{} lacks `{section}`",
                    path.display()
                );
            }
        }
    }
}
