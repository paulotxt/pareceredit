//! Headless CLI built on the same core as the desktop app.
//!
//! Every command prints JSON on stdout (one object per line) and errors on
//! stderr, so scripts and the acceptance tests can read the result.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use ae_analysis::VadParams;
use ae_audio::chain::{AudioPreset, VoiceChain, DEFAULT_DENOISE_DB};
use ae_batch::{process_asset, run_batch, Environment, Recipe, RecipeStore, Steps};
use ae_core::media::{MediaFlags, MediaInfo};
use ae_core::ops::{OpKind, OpState};
use ae_core::time::Rational;
use ae_cuts::{detected, edits, removed_words, Intensity};
use ae_export::{export_unedited, ExportPreset, ExportRequest, ExportSettings, Quality};
use ae_media::{
    available_h264_encoders, classify, expand_media_paths, generate_proxy, probe, H264Encoder,
    ProxyRequest,
};
use ae_store::{fast_hash, NewAsset, ProjectStore};
use ae_tasks::CancelToken;
use ae_transcribe::{detect_hardware, identify, manifest, recommended, ModelStore};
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
  recipes [list]              saved recipes (steps and export settings), shared with the app
  recipes show <name>
  recipes save <name> [process options] [export options] [--replace]
  recipes delete <name>       (all with [--recipes <folder>])
  batch <file or folder>... --recipe <name> [--output <folder>]
                              apply a recipe to every media file, without interaction:
                              each one is edited, exported to the output folder (by
                              default editados/ beside the first input) and validated;
                              a file that fails does not stop the others, and a JSON
                              report is written next to the exports
  models [--models <folder>]  transcription models: which exist, which are here and which
                              suits this machine
  models import <file> [--models <folder>]
                              copy a model file into the models folder, checking it
  interchange <project> <fcpxml|edl|premiere> <folder>
                              write the cuts of each media file of a project as a file
                              for another editor, named after the media file; the file
                              names the original, which is only read
  captions-video <project> <folder> [--export-preset <name>] [--fps <rate>]
                 [--fonts <folder>] [--cache <folder>]
                              write the subtitles of each media file that has them alone,
                              as ProRes 4444 with alpha, at the size and rate of its export
  sync-audio <project> <media id> <sound file>
                              line up a sound recorded apart with the camera's sound of a
                              media file; it then replaces the camera's sound in the
                              project, its preview and its export
  sync-audio <project> <media id> --off
                              give the camera's sound back
  brands [--brands <folder>]  brand kits, shared with the app
  brand apply <project> <media id> <kit id> [--brands <folder>]
  brand remove <project> <media id>
                              apply a kit (subtitle template, logo, opener, closer and
                              glossary) to a media file, or take it off
  sequence <project> [assemble | clear | insert <media id> <start ms> <end ms> [<index>]
           | move <clip> <index> | trim <clip> <start ms> <end ms> | split <clip> <ms>
           | delete <clip>... | cut <start ms> <end ms>
           | format [<width> <height> <rate> | auto]
           | export <output> [export options] [--fonts <folder>] [--cache <folder>]]
                              the sequence of several videos: without an action, its
                              clips in order; with one, the edit (one undo step each);
                              format: its size and rate (auto follows the first clip);
                              export: one segment per clip joined by copy, the sound
                              finished once, validated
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
/// The FFmpeg installed next to the program (a `ffmpeg` folder), or the
/// one of the `PATH`, as the app finds it when no folder is chosen.
fn tools() -> &'static ae_media::ToolPaths {
    static TOOLS: std::sync::OnceLock<ae_media::ToolPaths> = std::sync::OnceLock::new();
    TOOLS.get_or_init(|| {
        let bundled = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.join("ffmpeg")));
        ae_media::locate_tools(None, bundled.as_deref())
    })
}

fn ffmpeg() -> &'static Path {
    &tools().ffmpeg
}

fn ffprobe() -> &'static Path {
    &tools().ffprobe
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
    let expanded = expand_media_paths(&paths);
    for folder in &expanded.unread {
        eprintln!("left out: `{}`: {}", folder.path.display(), folder.reason);
    }
    let files = expanded.files;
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

const SEQUENCE_USAGE: &str = "usage: ae sequence <project> [assemble | clear \
     | insert <media id> <start ms> <end ms> [<index>] | move <clip> <index> \
     | trim <clip> <start ms> <end ms> | split <clip> <ms> | delete <clip>... \
     | transition <clip> <dissolve|black> <ms> | transition <clip> off \
     | cut <start ms> <end ms> | format [<width> <height> <rate> | auto] \
     | music [add <file> <at ms> | delete <music id> | ducking on|off] \
     | interchange <fcpxml|edl|premiere> <file> \
     | export <output> [export options] [--fonts <folder>] [--cache <folder>]]";

