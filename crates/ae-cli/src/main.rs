//! Headless CLI built on the same core as the desktop app.
//!
//! Every command prints JSON on stdout (one object per line) and errors on
//! stderr, so scripts and the acceptance tests can read the result.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use ae_analysis::{jobs, Job, Sources, VadParams, Versions};
use ae_audio::chain::{AudioPreset, VoiceChain, DEFAULT_DENOISE_DB};
use ae_audio::{prepare_voice, PrepareRequest};
use ae_core::analysis::AnalysisStatus;
use ae_core::media::{MediaFlags, MediaInfo};
use ae_core::ops::{OpKind, OpState};
use ae_core::project::{MediaAsset, VoiceChoice};
use ae_core::time::Rational;
use ae_cuts::{
    accept_all, adopt_transcript, detected, edits, removed_words, subject, suggest_cuts,
    words_from, CutParams, Intensity,
};
use ae_export::{
    export_edited, export_unedited, write_subtitle_files, Edits, ExportPreset, ExportRequest,
    ExportSettings, Quality, Subtitles, Voice,
};
use ae_media::{
    available_h264_encoders, classify, expand_media_paths, generate_proxy, probe, H264Encoder,
    ProxyRequest,
};
use ae_store::{fast_hash, NewAsset, ProjectStore, TranscriptInfo};
use ae_tasks::CancelToken;
use ae_transcribe::{
    detect_hardware, identify, manifest, model, recommended, Audio, ModelStore, TranscribeOptions,
};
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
  transcript <project>        words of each transcribed media file of a project
  process <project> [--cuts <soft|balanced|dynamic>] [--transcribe] [--model <id>]
          [--captions <template>] [--fonts <folder>]
          [--audio <preset> [--denoise <dB>] [--loudness <LUFS>]]
          [--models <folder>] [--export <folder> [--export-preset <name>] [--fps <rate>]
          [--quality <0-51> | --bitrate <kbit/s>]] [--cache <folder>]
                              analyse every media file of a project; with --transcribe,
                              write down its words and look for fillers and repeated
                              takes; with --cuts, cut its silences and accept every
                              suggestion; with --captions, turn its subtitles on with a
                              template (minimalista, podcast, social-media, highlight,
                              cinematografico, institucional); with --audio, turn its
                              voice chain on with a preset (natural_voice, podcast,
                              interview, corporate, cinematic), noise reduction of up
                              to --denoise dB (default 20, 0 for none) and the
                              preset's loudness or --loudness; with --export, write the
                              result of each one, with the subtitles burnt in and as
                              SRT, VTT and ASS files
  models [--models <folder>]  transcription models: which exist, which are here and which
                              suits this machine
  models import <file> [--models <folder>]
                              copy a model file into the models folder, checking it
  proxy <input> <output>      generate the editing proxy of a media file
  export <input> <output> [--export-preset <name>] [--fps <rate>]
         [--quality <0-51> | --bitrate <kbit/s>]
                              export a media file without edits and validate the result;
                              presets: original, 1080p, 4k, vertical (1080x1920, the
                              middle of the picture), quick_test (540p)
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

/// The folder of the fonts imported in the desktop app.
fn fonts_folder(args: &[String]) -> Result<PathBuf> {
    if let Some(folder) = option(args, "--fonts")? {
        return Ok(PathBuf::from(folder));
    }
    let roaming = std::env::var_os("APPDATA")
        .filter(|value| !value.is_empty())
        .context("APPDATA is not set: pass --fonts <folder>")?;
    Ok(PathBuf::from(roaming).join("ParecerEdit").join("fonts"))
}

/// The models folder the desktop app uses.
fn default_models() -> Result<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .context("LOCALAPPDATA is not set: pass --models <folder>")?;
    Ok(PathBuf::from(local).join("ParecerEdit").join("models"))
}

fn models_folder(args: &[String]) -> Result<PathBuf> {
    match option(args, "--models")? {
        Some(folder) => Ok(PathBuf::from(folder)),
        None => default_models(),
    }
}

