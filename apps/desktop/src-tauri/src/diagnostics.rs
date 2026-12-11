//! Log files and the diagnostics report.

use std::path::{Path, PathBuf};

use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::fmt::writer::MakeWriterExt;

/// Days of log files kept.
const LOG_FILES_KEPT: usize = 7;
/// Log lines copied into a diagnostics report.
const REPORT_LOG_LINES: usize = 400;

/// Starts writing logs to one file per day in `dir`. Keep the returned guard
/// alive: dropping it flushes and stops the writer.
pub fn init_logging(dir: &Path) -> Result<WorkerGuard, String> {
    std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    let appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("pareceredit")
        .filename_suffix("log")
        .max_log_files(LOG_FILES_KEPT)
        .build(dir)
        .map_err(|error| error.to_string())?;
    let (file, guard) = tracing_appender::non_blocking(appender);
    let level = tracing::Level::INFO;
    let installed = if cfg!(debug_assertions) {
        tracing_subscriber::fmt()
            .with_max_level(level)
            .with_ansi(false)
            .with_writer(file.and(std::io::stderr))
            .try_init()
    } else {
        tracing_subscriber::fmt()
            .with_max_level(level)
            .with_ansi(false)
            .with_writer(file)
            .try_init()
    };
    installed.map_err(|error| error.to_string())?;
    Ok(guard)
}

/// The last `limit` lines of the log files in `dir`, oldest first. What
/// cannot be read is said in the lines, so the report is never silently
/// short.
fn tail_logs(dir: &Path, limit: usize) -> Vec<String> {
    let mut problems: Vec<String> = Vec::new();
    let mut files: Vec<PathBuf> = match std::fs::read_dir(dir) {
        Ok(entries) => entries
            .filter_map(|entry| match entry {
                Ok(entry) => Some(entry.path()),
                Err(error) => {
                    problems.push(format!("(a log file could not be listed: {error})"));
                    None
                }
            })
            .collect(),
        Err(error) => {
            problems.push(format!("(the log folder could not be read: {error})"));
            Vec::new()
        }
    };
    files.retain(|path| path.extension().is_some_and(|extension| extension == "log"));
    // The date is part of the name, so the names sort by time.
    files.sort();
    let mut lines: Vec<String> = Vec::new();
    for file in files.iter().rev() {
        let bytes = std::fs::read(file).unwrap_or_else(|error| {
            problems.push(format!("({} could not be read: {error})", file.display()));
            Vec::new()
        });
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let mut chunk: Vec<String> = text.lines().map(str::to_owned).collect();
        chunk.append(&mut lines);
        lines = chunk;
        if lines.len() >= limit {
            break;
        }
    }
    let mut tail = lines.split_off(lines.len().saturating_sub(limit));
    tail.extend(problems);
    tail
}

/// `YYYY-MM-DD HH:MM:SS` (UTC) for milliseconds since the Unix epoch.
fn utc_timestamp(epoch_ms: i64) -> String {
    let seconds = epoch_ms.div_euclid(1000);
    let (days, rest) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    // Civil date from a day count (Howard Hinnant's algorithm).
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

/// Facts that go at the top of a diagnostics report.
pub struct ReportHeader<'a> {
    pub app_version: &'a str,
    pub os: &'a str,
    pub cores: usize,
    pub ffmpeg: Option<&'a str>,
    pub encoders: &'a [&'a str],
    pub now_ms: i64,
}

/// Text report for support: environment facts plus the end of the logs.
///
/// `home` (the user's profile folder) is replaced by a placeholder wherever
/// it appears, so the report does not carry the account name in every path.
/// File names of imported media do appear in the logs and stay in the report:
/// the user sees the file before sending it.
pub fn build_report(header: &ReportHeader<'_>, logs_dir: &Path, home: Option<&str>) -> String {
    let mut report = format!(
        "ParecerEdit diagnostics\n\
         generated (UTC): {}\n\
         app version: {}\n\
         system: {}\n\
         logical cores: {}\n\
         ffmpeg: {}\n\
         working H.264 encoders: {}\n\
         \n\
         ---- last log lines ----\n",
        utc_timestamp(header.now_ms),
        header.app_version,
        header.os,
        header.cores,
        header.ffmpeg.unwrap_or("not found"),
        if header.encoders.is_empty() {
            "none".to_owned()
        } else {
            header.encoders.join(", ")
        },
    );
    for line in tail_logs(logs_dir, REPORT_LOG_LINES) {
        report.push_str(&line);
        report.push('\n');
    }
    match home.filter(|home| home.len() > 3) {
        Some(home) => report
            .replace(home, "%USERPROFILE%")
            .replace(&home.replace('\\', "/"), "%USERPROFILE%"),
        None => report,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_are_utc_civil_dates() {
        assert_eq!(utc_timestamp(0), "1970-01-01 00:00:00");
        assert_eq!(utc_timestamp(951_782_400_000), "2000-02-29 00:00:00");
        assert_eq!(utc_timestamp(1_796_774_399_000), "2026-12-08 23:59:59");
        assert_eq!(utc_timestamp(1_796_774_400_000), "2026-12-09 00:00:00");
        assert_eq!(utc_timestamp(-1_000), "1969-12-31 23:59:59");
    }

    fn logs(name: &str, files: &[(&str, String)]) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("pareceredit-diag-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (file, content) in files {
            std::fs::write(dir.join(file), content).unwrap();
        }
        dir
    }

    #[test]
    fn tail_spans_files_in_date_order() {
        let numbered = |prefix: &str, count: usize| -> String {
            (0..count)
                .map(|index| format!("{prefix}{index}\n"))
                .collect()
        };
        let dir = logs(
            "tail",
            &[
                ("pareceredit.2026-12-08.log", numbered("old", 5)),
                ("pareceredit.2026-12-09.log", numbered("new", 3)),
                ("notes.txt", "ignored\n".to_owned()),
            ],
        );
        assert_eq!(tail_logs(&dir, 4), ["old4", "new0", "new1", "new2"]);
        assert_eq!(tail_logs(&dir, 100).len(), 8);
        // A folder that cannot be read is said in the report, not left out.
        let missing = tail_logs(&dir.join("missing"), 10);
        assert_eq!(missing.len(), 1);
        assert!(
            missing[0].contains("the log folder could not be read"),
            "{missing:?}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn report_has_the_facts_and_hides_the_profile_folder() {
        let dir = logs(
            "report",
            &[(
                "pareceredit.2026-12-09.log",
                "INFO imported C:\\Users\\Ana Lúcia\\Videos\\a.mp4\nWARN x C:/Users/Ana Lúcia/b.mp4\n".to_owned(),
            )],
        );
        let header = ReportHeader {
            app_version: "0.1.0",
            os: "Windows 10",
            cores: 8,
            ffmpeg: Some("ffmpeg version 9.1"),
            encoders: &["h264_qsv", "h264_mf"],
            now_ms: 0,
        };
        let report = build_report(&header, &dir, Some("C:\\Users\\Ana Lúcia"));
        assert!(report.contains("app version: 0.1.0"));
        assert!(report.contains("working H.264 encoders: h264_qsv, h264_mf"));
        assert!(report.contains("INFO imported %USERPROFILE%\\Videos\\a.mp4"));
        assert!(report.contains("WARN x %USERPROFILE%/b.mp4"));
        assert!(!report.contains("Ana Lúcia"));

        let none = ReportHeader {
            ffmpeg: None,
            encoders: &[],
            ..header
        };
        let report = build_report(&none, &dir, None);
        assert!(report.contains("ffmpeg: not found") && report.contains("encoders: none"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