/// The sequence of several videos (docs/adr/0025-decisoes-da-sprint-13.md):
/// its clips in order, as JSON lines, or one edit of it.
fn sequence_command(args: &[String]) -> Result<()> {
    use ae_core::ops::{OpId, SourceRange};
    use ae_core::time::Micros;
    use ae_sequence as sequence;

    let Some((project, action)) = args.split_first() else {
        bail!("{SEQUENCE_USAGE}");
    };
    let number = |text: &String| -> Result<i64> {
        text.parse::<i64>()
            .with_context(|| format!("`{text}` is not a whole number\n{SEQUENCE_USAGE}"))
    };
    let millis = |text: &String| number(text).map(Micros::from_millis);
    let index = |text: &String| -> Result<usize> {
        usize::try_from(number(text)?).with_context(|| format!("`{text}` is not a place"))
    };
    let mut store = ProjectStore::open(Path::new(project))
        .with_context(|| format!("cannot open the project `{project}`"))?;
    let asset = |store: &ProjectStore, id: i64| -> Result<ae_core::project::MediaAsset> {
        store
            .assets()?
            .into_iter()
            .find(|asset| asset.id.0 == id)
            .with_context(|| format!("media {id} is not in the project"))
    };
    let applied = match action {
        [verb, output, options @ ..] if verb == "export" && !output.starts_with("--") => {
            return sequence_export(&store, Path::new(output), options);
        }
        [verb, format, output] if verb == "interchange" => {
            return sequence_interchange(&store, format, Path::new(output));
        }
        [verb, rest @ ..] if verb == "format" => {
            let format = match rest {
                [] => {
                    let first = sequence::Sequence::read(&store)?
                        .clips
                        .first()
                        .map(|clip| asset(&store, clip.asset_id.0))
                        .transpose()?;
                    let format = ae_batch::sequence_format(&store, first.as_ref())?;
                    println!("{}", json!({ "format": format }));
                    return Ok(());
                }
                [auto] if auto == "auto" => None,
                [width, height, rate] => {
                    let (num, den) = rate.split_once('/').unwrap_or((rate, "1"));
                    Some(ae_batch::SequenceFormat {
                        width: u32::try_from(number(width)?)?,
                        height: u32::try_from(number(height)?)?,
                        frame_rate: (number(&num.to_owned())?, number(&den.to_owned())?),
                    })
                }
                _ => bail!("{SEQUENCE_USAGE}"),
            };
            ae_batch::set_sequence_format(&store, format)?;
            println!("{}", json!({ "format": format }));
            return Ok(());
        }
        [] => {
            let read = sequence::Sequence::read(&store)?;
            for placed in read.map.clips() {
                let clip = placed.clip;
                let mut line = json!({
                    "clip": clip.id.0,
                    "media": clip.asset_id.0,
                    "start_us": clip.source.start.0,
                    "end_us": clip.source.end.0,
                    "rank": clip.rank,
                    "at_us": placed.start.0,
                    "duration_us": placed.duration.0,
                });
                // The transition from the clip before, only where there is
                // one: the lines of a sequence without transitions stay
                // as they were.
                if let (Some(entry), Some(fields)) = (clip.entry, line.as_object_mut()) {
                    fields.insert("entry".into(), json!(entry));
                }
                println!("{line}");
            }
            return Ok(());
        }
        [verb] if verb == "assemble" => Some(sequence::assemble(&mut store)?),
        [verb] if verb == "clear" => sequence::clear(&mut store)?,
        [verb, media, start, end, rest @ ..] if verb == "insert" && rest.len() <= 1 => {
            let media = asset(&store, number(media)?)?;
            let at = rest.first().map(index).transpose()?.unwrap_or(usize::MAX);
            let range = SourceRange::new(millis(start)?, millis(end)?);
            Some(sequence::insert(&mut store, &media, range, at)?)
        }
        [verb, clip, to] if verb == "move" => {
            sequence::move_clip(&mut store, OpId(number(clip)?), index(to)?)?
        }
        [verb, clip, start, end] if verb == "trim" => {
            let range = SourceRange::new(millis(start)?, millis(end)?);
            Some(sequence::trim(&mut store, OpId(number(clip)?), range)?)
        }
        [verb, clip, at] if verb == "split" => Some(sequence::split(
            &mut store,
            OpId(number(clip)?),
            millis(at)?,
        )?),
        [verb, clip, off] if verb == "transition" && off == "off" => {
            Some(sequence::clear_transition(&mut store, OpId(number(clip)?))?)
        }
        [verb, clip, kind, length] if verb == "transition" => {
            use ae_core::sequence::{Transition, TransitionKind};
            let kind = match kind.as_str() {
                "dissolve" => TransitionKind::Dissolve,
                "black" => TransitionKind::Black,
                other => bail!("unknown transition `{other}`: dissolve or black\n{SEQUENCE_USAGE}"),
            };
            Some(sequence::set_transition(
                &mut store,
                OpId(number(clip)?),
                Transition {
                    kind,
                    duration: millis(length)?,
                },
            )?)
        }
        [verb, clips @ ..] if verb == "delete" && !clips.is_empty() => {
            let ids = clips
                .iter()
                .map(|clip| number(clip).map(OpId))
                .collect::<Result<Vec<_>>>()?;
            Some(sequence::delete(&mut store, &ids)?)
        }
        [verb, rest @ ..] if verb == "music" => {
            use ae_tracks::{ducking, music, Track};
            match rest {
                [] => {
                    let operations = ae_tracks::sequence_operations(&store)?;
                    for clip in music::clips(&operations)? {
                        println!(
                            "{}",
                            json!({
                                "music": clip.op.0,
                                "file": clip.params.file.path,
                                "start_us": clip.start_us,
                                "end_us": clip.end_us,
                                "volume_db": clip.params.volume_db,
                                "ducked": clip.params.ducked,
                            })
                        );
                    }
                    let settings = ducking::settings(&operations)?;
                    println!("{}", json!({ "ducking": settings.enabled }));
                    return Ok(());
                }
                [verb, file, at] if verb == "add" => {
                    let added = ae_tracks::probe_file(ffprobe(), Path::new(file))?;
                    let beats = ae_tracks::beats::detect(ffmpeg(), Path::new(file))?;
                    Some(music::add_music(
                        &mut store,
                        Track::Sequence,
                        added.file,
                        beats,
                        millis(at)?.0,
                    )?)
                }
                [verb, id] if verb == "delete" => Some(music::delete_music(
                    &mut store,
                    Track::Sequence,
                    OpId(number(id)?),
                )?),
                [verb, state] if verb == "ducking" && (state == "on" || state == "off") => {
                    let operations = ae_tracks::sequence_operations(&store)?;
                    let settings = ducking::DuckingParams {
                        enabled: state == "on",
                        ..ducking::settings(&operations)?
                    };
                    Some(ducking::set_ducking(&mut store, Track::Sequence, settings)?)
                }
                _ => bail!("{SEQUENCE_USAGE}"),
            }
        }
        [verb, start, end] if verb == "cut" => {
            Some(sequence::cut(&mut store, millis(start)?, millis(end)?)?)
        }
        _ => bail!("{SEQUENCE_USAGE}"),
    };
    let revision = match applied {
        Some(applied) => applied.revision,
        None => store.revision()?,
    };
    println!("{}", json!({ "revision": revision }));
    Ok(())
}

