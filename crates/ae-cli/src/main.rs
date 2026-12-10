//! Headless CLI built on the same core as the desktop app.
//!
//! Every command prints JSON on stdout (one object per line) and errors on
//! stderr, so scripts and the acceptance tests can read the result.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use ae_analysis::{jobs, Job, Sources, VadParams, Versions};
use ae_core::analysis::AnalysisStatus;
use ae_core::media::{MediaFlags, MediaInfo};
use ae_core::ops::{OpKind, OpState};
use ae_core::project::MediaAsset;
use ae_cuts::{accept_all, detected, edits, subject, suggest_cuts, CutParams, Intensity};
use ae_export::{export_edited, export_unedited, Edits, ExportRequest};
use ae_media::{
    available_h264_encoders, classify, expand_media_paths, generate_proxy, probe, H264Encoder,
    ProxyRequest,
};
use ae_store::{fast_hash, NewAsset, ProjectStore};
use ae_tasks::CancelToken;
use anyhow::{bail, Context, Result};
use serde_json::json;

const USAGE: &str = "\
usage: ae <command>

commands:
  probe <file>...             streams and flags of each media file
  import <project> <path>...  add media files, or every media file of a folder, to a
                              project, creating it if needed
  list <project>              media files stored in a project
  operations <project>        cuts and other edits stored in a project
  analyses <project>          analyses recorded for the media files of a project
  process <project> --cuts <soft|balanced|dynamic> [--export <folder>] [--cache <folder>]
                              analyse every media file of a project, cut its silences
                              and, with --export, write the result of each one
  proxy <input> <output>      generate the editing proxy of a media file
  export <input> <output>     export a media file without edits and validate the result
  encoders                    H.264 encoders that work on this machine, best first
  version                     print the version";

/// Height of the editing proxy, the same the desktop app uses.
const PROXY_HEIGHT: u32 = 720;

/// FFmpeg and FFprobe are taken from the PATH, like in the desktop app.
fn ffmpeg() -> &'static Path {
    Path::new("ffmpeg")
}

fn ffprobe() -> &'static Path {
    Path::new("ffprobe")
}

fn inspect(path: &Path) -> Result<(MediaInfo, MediaFlags)> {
    let info =
        probe(ffprobe(), path).with_context(|| format!("cannot read `{}`", path.display()))?;
    let flags = classify(&info, path);
    Ok((info, flags))
}

fn working_encoders() -> Result<Vec<H264Encoder>> {
    let encoders = available_h264_encoders(ffmpeg());
    if encoders.is_empty() {
        bail!("no usable H.264 encoder was found in this FFmpeg");
    }
    Ok(encoders)
}

fn encoder_names(encoders: &[H264Encoder]) -> Vec<&'static str> {
    encoders
        .iter()
        .map(|encoder| encoder.ffmpeg_name())
        .collect()
}

fn probe_command(files: &[String]) -> Result<()> {
    if files.is_empty() {
        bail!("usage: ae probe <file>...");
    }
    for file in files {
        let (info, flags) = inspect(Path::new(file))?;
        println!("{}", json!({ "path": file, "info": info, "flags": flags }));
    }
    Ok(())
}

fn import_command(args: &[String]) -> Result<()> {
    let usage = "usage: ae import <project> <path>...";
    let [project, paths @ ..] = args else {
        bail!("{usage}");
    };
    if paths.is_empty() {
        bail!("{usage}");
    }
    // Folders are searched like in the app: recursively, media files only.
    let paths: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    let files = expand_media_paths(&paths);
    if files.is_empty() {
        bail!("no media file found in what was given");
    }
    let project = PathBuf::from(project);
    let store = if project.exists() {
        ProjectStore::open(&project)
    } else {
        let name = project
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        ProjectStore::create(&project, &name, env!("CARGO_PKG_VERSION"))
    }
    .with_context(|| format!("cannot open the project `{}`", project.display()))?;
    let mut known: Vec<String> = store
        .assets()?
        .into_iter()
        .map(|asset| asset.original_path.to_lowercase())
        .collect();

    for path in &files {
        let file = path.to_string_lossy();
        // As in the app, a file is in a project only once.
        if known.contains(&file.to_lowercase()) {
            eprintln!("skipped, already in the project: {file}");
            continue;
        }
        let (info, flags) = inspect(path)?;
        let hash = fast_hash(path).with_context(|| format!("cannot read `{file}`"))?;
        let asset = store.add_asset(NewAsset {
            original_path: &file,
            fast_hash: &hash,
            probe: &info,
            flags,
        })?;
        known.push(file.to_lowercase());
        println!(
            "{}",
            json!({ "id": asset.id, "path": file, "info": info, "flags": flags })
        );
    }
    Ok(())
}

