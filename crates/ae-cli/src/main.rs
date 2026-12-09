//! Headless CLI built on the same core as the desktop app.
//!
//! Every command prints JSON on stdout (one object per line) and errors on
//! stderr, so scripts and the acceptance tests can read the result.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use ae_core::media::{MediaFlags, MediaInfo};
use ae_export::{export_unedited, ExportRequest};
use ae_media::{
    available_h264_encoders, classify, generate_proxy, probe, H264Encoder, ProxyRequest,
};
use ae_store::{fast_hash, NewAsset, ProjectStore};
use ae_tasks::CancelToken;
use anyhow::{bail, Context, Result};
use serde_json::json;

const USAGE: &str = "\
usage: ae <command>

commands:
  probe <file>...             streams and flags of each media file
  import <project> <file>...  add media files to a project, creating it if needed
  list <project>              media files stored in a project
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
    let [project, files @ ..] = args else {
        bail!("usage: ae import <project> <file>...");
    };
    if files.is_empty() {
        bail!("usage: ae import <project> <file>...");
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

    for file in files {
        let path = Path::new(file);
        let (info, flags) = inspect(path)?;
        let hash = fast_hash(path).with_context(|| format!("cannot read `{file}`"))?;
        let asset = store.add_asset(NewAsset {
            original_path: file,
            fast_hash: &hash,
            probe: &info,
            flags,
        })?;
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