fn models_command(args: &[String]) -> Result<()> {
    let store = ModelStore::new(models_folder(args)?);
    if args.first().map(String::as_str) == Some("import") {
        let Some(file) = args.get(1).filter(|arg| !arg.starts_with("--")) else {
            bail!("usage: ae models import <file> [--models <folder>]");
        };
        let file = Path::new(file);
        let spec = identify(file)?
            .with_context(|| format!("`{}` is not one of the known models", file.display()))?;
        store.import(spec, file, &CancelToken::new(), |_, _| {})?;
        println!(
            "{}",
            json!({ "imported": spec.id, "path": store.path(spec) })
        );
        return Ok(());
    }
    let best = recommended(&detect_hardware())?;
    for spec in manifest()? {
        println!(
            "{}",
            json!({
                "id": spec.id,
                "size_bytes": spec.size_bytes,
                "installed": store.is_installed(spec),
                "recommended": spec.id == best.model.id,
            })
        );
    }
    Ok(())
}

fn transcript_command(args: &[String]) -> Result<()> {
    let [project] = args else {
        bail!("usage: ae transcript <project>");
    };
    let store = ProjectStore::open(Path::new(project))
        .with_context(|| format!("cannot open the project `{project}`"))?;
    for asset in store.assets()? {
        let Some(info) = store.transcript_info(asset.id)? else {
            continue;
        };
        let words = store.words(asset.id)?;
        let removed = removed_words(&words, &store.operations(Some(asset.id))?);
        let words: Vec<serde_json::Value> = words
            .iter()
            .zip(removed)
            .map(|(word, removed)| {
                json!({
                    "id": word.id,
                    "text": word.text,
                    "heard": word.heard,
                    "start": word.start,
                    "end": word.end,
                    "confidence": word.confidence,
                    "filler": word.is_filler,
                    "removed": removed,
                })
            })
            .collect();
        println!(
            "{}",
            json!({ "id": asset.id, "model": info.model, "words": words })
        );
    }
    Ok(())
}

/// Transcribes `asset` (or finds its transcript in the cache) and puts the
/// words in the project, with the fillers and takes as suggestions. Returns
/// the words.
fn transcribe_asset(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    cache: &Path,
    models: &ModelStore,
    model_id: Option<&str>,
) -> Result<Vec<ae_transcribe::HeardWord>> {
    let spec = match model_id {
        Some(id) => model(id)?,
        None => recommended(&detect_hardware())?.model,
    };
    if !models.is_installed(spec) {
        bail!(
            "the model {} is not in the models folder: run `ae models import <file>`",
            spec.id
        );
    }
    let (speech, _) = detected(asset, cache, &VadParams::default())?;
    let glossary: Vec<String> = store
        .setting("glossary")?
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default();
    let threads = std::thread::available_parallelism()
        .map_or(4, |count| count.get() / 2)
        .max(1);
    let options = TranscribeOptions {
        language: "pt".into(),
        glossary,
        threads: u16::try_from(threads).unwrap_or(4),
    };
    let job = ae_transcribe::Job {
        audio: Audio {
            ffmpeg: ffmpeg(),
            media: Path::new(&asset.original_path),
            track: asset.voice_track,
            duration: asset.probe.duration,
        },
        fast_hash: &asset.fast_hash,
        cache_root: cache,
        model: spec,
        models,
        // The CLI runs on the CPU: a GPU build is the app's (docs/adr/0013).
        use_gpu: false,
        options: &options,
    };
    let done = job
        .run(&speech, &CancelToken::new(), |_, _| {})
        .with_context(|| format!("cannot transcribe `{}`", asset.original_path))?;
    let words = done.transcript.words;
    let info = TranscriptInfo {
        model: spec.id.clone(),
        language: options.language.clone(),
        cache_key: done.cache_key,
    };
    let stored = words_from(
        asset,
        words
            .iter()
            .map(|word| (word.text.clone(), word.start, word.end, word.confidence)),
    );
    adopt_transcript(store, asset, info, stored, &speech)?;
    Ok(words)
}

