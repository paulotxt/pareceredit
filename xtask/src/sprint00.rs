//! Acceptance measurements of Sprint 0 (docs/SPRINTS.md).

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use ae_media::{MediaError, RunningFfmpeg};
use ae_tasks::CancelToken;
use anyhow::{bail, Context, Result};

use crate::accept::Metric;

const PARENT_DEATH_ATTEMPTS: u32 = 20;
const CANCEL_ATTEMPTS: u32 = 5;

/// Endless real-time encode: stays alive until something kills it.
const LONG_RUN: [&str; 10] = [
    "-re",
    "-f",
    "lavfi",
    "-i",
    "testsrc2=size=320x240:rate=30",
    "-t",
    "600",
    "-f",
    "null",
    "-",
];

pub fn measure(_root: &Path) -> Result<Vec<Metric>> {
    Ok(vec![cancel_latency()?, parent_death()?])
}

/// Hidden `xtask __ffmpeg-host` command: plays the role of the app. Starts
/// FFmpeg through `ae-media`, prints its pid and then hangs until killed.
pub fn ffmpeg_host() -> Result<()> {
    let ffmpeg = RunningFfmpeg::spawn(Path::new("ffmpeg"), LONG_RUN)?;
    println!("{}", ffmpeg.id());
    loop {
        thread::sleep(Duration::from_secs(60));
    }
}

fn process_is_alive(pid: u32) -> Result<bool> {
    let output = Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
        .output()
        .context("failed to run tasklist")?;
    Ok(String::from_utf8_lossy(&output.stdout).contains(&format!("\"{pid}\"")))
}

fn wait_until_dead(pid: u32, limit: Duration) -> Result<bool> {
    let started = Instant::now();
    while started.elapsed() < limit {
        if !process_is_alive(pid)? {
            return Ok(true);
        }
        thread::sleep(Duration::from_millis(50));
    }
    Ok(false)
}

/// S0-A7, first half: time from the cancel request until FFmpeg is gone.
fn cancel_latency() -> Result<Metric> {
    let mut worst = Duration::ZERO;
    for _ in 0..CANCEL_ATTEMPTS {
        let ffmpeg = RunningFfmpeg::spawn(Path::new("ffmpeg"), LONG_RUN)?;
        let pid = ffmpeg.id();
        let cancel = CancelToken::new();
        let mut cancelled_at = None;
        let result = ffmpeg.wait(&cancel, |_| {
            if cancelled_at.is_none() {
                cancel.cancel();
                cancelled_at = Some(Instant::now());
            }
        });
        if !matches!(result, Err(MediaError::Cancelled)) {
            bail!("expected a cancelled run, got {result:?}");
        }
        let elapsed = cancelled_at
            .context("ffmpeg never reported progress")?
            .elapsed();
        if process_is_alive(pid)? {
            bail!("ffmpeg {pid} is still alive after the cancelled wait returned");
        }
        worst = worst.max(elapsed);
    }
    Ok(Metric {
        id: "S0-A7a".into(),
        description: format!("worst cancel latency over {CANCEL_ATTEMPTS} runs"),
        value: worst.as_secs_f64(),
        unit: "s".into(),
        target: "<= 1".into(),
        pass: worst <= Duration::from_secs(1),
        note: None,
    })
}

/// S0-A7, second half: kill the host process and check that FFmpeg dies too.
fn parent_death() -> Result<Metric> {
    let host = std::env::current_exe().context("failed to locate the xtask executable")?;
    let mut died = 0u32;
    for attempt in 1..=PARENT_DEATH_ATTEMPTS {
        let mut child = Command::new(&host)
            .arg("__ffmpeg-host")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("failed to start the ffmpeg host")?;
        let stdout = child.stdout.take().context("host stdout is missing")?;
        let mut line = String::new();
        BufReader::new(stdout).read_line(&mut line)?;
        let pid: u32 = match line.trim().parse() {
            Ok(pid) => pid,
            Err(_) => {
                let _ = child.kill();
                bail!("attempt {attempt}: the host did not print the ffmpeg pid (got `{line}`)");
            }
        };
        if !process_is_alive(pid)? {
            let _ = child.kill();
            bail!("attempt {attempt}: ffmpeg {pid} was not running before the kill");
        }

        // TerminateProcess: the host gets no chance to clean up, like a crash.
        child.kill().context("failed to kill the host")?;
        child.wait()?;
        if wait_until_dead(pid, Duration::from_secs(3))? {
            died += 1;
        } else {
            // Do not leave a stray encoder running after a failed attempt.
            let _ = Command::new("taskkill")
                .args(["/F", "/PID", &pid.to_string()])
                .output();
        }
    }
    Ok(Metric {
        id: "S0-A7b".into(),
        description: "ffmpeg died with its killed parent".into(),
        value: f64::from(died),
        unit: format!("of {PARENT_DEATH_ATTEMPTS}"),
        target: format!("= {PARENT_DEATH_ATTEMPTS}"),
        pass: died == PARENT_DEATH_ATTEMPTS,
        note: None,
    })
}
