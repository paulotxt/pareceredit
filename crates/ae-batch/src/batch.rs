//! The batch: a recipe applied to many files without interaction, with a
//! report per file. A file that fails does not stop the others.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

use std::ffi::OsString;

use ae_core::media::MediaInfo;
use ae_core::project::MediaAsset;
use ae_core::time::Micros;
use ae_export::UpscaleReport;
use ae_media::{classify, expand_media_paths, probe, write_atomically, RunningFfmpeg};
use ae_store::{fast_hash, NewAsset, ProjectStore};
use ae_tasks::CancelToken;
use serde::{Deserialize, Serialize};

use crate::pipeline::{process_asset, BatchError, Environment, Failure};
use crate::recipe::Recipe;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileStatus {
    /// Edited, exported and validated.
    Done,
    Failed,
    /// Not finished: the batch was cancelled.
    Cancelled,
}

/// What happened to one file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileReport {
    pub input: PathBuf,
    pub status: FileStatus,
    /// The validated export, when there is one.
    pub output: Option<PathBuf>,
    /// Why it failed: the kind, for the user's message, and the detail.
    #[serde(default)]
    pub failure: Option<Failure>,
    pub error: Option<String>,
    /// Length of the export, in microseconds.
    pub duration_us: Option<i64>,
    pub encoder: Option<String>,
    pub subtitle_files: Vec<PathBuf>,
    /// Where the export enlarges the picture: the format, the zooms past
    /// the resolution available (ADR 0020, item 15).
    #[serde(default)]
    pub upscale: UpscaleReport,
    /// Time spent on the file, in seconds.
    pub seconds: f64,
}

/// What happened to the whole batch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatchReport {
    pub recipe: String,
    /// The project the batch keeps its edits in: it can be opened to adjust
    /// a file and export it again.
    pub project: PathBuf,
    /// Where this report is written as JSON.
    pub report: PathBuf,
    pub done: usize,
    pub failed: usize,
    pub cancelled: usize,
    pub files: Vec<FileReport>,
}

/// Finds `path` in the project, or imports it.
fn import(
    store: &ProjectStore,
    env: &Environment<'_>,
    path: &Path,
    cancel: &CancelToken,
) -> Result<MediaAsset, BatchError> {
    let file = path.to_string_lossy();
    if let Some(asset) = store
        .assets()?
        .into_iter()
        .find(|asset| asset.original_path.to_lowercase() == file.to_lowercase())
    {
        return Ok(asset);
    }
    let info = probe(env.ffprobe, path)?;
    check_complete(env, path, &info, cancel)?;
    let flags = classify(&info, path);
    let hash = fast_hash(path)?;
    Ok(store.add_asset(NewAsset {
        original_path: &file,
        fast_hash: &hash,
        probe: &info,
        flags,
    })?)
}

/// How much shorter than its stated duration a sound track may decode, in
/// microseconds: the last audio packet rarely ends exactly there.
const SHORT_TOLERANCE: i64 = 1_000_000;

/// Decodes the first sound track of `path` to the end, which takes seconds,
/// and fails when it stops well before the duration the container states: a
/// file cut short (an interrupted copy, a damaged card) would otherwise be
/// edited as if it were all silence after the break.
fn check_complete(
    env: &Environment<'_>,
    path: &Path,
    info: &MediaInfo,
    cancel: &CancelToken,
) -> Result<(), BatchError> {
    if info.audio.is_empty() {
        return Ok(());
    }
    let mut args: Vec<OsString> = vec!["-i".into(), path.into()];
    args.extend(["-map", "0:a:0", "-vn", "-f", "null", "-"].map(OsString::from));
    let mut reached = Micros::ZERO;
    RunningFfmpeg::spawn(env.ffmpeg, args)?.wait(cancel, |progress| {
        reached = reached.max(progress.out_time);
    })?;
    if reached.0 + SHORT_TOLERANCE < info.duration.0 {
        return Err(BatchError::Truncated {
            readable_s: reached.0 as f64 / 1e6,
            stated_s: info.duration.0 as f64 / 1e6,
        });
    }
    Ok(())
}

/// `<name> - <recipe>.mp4` in `folder`, or `<name> (2) - <recipe>.mp4` and
/// on when an earlier file of the same run took that name.
fn unique_output(folder: &Path, name: &str, recipe: &str, taken: &mut HashSet<String>) -> PathBuf {
    let mut copy = 1;
    loop {
        let file = if copy == 1 {
            format!("{name} - {recipe}.mp4")
        } else {
            format!("{name} ({copy}) - {recipe}.mp4")
        };
        if taken.insert(file.to_lowercase()) {
            return folder.join(file);
        }
        copy += 1;
    }
}

/// The text of `error` and of every error behind it.
pub fn describe(error: &BatchError) -> String {
    let mut text = error.to_string();
    let mut source = std::error::Error::source(error);
    while let Some(cause) = source {
        let cause = cause.to_string();
        if !text.contains(&cause) {
            text.push_str(": ");
            text.push_str(&cause);
        }
        source = cause_of(source);
    }
    text
}

fn cause_of<'a>(
    error: Option<&'a (dyn std::error::Error + 'static)>,
) -> Option<&'a (dyn std::error::Error + 'static)> {
    error.and_then(std::error::Error::source)
}