fn list_command(args: &[String]) -> Result<()> {
    let [project] = args else {
        bail!("usage: ae list <project>");
    };
    let store = ProjectStore::open(Path::new(project))
        .with_context(|| format!("cannot open the project `{project}`"))?;
    for asset in store.assets()? {
        println!("{}", serde_json::to_string(&asset)?);
    }
    Ok(())
}

fn operations_command(args: &[String]) -> Result<()> {
    let [project] = args else {
        bail!("usage: ae operations <project>");
    };
    let store = ProjectStore::open(Path::new(project))
        .with_context(|| format!("cannot open the project `{project}`"))?;
    for operation in store.operations(None)? {
        println!("{}", serde_json::to_string(&operation)?);
    }
    Ok(())
}

fn analyses_command(args: &[String]) -> Result<()> {
    let [project] = args else {
        bail!("usage: ae analyses <project>");
    };
    let store = ProjectStore::open(Path::new(project))
        .with_context(|| format!("cannot open the project `{project}`"))?;
    for asset in store.assets()? {
        for record in store.analyses(asset.id)? {
            println!("{}", serde_json::to_string(&record)?);
        }
    }
    Ok(())
}

/// Value of `--name` in `args`, if the option is there.
fn option<'a>(args: &'a [String], name: &str) -> Result<Option<&'a str>> {
    match args.iter().position(|arg| arg == name) {
        None => Ok(None),
        Some(index) => match args.get(index + 1) {
            Some(value) => Ok(Some(value)),
            None => bail!("{name} needs a value"),
        },
    }
}

/// The cache the desktop app uses, so results are shared with it.
fn default_cache() -> Result<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .context("LOCALAPPDATA is not set: pass --cache <folder>")?;
    Ok(PathBuf::from(local).join("ParecerEdit").join("cache"))
}

/// Runs the analyses of `asset` that are not in the cache and records all of
/// them in the project. Returns the names of the ones that had to run.
fn analyse(store: &ProjectStore, asset: &MediaAsset, cache: &Path) -> Result<Vec<&'static str>> {
    let subject = subject(asset);
    let all = jobs(cache, &subject, &Versions::default());
    let pending: Vec<Job> = all.iter().filter(|job| !job.is_cached()).cloned().collect();
    if !pending.is_empty() {
        let original = Path::new(&asset.original_path);
        let sources = Sources {
            ffmpeg: ffmpeg(),
            original,
            picture: original,
            duration: asset.probe.duration,
        };
        ae_analysis::run(&pending, &subject, &sources, &CancelToken::new(), |_, _| {})
            .with_context(|| format!("cannot analyse `{}`", asset.original_path))?;
    }
    for job in &all {
        store.set_analysis(&job.record(asset.id, AnalysisStatus::Done))?;
    }
    Ok(pending.iter().map(|job| job.kind.as_str()).collect())
}