/// Exports the sequence (ADR 0025, item 14) and validates the result.
fn sequence_export(store: &ProjectStore, output: &Path, options: &[String]) -> Result<()> {
    let settings = export_settings(options)?;
    let folders = folders(options, true, true)?;
    let encoders = working_encoders()?;
    let env = Environment {
        ffmpeg: ffmpeg(),
        ffprobe: ffprobe(),
        cache: &folders.cache,
        models: &folders.models,
        fonts: &folders.fonts,
        encoders: &encoders,
        use_gpu: false,
        sounds: &folders.sounds,
        luts: &folders.luts,
    };
    let exported =
        ae_batch::export_sequence(store, output, settings, &env, &CancelToken::new(), |_| {})?;
    let report = &exported.report;
    println!(
        "{}",
        json!({
            "output": exported.output,
            "validated": true,
            "width": report.width,
            "height": report.height,
            "frame_rate": report.frame_rate,
            "duration_us": report.duration,
            "encoder": report.encoder.ffmpeg_name(),
            "segments": exported.segments,
        })
    );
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

/// The folder of the LUTs imported in the desktop app.
fn luts_folder(args: &[String]) -> Result<PathBuf> {
    if let Some(folder) = option(args, "--luts")? {
        return Ok(PathBuf::from(folder));
    }
    let roaming = std::env::var_os("APPDATA")
        .filter(|value| !value.is_empty())
        .context("APPDATA is not set: pass --luts <folder>")?;
    Ok(PathBuf::from(roaming).join("ParecerEdit").join("luts"))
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

/// Options shared by the commands that edit: `process` and `recipes save`.
const STEP_OPTIONS: &str = "[--cuts <soft|balanced|dynamic>] [--transcribe] [--model <id>] \
     [--captions <template>] [--audio <preset> [--denoise <dB>] [--loudness <LUFS>]]";

const FRAME_OPTIONS: &str = "[--reframe <9:16|1:1|4:5>] [--lut <file.cube>]";

/// The format of `--reframe`. The window stays in the centre: following the
/// face needs the face model (docs/BLOQUEIOS.md, B8).
fn reframe_from_args(args: &[String]) -> Result<Option<ae_frame::Aspect>> {
    let Some(text) = option(args, "--reframe")? else {
        return Ok(None);
    };
    let aspect = ae_frame::Aspect::ALL
        .into_iter()
        .find(|aspect| aspect.label() == text)
        .with_context(|| format!("unknown format `{text}`\n{FRAME_OPTIONS}"))?;
    Ok(Some(aspect))
}

/// Writes `--reframe` and `--lut` into the project, as the "Imagem" tool
/// would: one undoable command each (docs/adr/0020, item 21). The LUT goes
/// in at full intensity and keeps the exposure, contrast and saturation
/// the file already has.
fn frame_asset(
    store: &mut ProjectStore,
    asset: &ae_core::project::MediaAsset,
    reframe: Option<ae_frame::Aspect>,
    lut: Option<&ae_frame::LutRef>,
) -> Result<()> {
    if let Some(aspect) = reframe {
        ae_frame::reframe::set_format(
            store,
            asset,
            Some((aspect, ae_frame::FollowMode::Center)),
            false,
        )?;
    }
    if let Some(lut) = lut {
        let operations = store.operations(Some(asset.id))?;
        let current = ae_frame::colour::read_colour(&operations)?.unwrap_or_default();
        ae_frame::colour::set_colour(
            store,
            asset,
            Some(ae_frame::ColourParams {
                lut: Some(lut.clone()),
                intensity: 100.0,
                ..current
            }),
        )?;
    }
    Ok(())
}

/// Reads the editing steps from the options.
fn steps_from_args(args: &[String]) -> Result<Steps> {
    let cuts = match option(args, "--cuts")? {
        Some("soft") => Some(Intensity::Soft),
        Some("balanced") => Some(Intensity::Balanced),
        Some("dynamic") => Some(Intensity::Dynamic),
        Some(other) => bail!("unknown cut intensity `{other}`\n{STEP_OPTIONS}"),
        None => None,
    };
    let captions = match option(args, "--captions")? {
        Some(id) => Some(
            ae_subtitles::builtin_template(id)
                .with_context(|| format!("unknown subtitle template `{id}`\n{STEP_OPTIONS}"))?,
        ),
        None => None,
    };
    let audio = match option(args, "--audio")? {
        Some(name) => {
            let preset = AudioPreset::parse(name)
                .with_context(|| format!("unknown audio preset `{name}`\n{STEP_OPTIONS}"))?;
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
            bail!("--denoise and --loudness go with --audio\n{STEP_OPTIONS}")
        }
        None => None,
    };
    Ok(Steps {
        cuts,
        transcribe: args.iter().any(|arg| arg == "--transcribe"),
        model: option(args, "--model")?.map(str::to_owned),
        captions,
        audio,
    })
}

/// The cache, models and fonts folders, from the options or the defaults.
struct Folders {
    cache: PathBuf,
    models: ModelStore,
    fonts: Vec<Vec<u8>>,
    /// The sounds the effects of a project may name, when it is exported.
    sounds: ae_effects::Catalog,
    /// The LUTs imported in the desktop app, when a project is exported.
    luts: PathBuf,
}

/// The sound effects of the desktop app: its built-in library and the
/// sounds imported into it. Without the folders of the app, no sound is
/// known, and exporting an effect names the sound it misses.
fn sounds() -> Result<ae_effects::Catalog> {
    let folder = |name: &str| {
        std::env::var_os(name)
            .filter(|value| !value.is_empty())
            .map(|value| PathBuf::from(value).join("ParecerEdit").join("effects"))
    };
    match (folder("LOCALAPPDATA"), folder("APPDATA")) {
        (Some(library), Some(user)) => Ok(ae_effects::Catalog::load(&library, &user)?),
        _ => Ok(ae_effects::Catalog::default()),
    }
}

fn folders(args: &[String], need_fonts: bool, exporting: bool) -> Result<Folders> {
    let cache = match option(args, "--cache")? {
        Some(folder) => PathBuf::from(folder),
        None => default_cache()?,
    };
    let fonts = if need_fonts {
        ae_captions::all_fonts(&fonts_folder(args)?)?
    } else {
        Vec::new()
    };
    Ok(Folders {
        cache,
        models: ModelStore::new(models_folder(args)?),
        fonts,
        sounds: if exporting {
            sounds()?
        } else {
            ae_effects::Catalog::default()
        },
        luts: if exporting {
            luts_folder(args)?
        } else {
            PathBuf::new()
        },
    })
}

fn process_command(args: &[String]) -> Result<()> {
    let usage = format!(
        "usage: ae process <project> {STEP_OPTIONS} {FRAME_OPTIONS} [--fonts <folder>] \
         [--models <folder>] [--export <folder> {EXPORT_OPTIONS}] [--cache <folder>]"
    );
    let Some(project) = args.first().filter(|arg| !arg.starts_with("--")) else {
        bail!("{usage}");
    };
    let steps = steps_from_args(args).with_context(|| usage.clone())?;
    let reframe = reframe_from_args(args).with_context(|| usage.clone())?;
    let lut = option(args, "--lut")?.map(PathBuf::from);
    if steps.is_empty() && reframe.is_none() && lut.is_none() {
        bail!("{usage}");
    }
    let export_to = option(args, "--export")?.map(PathBuf::from);
    // An export draws the subtitles the project already has, even when this
    // run does not touch them, so it needs the fonts too.
    let need_fonts = steps.captions.is_some() || export_to.is_some();
    let folders = folders(args, need_fonts, export_to.is_some())?;
    let export = export_settings(args)?;

    let mut store = ProjectStore::open(Path::new(project))
        .with_context(|| format!("cannot open the project `{project}`"))?;
    let encoders = match export_to {
        Some(_) => working_encoders()?,
        None => Vec::new(),
    };
    let env = Environment {
        ffmpeg: ffmpeg(),
        ffprobe: ffprobe(),
        cache: &folders.cache,
        models: &folders.models,
        fonts: &folders.fonts,
        encoders: &encoders,
        // The CLI runs on the CPU: a GPU build is the app's (docs/adr/0013).
        use_gpu: false,
        sounds: &folders.sounds,
        luts: &folders.luts,
    };
    // Imported once, by its content, into the folder of the LUTs.
    let lut = match lut {
        Some(file) => Some(
            ae_frame::colour::import_lut(&file, &luts_folder(args)?)
                .with_context(|| format!("cannot use the LUT `{}`", file.display()))?,
        ),
        None => None,
    };
    for asset in store.assets()? {
        frame_asset(&mut store, &asset, reframe, lut.as_ref())?;
        let path = asset.original_path.clone();
        let output = export_to.as_ref().map(|folder| {
            let stem = Path::new(&path)
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            folder.join(format!("{stem} - cortes.mp4"))
        });
        let processed = process_asset(
            &mut store,
            asset,
            &steps,
            output.as_deref().map(|output| (output, export)),
            &env,
            &CancelToken::new(),
        )
        .with_context(|| format!("cannot process `{path}`"))?;
        let asset = processed.asset;
        let voice_chain = ae_audio::chain_of(&store, &asset)?;
        let captions = ae_captions::captions(&store, &asset)?;
        let (map, _) = edits(&store, &asset)?;
        let (speech, breaths) = detected(&asset, &folders.cache, &VadParams::default())?;
        let operations = store.operations(Some(asset.id))?;
        let count = |kind: OpKind| {
            operations
                .iter()
                .filter(|operation| operation.kind == kind && operation.state == OpState::Accepted)
                .count()
        };
        let exported = processed.exported.map(|exported| {
            json!({
                "output": exported.output,
                "validated": true,
                "duration_us": exported.report.duration,
                "encoder": exported.report.encoder.ffmpeg_name(),
                "upscale": exported.report.upscale,
                "subtitle_files": exported.subtitle_files,
            })
        });
        println!(
            "{}",
            json!({
                "id": asset.id,
                "path": asset.original_path,
                "analyses_computed": processed.computed,
                "cuts": count(OpKind::Cut),
                "gains": count(OpKind::Volume),
                "speech": speech,
                "breaths": breaths,
                "cut_ranges": map.cuts(),
                "source_duration_us": map.source_duration(),
                "output_duration_us": map.output_duration(),
                "exported": exported,
                "words": processed.words,
                "caption_blocks": captions.as_ref().map(|captions| captions.blocks.len()),
                "audio": voice_chain,
            })
        );
    }
    Ok(())
}

/// The recipes folder the desktop app uses, or `--recipes`.
fn recipes_folder(args: &[String]) -> Result<RecipeStore> {
    if let Some(folder) = option(args, "--recipes")? {
        return Ok(RecipeStore::new(folder));
    }
    let roaming = std::env::var_os("APPDATA")
        .filter(|value| !value.is_empty())
        .context("APPDATA is not set: pass --recipes <folder>")?;
    Ok(RecipeStore::new(
        PathBuf::from(roaming).join("ParecerEdit").join("recipes"),
    ))
}

fn recipes_command(args: &[String]) -> Result<()> {
    let usage = format!(
        "usage: ae recipes [list] [--recipes <folder>]\n\
         \x20      ae recipes show <name>\n\
         \x20      ae recipes save <name> {STEP_OPTIONS} {EXPORT_OPTIONS} [--replace]\n\
         \x20      ae recipes delete <name>"
    );
    let store = recipes_folder(args)?;
    let words: Vec<&str> = args
        .iter()
        .take_while(|arg| !arg.starts_with("--"))
        .map(String::as_str)
        .collect();
    match words.as_slice() {
        [] | ["list"] => {
            let listed = store.list()?;
            for recipe in &listed.recipes {
                println!("{}", serde_json::to_string(recipe)?);
            }
            for broken in &listed.broken {
                eprintln!("error: {broken}");
            }
        }
        ["show", name] => println!("{}", serde_json::to_string(&store.load(name)?)?),
        ["save", name] => {
            let recipe = Recipe::new(name, steps_from_args(args)?, export_settings(args)?)?;
            let replace = args.iter().any(|arg| arg == "--replace");
            store.save(&recipe, replace)?;
            println!("{}", serde_json::to_string(&recipe)?);
        }
        ["delete", name] => {
            store.delete(name)?;
            println!("{}", json!({ "deleted": name }));
        }
        _ => bail!("{usage}"),
    }
    Ok(())
}

fn batch_command(args: &[String]) -> Result<()> {
    let usage = "usage: ae batch <file or folder>... --recipe <name> [--output <folder>] \
                 [--recipes <folder>] [--fonts <folder>] [--models <folder>] [--cache <folder>]";
    let inputs: Vec<PathBuf> = args
        .iter()
        .take_while(|arg| !arg.starts_with("--"))
        .map(PathBuf::from)
        .collect();
    let (Some(first), Some(name)) = (inputs.first(), option(args, "--recipe")?) else {
        bail!("{usage}");
    };
    let recipe = recipes_folder(args)?.load(name)?;
    // By default the exports go to "editados" beside the first input.
    let output = match option(args, "--output")? {
        Some(folder) => PathBuf::from(folder),
        None => {
            let base = if first.is_dir() {
                first.clone()
            } else {
                first.parent().map(Path::to_path_buf).unwrap_or_default()
            };
            base.join("editados")
        }
    };
    let folders = folders(args, recipe.steps.captions.is_some(), true)?;
    let encoders = working_encoders()?;
    let env = Environment {
        ffmpeg: ffmpeg(),
        ffprobe: ffprobe(),
        cache: &folders.cache,
        models: &folders.models,
        fonts: &folders.fonts,
        encoders: &encoders,
        use_gpu: false,
        sounds: &folders.sounds,
        luts: &folders.luts,
    };
    let report = run_batch(
        &inputs,
        &recipe,
        &output,
        &env,
        &CancelToken::new(),
        |index, total, file| {
            eprintln!(
                "[{}/{total}] {:?}: {}",
                index + 1,
                file.status,
                file.input.display()
            );
        },
    )?;
    println!("{}", serde_json::to_string(&report)?);
    if report.failed > 0 {
        bail!(
            "{} of {} files failed; see {}",
            report.failed,
            report.files.len(),
            report.report.display()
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
            "upscale": report.upscale,
        })
    );
    Ok(())
}

/// The media file `id` of `store`.
fn asset_by_id(store: &ProjectStore, id: &str) -> Result<ae_core::project::MediaAsset> {
    let wanted: i64 = id
        .parse()
        .with_context(|| format!("`{id}` is not a media id"))?;
    store
        .assets()?
        .into_iter()
        .find(|asset| asset.id.0 == wanted)
        .with_context(|| format!("the project has no media file {id}"))
}

fn stem_of(path: &str) -> String {
    Path::new(path)
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// `output` refused when it is a media file of the project (invariant 1).
fn check_not_source(asset: &ae_core::project::MediaAsset, output: &Path) -> Result<()> {
    if ae_export::is_same_file(Path::new(&asset.original_path), output)? {
        bail!("`{}` is the media file itself", output.display());
    }
    Ok(())
}

/// The interchange format named `name`.
fn interchange_format(name: &str) -> Option<ae_interop::Format> {
    match name {
        "fcpxml" => Some(ae_interop::Format::Fcpxml),
        "edl" => Some(ae_interop::Format::Edl),
        "premiere" => Some(ae_interop::Format::Premiere),
        _ => None,
    }
}

/// The sequence as a file for another editor (ADR 0025, item 21), written
/// to `output`, never over one of the videos of the project.
fn sequence_interchange(store: &ProjectStore, format: &str, output: &Path) -> Result<()> {
    let format = interchange_format(format).with_context(|| SEQUENCE_USAGE.to_owned())?;
    for asset in store.assets()? {
        check_not_source(&asset, output)?;
    }
    let cache = default_cache()?;
    let sounds = ae_effects::Catalog::default();
    let text = ae_batch::sequence_interchange(ffprobe(), store, &sounds, &cache, format)
        .context("cannot describe the sequence")?;
    ae_media::write_atomically(output, |part| std::fs::write(part, text.as_bytes()))?;
    println!("{}", json!({ "output": output }));
    Ok(())
}

fn interchange_command(args: &[String]) -> Result<()> {
    let usage = "usage: ae interchange <project> <fcpxml|edl|premiere> <folder>";
    let [project, format, folder, ..] = args else {
        bail!("{usage}");
    };
    let Some(format) = interchange_format(format) else {
        bail!("{usage}");
    };
    let store = ProjectStore::open(Path::new(project))
        .with_context(|| format!("cannot open the project `{project}`"))?;
    let cache = default_cache()?;
    let sounds = ae_effects::Catalog::default();
    std::fs::create_dir_all(folder).with_context(|| format!("cannot create `{folder}`"))?;
    for asset in store.assets()? {
        let edits = ae_batch::read_edits(&store, &asset, &sounds, &cache)?;
        let output = Path::new(folder).join(format!(
            "{} - ParecerEdit.{}",
            stem_of(&asset.original_path),
            format.extension()
        ));
        check_not_source(&asset, &output)?;
        let text = ae_batch::interchange(ffprobe(), &asset, &edits, format)
            .with_context(|| format!("cannot describe `{}`", asset.original_path))?;
        ae_media::write_atomically(&output, |part| std::fs::write(part, text.as_bytes()))?;
        println!("{}", json!({ "id": asset.id, "output": output }));
    }
    Ok(())
}

fn captions_video_command(args: &[String]) -> Result<()> {
    let usage = format!(
        "usage: ae captions-video <project> <folder> {EXPORT_OPTIONS} [--fonts <folder>] \
         [--cache <folder>]"
    );
    let [project, folder, ..] = args else {
        bail!("{usage}");
    };
    if project.starts_with("--") || folder.starts_with("--") {
        bail!("{usage}");
    }
    let settings = export_settings(args)?;
    let folders = folders(args, true, true)?;
    let store = ProjectStore::open(Path::new(project))
        .with_context(|| format!("cannot open the project `{project}`"))?;
    let env = Environment {
        ffmpeg: ffmpeg(),
        ffprobe: ffprobe(),
        cache: &folders.cache,
        models: &folders.models,
        fonts: &folders.fonts,
        encoders: &[],
        use_gpu: false,
        sounds: &folders.sounds,
        luts: &folders.luts,
    };
    std::fs::create_dir_all(folder).with_context(|| format!("cannot create `{folder}`"))?;
    for asset in store.assets()? {
        let edits = ae_batch::read_edits(&store, &asset, &folders.sounds, &folders.cache)?;
        // A template without blocks (a kit applied before any subtitles)
        // has nothing to draw either.
        if edits
            .scene
            .as_ref()
            .is_none_or(|scene| scene.captions.is_empty())
        {
            println!("{}", json!({ "id": asset.id, "skipped": "no subtitles" }));
            continue;
        }
        let output =
            Path::new(folder).join(format!("{} - legendas.mov", stem_of(&asset.original_path)));
        check_not_source(&asset, &output)?;
        let report = ae_batch::export_caption_video_of(
            &asset,
            &edits,
            &output,
            settings,
            &env,
            &CancelToken::new(),
            |_| {},
        )
        .with_context(|| format!("cannot write the subtitles of `{}`", asset.original_path))?;
        println!(
            "{}",
            json!({
                "id": asset.id,
                "output": output,
                "validated": true,
                "width": report.width,
                "height": report.height,
                "frames": report.frames,
            })
        );
    }
    Ok(())
}

fn sync_audio_command(args: &[String]) -> Result<()> {
    let usage = "usage: ae sync-audio <project> <media id> <sound file | --off>";
    let [project, id, external, ..] = args else {
        bail!("{usage}");
    };
    let mut store = ProjectStore::open(Path::new(project))
        .with_context(|| format!("cannot open the project `{project}`"))?;
    let asset = asset_by_id(&store, id)?;
    if external == "--off" {
        ae_audio::remove_external(&mut store, &asset)?;
        println!("{}", json!({ "id": asset.id, "external": null }));
        return Ok(());
    }
    let request = ae_audio::SyncRequest {
        ffmpeg: ffmpeg(),
        video: Path::new(&asset.original_path),
        video_stream: asset.voice_track,
        external: Path::new(external),
        external_stream: 0,
    };
    let found = ae_audio::find_offset(&request, &CancelToken::new())
        .with_context(|| format!("cannot line up `{external}`"))?;
    let sound = ae_audio::ExternalSound::lined_up(PathBuf::from(external), 0, &found);
    ae_audio::set_external(&mut store, &asset, &sound)?;
    println!(
        "{}",
        json!({
            "id": asset.id,
            "external": external,
            "offset_us": found.offset.0,
            "peak": found.peak,
            "ratio": found.ratio,
        })
    );
    Ok(())
}

/// The kits folder the desktop app uses, or `--brands`.
fn brands_folder(args: &[String]) -> Result<ae_brand::Kits> {
    if let Some(folder) = option(args, "--brands")? {
        return Ok(ae_brand::Kits::new(folder));
    }
    let appdata = std::env::var_os("APPDATA")
        .filter(|value| !value.is_empty())
        .context("APPDATA is not set; pass --brands <folder>")?;
    Ok(ae_brand::Kits::new(
        PathBuf::from(appdata).join("ParecerEdit").join("brands"),
    ))
}

fn brands_command(args: &[String]) -> Result<()> {
    for kit in brands_folder(args)?.list()? {
        println!("{}", serde_json::to_string(&kit)?);
    }
    Ok(())
}

fn brand_command(args: &[String]) -> Result<()> {
    let usage = "usage: ae brand apply <project> <media id> <kit id> [--brands <folder>] \
                 | ae brand remove <project> <media id>";
    match args {
        [action, project, id, rest @ ..] if action == "apply" || action == "remove" => {
            let mut store = ProjectStore::open(Path::new(project))
                .with_context(|| format!("cannot open the project `{project}`"))?;
            let asset = asset_by_id(&store, id)?;
            if action == "remove" {
                ae_brand::remove_kit(&mut store, &asset)?;
                println!("{}", json!({ "id": asset.id, "brand": null }));
                return Ok(());
            }
            let Some(kit) = rest.first().filter(|kit| !kit.starts_with("--")) else {
                bail!("{usage}");
            };
            ae_brand::apply_kit(&mut store, &asset, &brands_folder(args)?, ffprobe(), kit)?;
            println!("{}", json!({ "id": asset.id, "brand": kit }));
            Ok(())
        }
        _ => bail!("{usage}"),
    }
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
        "recipes" => recipes_command(rest),
        "batch" => batch_command(rest),
        "proxy" => proxy_command(rest),
        "export" => export_command(rest),
        "interchange" => interchange_command(rest),
        "captions-video" => captions_video_command(rest),
        "sync-audio" => sync_audio_command(rest),
        "brands" => brands_command(rest),
        "brand" => brand_command(rest),
        "sequence" => sequence_command(rest),
        "encoders" => {
            println!("{}", json!(encoder_names(&working_encoders()?)));
            Ok(())
        }
        "version" | "--version" => {
            println!("ae {}", env!("CARGO_PKG_VERSION"));
            let origin = match tools().origin {
                ae_media::ToolOrigin::User => "chosen",
                ae_media::ToolOrigin::Bundled => "bundled",
                ae_media::ToolOrigin::SystemPath => "PATH",
            };
            println!("ffmpeg {} ({origin})", ffmpeg().display());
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