/// With several audio tracks and no choice made yet, takes as the voice the
/// track with the most speech and records it in the project.
fn find_voice(store: &ProjectStore, asset: MediaAsset, cache: &Path) -> Result<MediaAsset> {
    let tracks = u32::try_from(asset.probe.audio.len()).unwrap_or(u32::MAX);
    if asset.voice_choice != VoiceChoice::Pending || tracks < 2 {
        return Ok(asset);
    }
    let original = Path::new(&asset.original_path);
    let sources = Sources {
        ffmpeg: ffmpeg(),
        original,
        picture: original,
        duration: asset.probe.duration,
    };
    let totals = ae_analysis::speech_per_track(
        cache,
        &asset.fast_hash,
        tracks,
        &sources,
        &CancelToken::new(),
        |_| {},
    )
    .with_context(|| format!("cannot listen to the tracks of `{}`", asset.original_path))?;
    let track = ae_analysis::most_speech(&totals).unwrap_or(0);
    store.set_voice_track(asset.id, track, VoiceChoice::Detected)?;
    Ok(MediaAsset {
        voice_track: track,
        voice_choice: VoiceChoice::Detected,
        ..asset
    })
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
    let usage = format!(
        "usage: ae process <project> [--cuts <soft|balanced|dynamic>] [--transcribe] \
         [--model <id>] [--captions <template>] [--fonts <folder>] [--models <folder>] \
         [--audio <preset> [--denoise <dB>] [--loudness <LUFS>]] \
         [--export <folder> {EXPORT_OPTIONS}] [--cache <folder>]"
    );
    let Some(project) = args.first().filter(|arg| !arg.starts_with("--")) else {
        bail!("{usage}");
    };
    let intensity = match option(args, "--cuts")? {
        Some("soft") => Some(Intensity::Soft),
        Some("balanced") => Some(Intensity::Balanced),
        Some("dynamic") => Some(Intensity::Dynamic),
        Some(_) => bail!("{usage}"),
        None => None,
    };
    let transcribe = args.iter().any(|arg| arg == "--transcribe");
    let template = match option(args, "--captions")? {
        Some(id) => Some(
            ae_subtitles::builtin_template(id)
                .with_context(|| format!("unknown subtitle template `{id}`\n{usage}"))?,
        ),
        None => None,
    };
    let chain = match option(args, "--audio")? {
        Some(name) => {
            let preset = AudioPreset::parse(name)
                .with_context(|| format!("unknown audio preset `{name}`\n{usage}"))?;
            let denoise_db = match option(args, "--denoise")? {
                Some(value) => value
                    .parse()
                    .with_context(|| format!("--denoise takes whole dB, not `{value}`"))?,
                None => DEFAULT_DENOISE_DB,
            };
            let target_lufs = match option(args, "--loudness")? {
                Some(value) => Some(
                    value
                        .parse()
                        .with_context(|| format!("--loudness takes LUFS, not `{value}`"))?,
                ),
                None => None,
            };
            Some(VoiceChain {
                preset,
                denoise_db,
                target_lufs,
            })
        }
        None if option(args, "--denoise")?.is_some() || option(args, "--loudness")?.is_some() => {
            bail!("--denoise and --loudness go with --audio\n{usage}")
        }
        None => None,
    };
    if intensity.is_none() && !transcribe && template.is_none() && chain.is_none() {
        bail!("{usage}");
    }
    let fonts = match &template {
        Some(_) => ae_captions::all_fonts(&fonts_folder(args)?)?,
        None => Vec::new(),
    };
    let models = ModelStore::new(models_folder(args)?);
    let model_id = option(args, "--model")?;
    let cache = match option(args, "--cache")? {
        Some(folder) => PathBuf::from(folder),
        None => default_cache()?,
    };
    let export_to = option(args, "--export")?.map(PathBuf::from);
    let export = export_settings(args)?;

    let mut store = ProjectStore::open(Path::new(project))
        .with_context(|| format!("cannot open the project `{project}`"))?;
    let encoders = match export_to {
        Some(_) => working_encoders()?,
        None => Vec::new(),
    };
    for asset in store.assets()? {
        let asset = find_voice(&store, asset, &cache)?;
        let computed = analyse(&store, &asset, &cache)?;
        let words = if transcribe {
            Some(transcribe_asset(
                &mut store, &asset, &cache, &models, model_id,
            )?)
        } else {
            None
        };
        if let Some(intensity) = intensity {
            suggest_cuts(&mut store, &asset, &cache, &CutParams::preset(intensity))?;
            // Headless: there is nobody to review, so every suggestion is
            // accepted, those of the fillers and the takes included.
            accept_all(&mut store, &asset)?;
        }
        if let Some(template) = &template {
            ae_captions::set_template(&mut store, &asset, template.clone())?;
        }
        if let Some(chain) = &chain {
            ae_audio::set_chain(&mut store, &asset, chain)?;
        }
        let voice_chain = ae_audio::chain_of(&store, &asset)?;
        let captions = ae_captions::captions(&store, &asset)?;
        let scene = captions.as_ref().map(ae_captions::Captions::scene);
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
                settings: export,
            };
            // The voice chain starts from the voice after the high-pass
            // filter and DeepFilterNet, kept in the cache.
            let prepared = match &voice_chain {
                Some(chain) if !asset.probe.audio.is_empty() => {
                    let request = PrepareRequest {
                        ffmpeg: ffmpeg(),
                        input,
                        audio_stream: asset.voice_track,
                        fast_hash: &asset.fast_hash,
                        cache_root: &cache,
                        denoise_db: chain.denoise_db,
                        duration: asset.probe.duration,
                    };
                    Some(
                        prepare_voice(&request, &CancelToken::new(), |_| {}).with_context(
                            || format!("cannot treat the voice of `{}`", asset.original_path),
                        )?,
                    )
                }
                _ => None,
            };
            let edits = Edits {
                cuts: &map,
                gains: &gains,
                subtitles: scene.as_ref().map(|scene| Subtitles {
                    scene,
                    fonts: &fonts,
                }),
                voice: voice_chain
                    .as_ref()
                    .zip(prepared.as_deref())
                    .map(|(chain, prepared)| Voice { chain, prepared }),
            };
            let report = export_edited(&request, &edits, &CancelToken::new(), |_| {})
                .with_context(|| format!("cannot export `{}`", asset.original_path))?;
            let subtitle_files = match &scene {
                Some(scene) => {
                    write_subtitle_files(input, &output, scene, report.width, report.height)?
                }
                None => Vec::new(),
            };
            exported = Some(json!({
                "output": output,
                "validated": true,
                "duration_us": report.duration,
                "encoder": report.encoder.ffmpeg_name(),
                "subtitle_files": subtitle_files,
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
                "words": words,
                "caption_blocks": captions.as_ref().map(|captions| captions.blocks.len()),
                "audio": voice_chain,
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

/// Options shared by the commands that export.
const EXPORT_OPTIONS: &str =
    "[--export-preset <original|1080p|4k|vertical|quick_test>] [--fps <rate>] \
     [--quality <0-51> | --bitrate <kbit/s>]";

/// Reads the export options; the defaults are those of the "original" preset.
fn export_settings(args: &[String]) -> Result<ExportSettings> {
    let preset = match option(args, "--export-preset")? {
        Some(name) => ExportPreset::parse(name)
            .with_context(|| format!("unknown export preset `{name}`\n{EXPORT_OPTIONS}"))?,
        None => ExportPreset::default(),
    };
    let frame_rate = match option(args, "--fps")? {
        Some(text) => {
            let (num, den) = text.split_once('/').unwrap_or((text, "1"));
            let rate = num
                .parse()
                .ok()
                .zip(den.parse().ok())
                .and_then(|(num, den)| Rational::new(num, den).ok())
                .with_context(|| {
                    format!("--fps takes a rate like 30 or 30000/1001, not `{text}`")
                })?;
            Some(rate)
        }
        None => None,
    };
    let quality = match (option(args, "--quality")?, option(args, "--bitrate")?) {
        (Some(_), Some(_)) => bail!("choose --quality or --bitrate, not both"),
        (Some(text), None) => Some(Quality::Constant(
            text.parse()
                .ok()
                .filter(|quality: &u8| *quality <= 51)
                .with_context(|| format!("--quality goes from 0 to 51, not `{text}`"))?,
        )),
        (None, Some(text)) => {
            Some(Quality::Bitrate(text.parse().with_context(|| {
                format!("--bitrate takes kbit/s, not `{text}`")
            })?))
        }
        (None, None) => None,
    };
    Ok(ExportSettings {
        preset,
        frame_rate,
        quality,
    })
}

fn export_command(args: &[String]) -> Result<()> {
    let (Some(input), Some(output)) = (
        args.first().filter(|arg| !arg.starts_with("--")),
        args.get(1).filter(|arg| !arg.starts_with("--")),
    ) else {
        bail!("usage: ae export <input> <output> {EXPORT_OPTIONS}");
    };
    let settings = export_settings(&args[2..])?;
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
        settings,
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
    // GPU drivers keep their caches with the other derived data, not in
    // `%APPDATA%` (invariant 7). Without `LOCALAPPDATA` and `--cache`, the
    // commands that need a cache fail on their own with a clear message.
    let driver_cache = match option(rest, "--cache")? {
        Some(folder) => Some(PathBuf::from(folder)),
        None => default_cache().ok(),
    };
    if let Some(cache) = driver_cache {
        ae_media::set_driver_cache_dir(cache.join("gpu-driver"));
    }
    match command.as_str() {
        "probe" => probe_command(rest),
        "import" => import_command(rest),
        "list" => list_command(rest),
        "operations" => operations_command(rest),
        "analyses" => analyses_command(rest),
        "transcript" => transcript_command(rest),
        "models" => models_command(rest),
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