fn process_command(args: &[String]) -> Result<()> {
    let usage = "usage: ae process <project> --cuts <soft|balanced|dynamic> \
                 [--export <folder>] [--cache <folder>]";
    let Some(project) = args.first().filter(|arg| !arg.starts_with("--")) else {
        bail!("{usage}");
    };
    let intensity = match option(args, "--cuts")? {
        Some("soft") => Intensity::Soft,
        Some("balanced") => Intensity::Balanced,
        Some("dynamic") => Intensity::Dynamic,
        _ => bail!("{usage}"),
    };
    let cache = match option(args, "--cache")? {
        Some(folder) => PathBuf::from(folder),
        None => default_cache()?,
    };
    let export_to = option(args, "--export")?.map(PathBuf::from);
    let params = CutParams::preset(intensity);

    let mut store = ProjectStore::open(Path::new(project))
        .with_context(|| format!("cannot open the project `{project}`"))?;
    let encoders = match export_to {
        Some(_) => working_encoders()?,
        None => Vec::new(),
    };
    for asset in store.assets()? {
        let computed = analyse(&store, &asset, &cache)?;
        suggest_cuts(&mut store, &asset, &cache, &params)?;
        // Headless: there is nobody to review, so every suggestion is accepted.
        accept_all(&mut store, &asset)?;
        let (map, gains) = edits(&store, &asset)?;
        let (speech, breaths) = detected(&asset, &cache, &VadParams::default())?;
        let operations = store.operations(Some(asset.id))?;
        let count = |kind: OpKind| {
            operations
                .iter()
                .filter(|operation| operation.kind == kind && operation.state == OpState::Accepted)
                .count()
        };

        let mut exported = None;
        if let Some(folder) = &export_to {
            let input = Path::new(&asset.original_path);
            let stem = input.file_stem().unwrap_or_default().to_string_lossy();
            let output = folder.join(format!("{stem} - cortes.mp4"));
            let request = ExportRequest {
                ffmpeg: ffmpeg(),
                ffprobe: ffprobe(),
                input,
                output: &output,
                info: &asset.probe,
                flags: &asset.flags,
                voice_track: asset.voice_track,
                encoders: &encoders,
            };
            let edits = Edits {
                cuts: &map,
                gains: &gains,
            };
            let report = export_edited(&request, &edits, &CancelToken::new(), |_| {})
                .with_context(|| format!("cannot export `{}`", asset.original_path))?;
            exported = Some(json!({
                "output": output,
                "validated": true,
                "duration_us": report.duration,
                "encoder": report.encoder.ffmpeg_name(),
            }));
        }
        println!(
            "{}",
            json!({
                "id": asset.id,
                "path": asset.original_path,
                "analyses_computed": computed,
                "cuts": count(OpKind::Cut),
                "gains": count(OpKind::Volume),
                "speech": speech,
                "breaths": breaths,
                "cut_ranges": map.cuts(),
                "source_duration_us": map.source_duration(),
                "output_duration_us": map.output_duration(),
                "exported": exported,
            })
        );
    }
    Ok(())
}

fn proxy_command(args: &[String]) -> Result<()> {
    let [input, output] = args else {
        bail!("usage: ae proxy <input> <output>");
    };
    let (input, output) = (Path::new(input), Path::new(output));
    let (info, flags) = inspect(input)?;
    let encoders = working_encoders()?;
    let request = ProxyRequest {
        ffmpeg: ffmpeg(),
        input,
        output,
        info: &info,
        flags: &flags,
        voice_track: 0,
        encoders: &encoders,
        max_height: PROXY_HEIGHT,
    };
    let plan = generate_proxy(&request, &CancelToken::new(), |_| {})?;
    println!(
        "{}",
        json!({
            "output": output,
            "width": plan.width,
            "height": plan.height,
            "frame_rate": plan.frame_rate,
            "encoders": encoder_names(&encoders),
        })
    );
    Ok(())
}

fn export_command(args: &[String]) -> Result<()> {
    let [input, output] = args else {
        bail!("usage: ae export <input> <output>");
    };
    let (input, output) = (Path::new(input), Path::new(output));
    let (info, flags) = inspect(input)?;
    let encoders = working_encoders()?;
    let request = ExportRequest {
        ffmpeg: ffmpeg(),
        ffprobe: ffprobe(),
        input,
        output,
        info: &info,
        flags: &flags,
        voice_track: 0,
        encoders: &encoders,
    };
    let report = export_unedited(&request, &CancelToken::new(), |_| {})?;
    println!(
        "{}",
        json!({
            "output": output,
            "validated": true,
            "width": report.width,
            "height": report.height,
            "frame_rate": report.frame_rate,
            "duration_us": report.duration,
            "encoder": report.encoder.ffmpeg_name(),
        })
    );
    Ok(())
}

fn run(args: &[String]) -> Result<()> {
    let Some((command, rest)) = args.split_first() else {
        bail!("{USAGE}");
    };
    match command.as_str() {
        "probe" => probe_command(rest),
        "import" => import_command(rest),
        "list" => list_command(rest),
        "operations" => operations_command(rest),
        "analyses" => analyses_command(rest),
        "process" => process_command(rest),
        "proxy" => proxy_command(rest),
        "export" => export_command(rest),
        "encoders" => {
            println!("{}", json!(encoder_names(&working_encoders()?)));
            Ok(())
        }
        "version" | "--version" => {
            println!("ae {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        _ => bail!("{USAGE}"),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}