/// Applies `recipe` to every media file in `inputs` (files, or folders
/// searched like an import), exporting to `folder`.
///
/// The edits go into the project `<recipe> - lote.autoedit` in `folder`,
/// created on the first run and reused by the next ones; the report goes to
/// `<recipe> - relatório.json` next to it. Files already in `folder` are
/// left out, so a second run does not edit the exports of the first.
/// `on_file` hears about each file as it ends, with its index and the total.
pub fn run_batch(
    inputs: &[PathBuf],
    recipe: &Recipe,
    folder: &Path,
    env: &Environment<'_>,
    cancel: &CancelToken,
    mut on_file: impl FnMut(usize, usize, &FileReport),
) -> Result<BatchReport, BatchError> {
    std::fs::create_dir_all(folder)?;
    let resolved_folder = folder.canonicalize()?;
    let expanded = expand_media_paths(inputs);
    let files: Vec<PathBuf> = expanded
        .files
        .into_iter()
        .filter(|file| {
            file.canonicalize()
                .map_or(true, |file| !file.starts_with(&resolved_folder))
        })
        .collect();
    let stem = recipe.file_stem();
    let project = folder.join(format!("{stem} - lote.autoedit"));
    let mut store = if project.exists() {
        ProjectStore::open(&project)?
    } else {
        ProjectStore::create(&project, &recipe.name, env!("CARGO_PKG_VERSION"))?
    };

    let total = files.len() + expanded.unread.len();
    let mut reports = Vec::with_capacity(total);
    // A folder that cannot be read is a failure of the batch, told like a
    // file's, before the files.
    for (index, folder) in expanded.unread.iter().enumerate() {
        let report = FileReport {
            input: folder.path.clone(),
            status: FileStatus::Failed,
            output: None,
            failure: Some(Failure::Folder),
            error: Some(format!("the folder could not be read: {}", folder.reason)),
            duration_us: None,
            encoder: None,
            subtitle_files: Vec::new(),
            upscale: UpscaleReport::default(),
            seconds: 0.0,
        };
        on_file(index, total, &report);
        reports.push(report);
    }
    let offset = expanded.unread.len();
    // Outputs already given to a file of this run, lowercased as Windows
    // compares names: two inputs with the same name (in two folders, or as
    // .mp4 and .mov) must not export over each other.
    let mut taken: HashSet<String> = HashSet::new();
    for (index, input) in files.iter().enumerate() {
        let started = Instant::now();
        let mut report = FileReport {
            input: input.clone(),
            status: FileStatus::Cancelled,
            output: None,
            failure: None,
            error: None,
            duration_us: None,
            encoder: None,
            subtitle_files: Vec::new(),
            upscale: UpscaleReport::default(),
            seconds: 0.0,
        };
        if !cancel.is_cancelled() {
            let name = input
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default();
            let output = unique_output(folder, &name, &stem, &mut taken);
            let result = import(&store, env, input, cancel).and_then(|asset| {
                process_asset(
                    &mut store,
                    asset,
                    &recipe.steps,
                    Some((&output, recipe.export)),
                    env,
                    cancel,
                )
            });
            match result {
                Ok(processed) => {
                    if let Some(exported) = processed.exported {
                        report.duration_us = Some(exported.report.duration.0);
                        report.encoder = Some(exported.report.encoder.ffmpeg_name().to_owned());
                        report.output = Some(exported.output);
                        report.subtitle_files = exported.subtitle_files;
                        report.upscale = exported.report.upscale;
                    }
                    report.status = FileStatus::Done;
                }
                // Whatever the step, an error after a cancellation is the
                // cancellation.
                Err(_) if cancel.is_cancelled() => {}
                Err(error) => {
                    report.status = FileStatus::Failed;
                    report.failure = Some(error.failure());
                    report.error = Some(describe(&error));
                }
            }
        }
        report.seconds = started.elapsed().as_secs_f64();
        on_file(offset + index, total, &report);
        reports.push(report);
    }

    let count = |status: FileStatus| reports.iter().filter(|file| file.status == status).count();
    let summary = BatchReport {
        recipe: recipe.name.clone(),
        project,
        report: folder.join(format!("{stem} - relatório.json")),
        done: count(FileStatus::Done),
        failed: count(FileStatus::Failed),
        cancelled: count(FileStatus::Cancelled),
        files: reports,
    };
    let text = serde_json::to_string_pretty(&summary).map_err(std::io::Error::other)?;
    write_atomically(&summary.report, |part| -> Result<(), BatchError> {
        std::fs::write(part, text.as_bytes())?;
        Ok(())
    })?;
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_with_the_same_name_get_their_own_output() {
        let folder = Path::new("saida");
        let mut taken = HashSet::new();
        let first = unique_output(folder, "aula", "Podcast", &mut taken);
        let second = unique_output(folder, "Aula", "Podcast", &mut taken);
        let third = unique_output(folder, "aula", "Podcast", &mut taken);
        assert_eq!(first, folder.join("aula - Podcast.mp4"));
        assert_eq!(second, folder.join("Aula (2) - Podcast.mp4"));
        assert_eq!(third, folder.join("aula (3) - Podcast.mp4"));
    }
}
