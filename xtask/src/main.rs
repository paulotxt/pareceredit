//! Project automation: doctor, verify, accept and fixtures.

mod accept;
mod doctor;
mod fixtures;
mod sprint00;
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
  fixtures [--force]     generate the synthetic test media and its ground truth";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("doctor") => doctor::run(),
        Some("verify") => verify::run(args.iter().any(|a| a == "--quick")),
        Some("accept") => accept::run(&args[1..]),
        // Internal: used by `accept` to test that ffmpeg dies with its parent.
        Some("__ffmpeg-host") => sprint00::ffmpeg_host(),
        Some("fixtures") => fixtures::run(args.iter().any(|a| a == "--force")),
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
