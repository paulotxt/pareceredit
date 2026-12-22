//! Sprint 14 acceptance (rules of docs/adr/0027-decisoes-da-sprint-14.md,
//! items 10 to 15, fixed before measuring).
//!
//! Every probe starts from a real project built here with the library, as
//! the app builds it (item 1): three speech fixtures, each with a
//! transcript and a subtitle template, a voice chain, and the colour of one
//! of them; a sequence of clips that alternates the three videos, so that
//! both elements of the player hold each video in turn, with a cut inside
//! every clip. The preview reads it through `ae_batch::sequence_preview`,
//! the function of the command of the app.
//!
//! - S14-relógio: where each clip starts in the preview (the exact µs of
//!   its placement) against where the export starts it (the frames of the
//!   clips before it, at the rate of the sequence).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{bail, Context, Result};
use serde_json::Value;

use ae_core::time::Micros;

use crate::accept::Metric;

/// The fixtures of the sequence: a 30, a 25 and another 30 fps video of the
/// same speech, 1280 × 720 and 44 s each.
const VIDEOS: [&str; 3] = ["fala-base.mp4", "fala-25.mp4", "fala-ruido-snr10.mp4"];

/// Clips of the sequence of the passage probe (item 11), as (video, first
/// frame, frames) in the rate of the video: 51 clips that alternate the
/// three videos, of 15, 20 and 25 frames, each from its own place.
fn passage_clips(rates: [f64; 3]) -> Vec<ProbeClip> {
    let lengths = [15, 20, 25];
    (0..51usize)
        .map(|index| {
            let video = index % 3;
            let second = 1.0 + (index / 3) as f64 * 2.4;
            let first = (second * rates[video]).round() as i64;
            (video, first, lengths[(index + index / 3) % 3])
        })
        .collect()
}

/// Microseconds of frame `frame` at `fps`, rounded as the clips are.
fn at(frame: i64, fps: f64) -> Micros {
    Micros((frame as f64 / fps * 1e6).round() as i64)
}

/// Words of the transcripts: one every half second, in pt-BR with accents.
pub(crate) const WORDS: [&str; 8] = [
    "edição",
    "ação",
    "vídeo",
    "legenda",
    "música",
    "câmera",
    "prévia",
    "sequência",
];

/// A clip of a probe: (video, first frame, frames) in the rate of the video.
type ProbeClip = (usize, i64, i64);

/// What a project of the probes has, besides its three videos with their
/// transcripts: see [`build_project`].
struct ProjectSpec {
    /// The name of the file, under `work`.
    file: &'static str,
    /// The clips, as (video, first frame, frames) in the rate of the video,
    /// from the rates of the three videos.
    clips: fn([f64; 3]) -> Vec<ProbeClip>,
    /// The cuts inside each clip, as (first, end) frames from its first frame.
    cuts: &'static [(i64, i64)],
    /// The built-in subtitle template of every video.
    template: &'static str,
    /// The three videos, from `tests/fixtures`.
    videos: [&'static str; 3],
    /// What the project has besides its clips and its subtitles.
    layers: Layers,
}

/// The layers of a project of the probes besides its clips.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Layers {
    /// A voice chain on every video, the colour of the 25 fps one and the
    /// music of the sequence (the probe of S14-A2 and S14-A4).
    SoundsAndColour,
    /// Only the subtitles (S14-A1 and S14-A5).
    Captions,
    /// No subtitles; the format 9:16 on the first video, a zoom on the
    /// second, a LUT and adjustments on the third (S14-A3).
    Framing,
}

/// The project of S14-A2 and S14-A4 (items 11 and 13).
const PASSAGE_PROJECT: ProjectSpec = ProjectSpec {
    file: "projeto da sequência.autoedit",
    clips: passage_clips,
    cuts: &[(5, 9)],
    template: "minimalista",
    videos: VIDEOS,
    layers: Layers::SoundsAndColour,
};

/// The real project of the probes of S14-A2 and S14-A4; see the module
/// documentation. Returns its path and the rates of its three videos.
pub(crate) fn sequence_project(root: &Path, work: &Path) -> Result<(PathBuf, [f64; 3])> {
    build_project(root, work, &PASSAGE_PROJECT)
}

/// The project of S14-A2 and S14-A4 with every clip but the first coming in
/// by `kind`, of 500 ms: the passages of S16-A4 (ADR 0030, item 18).
pub(crate) fn transition_project(
    root: &Path,
    work: &Path,
    kind: ae_core::sequence::TransitionKind,
) -> Result<(PathBuf, [f64; 3])> {
    build_project_with(root, work, &PASSAGE_PROJECT, &|index| {
        (index > 0).then_some(kind)
    })
}

/// The project of S14-A3 with `entry` for each clip: the frames of S16-A4.
pub(crate) fn framing_project(
    root: &Path,
    work: &Path,
    entry: &dyn Fn(usize) -> Option<ae_core::sequence::TransitionKind>,
) -> Result<(PathBuf, [f64; 3])> {
    build_project_with(root, work, &FRAMING_PROJECT, entry)
}

/// Builds the project `spec` under `work` with the library, as the app
/// builds it, with the transitions of the development switch
/// [`env_transition`]. Returns its path and the rates of its three videos.
fn build_project(root: &Path, work: &Path, spec: &ProjectSpec) -> Result<(PathBuf, [f64; 3])> {
    let kind = env_transition()?;
    build_project_with(root, work, spec, &|index| kind.filter(|_| index > 0))
}

/// [`build_project`] with `entry` giving the transition into each clip, by
/// its position in the sequence.
fn build_project_with(
    root: &Path,
    work: &Path,
    spec: &ProjectSpec,
    entry: &dyn Fn(usize) -> Option<ae_core::sequence::TransitionKind>,
) -> Result<(PathBuf, [f64; 3])> {
    use ae_core::words::{Word, WordId};
    use ae_store::{fast_hash, Change, NewAsset, ProjectStore, TranscriptInfo, TranscriptRecord};

    let fixtures = root.join("tests/fixtures");
    let project = work.join(spec.file);
    if project.exists() {
        fs::remove_file(&project)?;
    }
    let mut store = ProjectStore::create(&project, "Sequência", "accept")?;
    let mut assets = Vec::new();
    let mut rates = [0.0; 3];
    // The baseline of S14-A4 (ADR 0027, item 13): the same sequence with the
    // 25 fps video swapped for another 30 fps one. For development only, as
    // `PARECEREDIT_ACCEPT_ONLY`; the accept of record never sets it.
    let only_30 = std::env::var_os("PARECEREDIT_S14_SO_30").is_some();
    for (index, name) in spec.videos.iter().enumerate() {
        let name = if only_30 && *name == "fala-25.mp4" {
            &"fala-duas-faixas.mp4"
        } else {
            name
        };
        let source = fixtures.join(name);
        if !source.is_file() {
            bail!(
                "{} is missing: run `cargo xtask fixtures` first",
                source.display()
            );
        }
        let info = ae_media::probe(Path::new("ffprobe"), &source)?;
        let flags = ae_media::classify(&info, &source);
        let asset = store.add_asset(NewAsset {
            original_path: &source.to_string_lossy(),
            fast_hash: &fast_hash(&source)?,
            probe: &info,
            flags,
        })?;
        let rate = info
            .video
            .as_ref()
            .and_then(|video| video.frame_rate)
            .with_context(|| format!("{name} has no video frame rate"))?;
        rates[index] = rate.num() as f64 / rate.den() as f64;
        // A word every half second over the whole video.
        let words: Vec<Word> = (0..)
            .map(|n: i64| (n, Micros(250_000 + n * 500_000)))
            .take_while(|(_, start)| start.0 + 400_000 < info.duration.0)
            .map(|(n, start)| Word {
                id: WordId(0),
                asset_id: asset.id,
                text: WORDS[n as usize % WORDS.len()].into(),
                heard: WORDS[n as usize % WORDS.len()].into(),
                start,
                end: Micros(start.0 + 400_000),
                confidence: 1.0,
                speaker: None,
                is_filler: false,
            })
            .collect();
        store.apply(
            "transcript.set",
            vec![Change::Transcript {
                asset_id: asset.id,
                before: None,
                after: Some(TranscriptRecord {
                    info: TranscriptInfo {
                        model: "accept".into(),
                        language: "pt".into(),
                        cache_key: "accept".into(),
                    },
                    words,
                }),
            }],
        )?;
        let template = ae_subtitles::builtin_template(spec.template)
            .with_context(|| format!("the built-in template {} is missing", spec.template))?;
        ae_captions::set_template(&mut store, &asset, template)?;
        if spec.layers == Layers::SoundsAndColour {
            ae_audio::set_chain(&mut store, &asset, &ae_audio::VoiceChain::default())?;
        }
        assets.push(asset);
    }
    match spec.layers {
        Layers::Captions => {
            place_clips(&mut store, &assets, rates, spec, entry)?;
            return Ok((project, rates));
        }
        Layers::Framing => {
            place_clips(&mut store, &assets, rates, spec, entry)?;
            framing_layers(&mut store, &assets, work)?;
            return Ok((project, rates));
        }
        Layers::SoundsAndColour => {}
    }
    // The colour of the 25 fps video: adjustments, no LUT.
    ae_frame::colour::set_colour(
        &mut store,
        &assets[1],
        Some(ae_frame::colour::ColourParams {
            exposure: 0.5,
            contrast: 20.0,
            saturation: 150.0,
            ..Default::default()
        }),
    )?;

    place_clips(&mut store, &assets, rates, spec, entry)?;
    // The music of the sequence: a tone under `work`, from inside the 10th
    // clip, so that the export moves it with that clip (item 9a).
    let tone = work.join("música da sequência.wav");
    let status = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-v",
            "error",
            "-nostdin",
            "-y",
            "-f",
            "lavfi",
            "-i",
        ])
        .arg("sine=frequency=330:sample_rate=48000:duration=30")
        .arg(&tone)
        .stdin(Stdio::null())
        .status()
        .context("failed to start ffmpeg")?;
    if !status.success() {
        bail!("ffmpeg could not write the music of the sequence");
    }
    let tenth = ae_batch::sequence_preview(
        &store,
        &sounds(work)?,
        &work.join("cache"),
        ae_export::ExportPreset::Original,
    )?
    .clips
    .get(9)
    .map(|clip| clip.start_us)
    .context("the sequence has fewer than 10 clips")?;
    let added = ae_tracks::probe_file(Path::new("ffprobe"), &tone)?;
    ae_tracks::music::add_music(
        &mut store,
        ae_tracks::Track::Sequence,
        added.file,
        None,
        tenth + 100_000,
    )?;
    Ok((project, rates))
}

/// The clips of `spec` in the sequence of `store`, each with its cuts.
fn place_clips(
    store: &mut ae_store::ProjectStore,
    assets: &[ae_core::project::MediaAsset],
    rates: [f64; 3],
    spec: &ProjectSpec,
    entry: &dyn Fn(usize) -> Option<ae_core::sequence::TransitionKind>,
) -> Result<()> {
    use ae_core::ops::SourceRange;
    for (index, &(video, first, frames)) in (spec.clips)(rates).iter().enumerate() {
        let fps = rates[video];
        let asset = &assets[video];
        let source = SourceRange::new(at(first, fps), at(first + frames, fps));
        if index == 0 {
            ae_sequence::start(store, std::slice::from_ref(asset), "sequence.start")?;
            let id = ae_sequence::Sequence::read(store)?
                .clips
                .first()
                .context("the sequence started without its clip")?
                .id;
            ae_sequence::trim(store, id, source)?;
        } else {
            ae_sequence::insert(store, asset, source, index)?;
        }
        for &(from, to) in spec.cuts {
            let cut = SourceRange::new(at(first + from, fps), at(first + to, fps));
            ae_cuts::cut_range(store, asset, cut)?;
        }
    }
    transitions(store, entry)
}

/// For development only, as `PARECEREDIT_ACCEPT_ONLY`: with
/// `PARECEREDIT_TRANSITIONS` (`dissolve` or `black`), every clip but the
/// first of the projects of Sprint 14 comes in by that transition; the
/// proof of the preview of the transitions (ADR 0030, item 12) read the
/// passages of such a project. No accept of record sets it: the accept of
/// Sprint 16 names its transitions itself.
fn env_transition() -> Result<Option<ae_core::sequence::TransitionKind>> {
    use ae_core::sequence::TransitionKind;
    Ok(match std::env::var("PARECEREDIT_TRANSITIONS").as_deref() {
        Ok("dissolve") => Some(TransitionKind::Dissolve),
        Ok("black") => Some(TransitionKind::Black),
        Ok(other) => bail!("PARECEREDIT_TRANSITIONS is dissolve or black, not `{other}`"),
        Err(_) => None,
    })
}

/// Puts `entry` of each clip, by its position, of 500 ms.
fn transitions(
    store: &mut ae_store::ProjectStore,
    entry: &dyn Fn(usize) -> Option<ae_core::sequence::TransitionKind>,
) -> Result<()> {
    use ae_core::sequence::{Transition, DEFAULT_TRANSITION};
    let ids: Vec<_> = ae_sequence::Sequence::read(store)?
        .clips
        .iter()
        .map(|clip| clip.id)
        .collect();
    for (index, id) in ids.into_iter().enumerate() {
        if let Some(kind) = entry(index) {
            ae_sequence::set_transition(
                store,
                id,
                Transition {
                    kind,
                    duration: DEFAULT_TRANSITION,
                },
            )?;
        }
    }
    Ok(())
}

/// The catalogue of sounds of a probe: empty, under `work`.
pub(crate) fn sounds(work: &Path) -> Result<ae_effects::Catalog> {
    Ok(ae_effects::Catalog::load(
        &work.join("biblioteca"),
        &work.join("importados"),
    )?)
}

/// Frames per second of the sequence.
fn rate_of(preview: &ae_batch::SequencePreview) -> f64 {
    let rate = preview.rate.as_rational();
    rate.num() as f64 / rate.den() as f64
}

/// Where the export starts each clip, counted here: it joins the segments
/// of the clips, each its kept frames at the rate of the sequence, so a
/// clip starts after the frames of those before it.
fn export_starts(preview: &ae_batch::SequencePreview) -> Vec<i64> {
    let fps = rate_of(preview);
    let mut frames = 0i64;
    preview
        .clips
        .iter()
        .map(|clip| {
            let start = (frames as f64 / fps * 1e6).round() as i64;
            frames += clip
                .kept_frames
                .iter()
                .map(|span| span.end - span.start)
                .sum::<i64>();
            start
        })
        .collect()
}

/// The largest distance, in µs, between `used` and the starts of the
/// export, clip by clip.
fn worst_distance(used: &[i64], export: &[i64]) -> i64 {
    used.iter()
        .zip(export)
        .map(|(used, export)| (used - export).abs())
        .max()
        .unwrap_or(i64::MAX)
}

/// S14-relógio (ADR 0027, item 9a): the start the preview gives the music
/// of each clip is where the export starts its segment, as counted here.
/// The control feeds the same check the microsecond of the timeline, which
/// drifts from the export over clips off the grid of frames.
fn clock_metrics(project: &Path, work: &Path) -> Result<Vec<Metric>> {
    let store = ae_store::ProjectStore::open(project)?;
    let preview = ae_batch::sequence_preview(
        &store,
        &sounds(work)?,
        &work.join("cache"),
        ae_export::ExportPreset::Original,
    )?;
    let fps = rate_of(&preview);
    let export = export_starts(&preview);
    let used: Vec<i64> = preview.clips.iter().map(|clip| clip.export_at_us).collect();
    let timeline: Vec<i64> = preview.clips.iter().map(|clip| clip.start_us).collect();
    let worst = worst_distance(&used, &export);
    let drift = worst_distance(&timeline, &export);
    let frames = |us: i64| us as f64 * fps / 1e6;
    Ok(vec![
        Metric {
            id: "S14-relogio".into(),
            description: "início que a prévia dá à música de cada clipe, contra o início do \
                          segmento na exportação (quadros dos clipes anteriores na taxa da \
                          sequência); 51 clipes de vídeos de 30, 25 e 30 fps, com um corte \
                          dentro de cada"
                .into(),
            value: worst as f64,
            unit: "µs (pior clipe)".into(),
            // The library counts in integers and this count in floats.
            target: "<= 1".into(),
            pass: preview.clips.len() == 51 && worst <= 1,
            note: Some(format!(
                "{} clipes a {}/{} fps; a posição na timeline chega a {:.2} quadro da \
                 exportação (registrado: o relógio da exportação vale, item 9a)",
                preview.clips.len(),
                preview.rate.as_rational().num(),
                preview.rate.as_rational().den(),
                frames(drift)
            )),
        },
        Metric {
            id: "S14-relogio-controle".into(),
            description: "controle: a mesma conta com a posição de cada clipe na timeline \
                          precisa reprovar"
                .into(),
            value: drift as f64,
            unit: "µs (pior clipe)".into(),
            target: "> 1 (reprova)".into(),
            pass: drift > 1,
            note: Some(format!("{:.2} quadro", frames(drift))),
        },
    ])
}

/// The report of the probe of the sequence of the project, run with the
/// clips waiting (`standby`) or not, its data under `data`.
pub(crate) fn passage_probe(
    root: &Path,
    work: &Path,
    project: &Path,
    standby: bool,
    data: &Path,
) -> Result<Value> {
    let name = if standby { "com-espera" } else { "controle" };
    // The control also breaks the voice of one clip: S14-A2-camadas must
    // see its frames (item 11, clarification of the audit).
    let mode = if standby {
        Value::Null
    } else {
        serde_json::json!({ "breakVoice": BROKEN_VOICE_CLIP })
    };
    project_probe(root, work, project, name, standby, mode, data)
}

/// Runs the probe of the app on `project` (named `name` in its files and
/// in `logs/`), with the subtitles plan `captions` or none, and checks the
/// app got it ready.
pub(crate) fn project_probe(
    root: &Path,
    work: &Path,
    project: &Path,
    name: &str,
    standby: bool,
    mode: Value,
    data: &Path,
) -> Result<Value> {
    let config = work.join(format!("sonda-projeto-{name}.json"));
    let mut fields = serde_json::json!({
        "videos": [],
        "clips": [],
        "standby": standby,
        "projectPath": project.to_string_lossy(),
    });
    // The mode of the probe: `captions` (S14-A1) or `dump` (S14-A3).
    if let (Some(fields), Value::Object(mode)) = (fields.as_object_mut(), mode) {
        fields.extend(mode);
    }
    fs::write(&config, serde_json::to_string_pretty(&fields)?)?;
    let report = work.join(format!("sonda-projeto-{name}-resultado.json"));
    let text = crate::sprint00::run_probe_with(
        root,
        data,
        &report,
        &[("PARECEREDIT_PROBE_SEQUENCE", config.as_os_str())],
    )?;
    fs::copy(
        &report,
        root.join(format!("logs/s14-sonda-projeto-{name}.json")),
    )?;
    let value: Value = serde_json::from_str(&text)
        .with_context(|| format!("the probe report is not the project one: {text:.200}"))?;
    if value.get("ready").and_then(Value::as_bool) != Some(true) {
        bail!(
            "the app did not get the project ready: {}",
            value
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("no reason")
        );
    }
    Ok(value)
}

/// The jumps over the cuts inside the clips, by the rule of
/// S2-previa-pulos: the second frame after the cut, and the delay.
#[derive(Debug, Default)]
pub(crate) struct Jumps {
    pub(crate) total: usize,
    pub(crate) on_time: usize,
    pub(crate) wrong: usize,
}

pub(crate) fn judge_jumps(report: &Value) -> Result<Jumps> {
    let jumps = report
        .get("jumps")
        .and_then(Value::as_array)
        .context("the probe reported no jumps")?;
    let mut judged = Jumps {
        total: jumps.len(),
        ..Jumps::default()
    };
    for jump in jumps {
        let get = |key: &str| {
            jump.get(key)
                .and_then(Value::as_f64)
                .with_context(|| format!("a jump without {key}"))
        };
        let right = (get("resumedTime")? - get("expectedTime")?).abs() < 0.5 / get("fps")?;
        judged.wrong += usize::from(!right);
        judged.on_time += usize::from(right && get("delayFrames")?.abs() <= 1.0);
    }
    Ok(judged)
}

/// The clip whose voice the control run of the passages breaks.
const BROKEN_VOICE_CLIP: u64 = 10;

/// Frames of the stage on screen whose subtitles, colour or voice are of
/// another clip than its picture, or failed to load (`FAILED_LAYER`), or
/// whose stage is not the one the screen shows by opacity (item 11), out of
/// all of them; and how many of the wrong ones are of `clip`.
pub(crate) fn layer_swaps(report: &Value, clip_of_interest: u64) -> Result<(usize, usize, usize)> {
    let samples = report
        .get("samples")
        .and_then(Value::as_array)
        .context("the probe reported no samples")?;
    let wrong: Vec<&Value> = samples
        .iter()
        .filter(|sample| {
            let clip = sample.get("clip").and_then(Value::as_i64);
            let layers = sample.get("layers").and_then(Value::as_array);
            let element = sample.get("element").and_then(Value::as_u64);
            let opacity = sample.get("opacity").and_then(Value::as_array);
            let screen = match (element, opacity) {
                (Some(element), Some(opacity)) if opacity.len() == 2 => {
                    let of = |index: u64| opacity[index as usize].as_str();
                    of(element) != Some("0") && of(1 - element.min(1)) == Some("0")
                }
                _ => false,
            };
            match (clip, layers) {
                (Some(clip), Some(layers)) => {
                    !screen
                        || layers.len() != 4
                        || layers.iter().any(|layer| layer.as_i64() != Some(clip))
                }
                _ => true,
            }
        })
        .collect();
    let of_interest = wrong
        .iter()
        .filter(|sample| sample.get("clip").and_then(Value::as_u64) == Some(clip_of_interest))
        .count();
    Ok((wrong.len(), samples.len(), of_interest))
}

/// Per clip, the share of the settled samples of the voice and of the music
/// within one frame (1/30 s) of the picture, with the expected position
/// moved by `shift` seconds (the control of item 13 uses 0.1). A sample
/// whose sound is paused counts as off. Clips without music count only by
/// their voice.
pub(crate) fn sound_shares(report: &Value, shift: f64) -> Result<Vec<(usize, f64, Option<f64>)>> {
    let samples = report
        .get("samples")
        .and_then(Value::as_array)
        .context("the probe reported no samples")?;
    let mut by_clip: std::collections::BTreeMap<usize, (usize, usize, usize, usize)> =
        std::collections::BTreeMap::new();
    let within =
        |delta: Option<f64>| delta.is_some_and(|delta| (delta - shift).abs() <= 1.0 / 30.0);
    for sample in samples {
        if sample.get("settled").and_then(Value::as_bool) != Some(true) {
            continue;
        }
        let clip = sample
            .get("clip")
            .and_then(Value::as_u64)
            .context("a sample without its clip")? as usize;
        let entry = by_clip.entry(clip).or_default();
        entry.0 += 1;
        entry.1 += usize::from(within(sample.get("voice").and_then(Value::as_f64)));
        for music in sample
            .get("music")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            entry.2 += 1;
            entry.3 += usize::from(within(music.as_f64()));
        }
    }
    Ok(by_clip
        .into_iter()
        .map(|(clip, (voices, voice_ok, musics, music_ok))| {
            (
                clip,
                voice_ok as f64 / voices.max(1) as f64,
                (musics > 0).then(|| music_ok as f64 / musics as f64),
            )
        })
        .collect())
}

/// The bound of the frame of a jump (ADR 0027, item 13, 3rd cycle). On
/// that frame the WebView2 gives as `expectedDisplayTime` its
/// `presentationTime`, before its own callback; nothing was dropped, so it
/// is on screen at the first refresh from the callback (where the probe
/// puts it) or, at the latest, one refresh later. Returns, over the settled
/// samples: the frames of a jump with music, the misses of the music at the
/// early and at the late end, the refresh measured, the voice misses on
/// frames whose callback came late and on the others.
struct JumpBound {
    jumps: usize,
    early: usize,
    late: usize,
    both: usize,
    refresh_ms: f64,
    voice_late_callback: usize,
    voice_other: usize,
}

fn jump_bound(report: &Value) -> Result<JumpBound> {
    let samples = report
        .get("samples")
        .and_then(Value::as_array)
        .context("the probe reported no samples")?;
    let lead = |sample: &Value| -> Option<f64> {
        let display = sample.get("displayTime").and_then(Value::as_f64)?;
        let callback = sample.get("callbackTime").and_then(Value::as_f64)?;
        Some(display - callback)
    };
    let mut leads: Vec<f64> = samples
        .iter()
        .filter_map(lead)
        .filter(|&ms| ms > 8.0)
        .collect();
    leads.sort_by(f64::total_cmp);
    let refresh_ms = leads.get(leads.len() / 2).copied().unwrap_or(1000.0 / 60.0);
    let within = |delta: f64| delta.abs() <= 1.0 / 30.0;
    let mut bound = JumpBound {
        jumps: 0,
        early: 0,
        late: 0,
        both: 0,
        refresh_ms,
        voice_late_callback: 0,
        voice_other: 0,
    };
    for sample in samples {
        if sample.get("settled").and_then(Value::as_bool) != Some(true) {
            continue;
        }
        let gap = lead(sample);
        let jump = gap.is_some_and(|ms| ms < -2.0);
        let voice = sample.get("voice").and_then(Value::as_f64);
        if !voice.is_some_and(within) {
            if gap.is_some_and(|ms| ms < 8.0) {
                bound.voice_late_callback += 1;
            } else {
                bound.voice_other += 1;
            }
        }
        for music in sample
            .get("music")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let delta = music.as_f64();
            if jump {
                bound.jumps += 1;
                let early = delta.is_some_and(within);
                let late = delta.is_some_and(|delta| within(delta + refresh_ms / 1000.0));
                bound.early += usize::from(!early);
                bound.late += usize::from(!late);
                bound.both += usize::from(!early && !late);
            }
        }
    }
    Ok(bound)
}

/// The guard of the ressalva of S14-A4 (ADR 0028), written after all the
/// runs: for each clip and each sound (the voice, each piece of music), the
/// median of its settled samples within 1/30 s, and every one of them within
/// 2/30 s (a paused sound is out). Each measured cause moves a sample by at
/// most a frame or a refresh; a clip off as a whole moves its median.
/// `shift` moves every sound of one clip (`clip`, seconds) away from the
/// picture, on the side of its own median, for the controls: a clip whose
/// sound sits `by` further off than it was must fail. Returns whether it passes, the clips that fail, the worst
/// sample and the worst median, in ms.
pub(crate) fn ressalva_guard(
    report: &Value,
    shift: Option<(u64, f64)>,
) -> Result<(bool, Vec<u64>, f64, f64)> {
    let samples = report
        .get("samples")
        .and_then(Value::as_array)
        .context("the probe reported no samples")?;
    // (clip, sound) -> deltas; a paused sound is None.
    let mut sounds: std::collections::BTreeMap<(u64, usize), Vec<Option<f64>>> = Default::default();
    for sample in samples {
        if sample.get("settled").and_then(Value::as_bool) != Some(true) {
            continue;
        }
        let clip = sample.get("clip").and_then(Value::as_u64).unwrap_or(0);
        let voice = sample.get("voice").and_then(Value::as_f64);
        sounds.entry((clip, 0)).or_default().push(voice);
        for (index, music) in sample
            .get("music")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
        {
            sounds
                .entry((clip, index + 1))
                .or_default()
                .push(music.as_f64());
        }
    }
    let (mut failing, mut worst_sample, mut worst_median) = (Vec::new(), 0.0_f64, 0.0_f64);
    let median_of = |known: &mut Vec<f64>| {
        known.sort_by(f64::total_cmp);
        known.get(known.len() / 2).copied().unwrap_or(f64::INFINITY)
    };
    for ((clip, _), deltas) in &sounds {
        let mut known: Vec<f64> = deltas.iter().flatten().copied().collect();
        if let Some((shifted, by)) = shift {
            if shifted == *clip {
                let away = if median_of(&mut known.clone()) < 0.0 {
                    -by
                } else {
                    by
                };
                for delta in &mut known {
                    *delta += away;
                }
            }
        }
        let median = median_of(&mut known);
        let widest = if known.len() < deltas.len() {
            f64::INFINITY
        } else {
            known
                .iter()
                .fold(0.0_f64, |widest, delta| widest.max(delta.abs()))
        };
        worst_sample = worst_sample.max(widest);
        worst_median = worst_median.max(median.abs());
        if median.abs() > 1.0 / 30.0 || widest > 2.0 / 30.0 {
            failing.push(*clip);
        }
    }
    failing.dedup();
    Ok((
        !sounds.is_empty() && failing.is_empty(),
        failing,
        worst_sample * 1000.0,
        worst_median * 1000.0,
    ))
}

/// The clip with the fewest settled samples, for the controls of the guard.
fn smallest_clip(report: &Value) -> Option<u64> {
    let mut counts: std::collections::BTreeMap<u64, usize> = Default::default();
    for sample in report
        .get("samples")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if sample.get("settled").and_then(Value::as_bool) == Some(true) {
            *counts
                .entry(sample.get("clip").and_then(Value::as_u64).unwrap_or(0))
                .or_default() += 1;
        }
    }
    counts
        .into_iter()
        .min_by_key(|&(_, count)| count)
        .map(|(clip, _)| clip)
}

/// Every settled sample of the voice or of the music off by more than a
/// frame, for the note of S14-A4 (the per-clip breakdown the audit asked
/// for): clip, its rate, the time of its video, what was off and by how
/// much, and whether it is the frame of a jump over a cut.
fn sound_misses(report: &Value) -> Result<Vec<String>> {
    let samples = report
        .get("samples")
        .and_then(Value::as_array)
        .context("the probe reported no samples")?;
    let clips = report.get("clips").and_then(Value::as_array);
    let mut misses = Vec::new();
    let mut previous: Option<(u64, f64)> = None;
    for sample in samples {
        let clip = sample.get("clip").and_then(Value::as_u64).unwrap_or(0);
        let time = sample
            .get("mediaTime")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let fps = clips
            .and_then(|clips| clips.get(clip as usize))
            .and_then(|clip| clip.get("fps"))
            .and_then(Value::as_f64)
            .unwrap_or(30.0);
        let jump = previous.is_some_and(|(before, at)| before == clip && time - at > 1.5 / fps);
        previous = Some((clip, time));
        if sample.get("settled").and_then(Value::as_bool) != Some(true) {
            continue;
        }
        let sounds = std::iter::once(("voz", sample.get("voice").cloned())).chain(
            sample
                .get("music")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|music| ("música", Some(music.clone()))),
        );
        for (what, delta) in sounds {
            let delta = delta.as_ref().and_then(Value::as_f64);
            let off = match delta {
                None => "parada".to_owned(),
                Some(delta) if delta.abs() > 1.0 / 30.0 => format!("{:+.1} ms", delta * 1000.0),
                Some(_) => continue,
            };
            misses.push(format!(
                "clipe {clip} ({fps:.0} fps) {time:.3} s {what} {off}{}",
                if jump { " no pulo" } else { "" }
            ));
        }
    }
    Ok(misses)
}

/// Over all the settled samples, for the note of S14-A4: of the voice and
/// of the music, how many are within a frame, of how many, and the worst
/// distance in ms (a paused sound counts as off and has no distance).
fn sound_totals(report: &Value) -> Result<[(usize, usize, f64); 2]> {
    let samples = report
        .get("samples")
        .and_then(Value::as_array)
        .context("the probe reported no samples")?;
    let mut totals = [(0, 0, 0.0_f64); 2];
    let mut add = |kind: usize, delta: Option<f64>| {
        let total = &mut totals[kind];
        total.1 += 1;
        if let Some(delta) = delta {
            total.0 += usize::from(delta.abs() <= 1.0 / 30.0);
            total.2 = total.2.max(delta.abs() * 1000.0);
        }
    };
    for sample in samples {
        if sample.get("settled").and_then(Value::as_bool) != Some(true) {
            continue;
        }
        add(0, sample.get("voice").and_then(Value::as_f64));
        for music in sample
            .get("music")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            add(1, music.as_f64());
        }
    }
    Ok(totals)
}

/// S14-A2 and S14-A4 (items 11 and 13): the probe of the app on the real
/// project, with the clips waiting, and the same probe without (the
/// control of S13-A1, recorded only).
fn passage_metrics(root: &Path, work: &Path, project: &Path) -> Result<Vec<Metric>> {
    let data = crate::sprint00::fresh_app_data(&work.join("app"))?;
    let report = passage_probe(root, work, project, true, &data)?;
    // The same data: the proxies and the voices are in its cache already.
    let control = passage_probe(root, work, project, false, &data)?;
    let finished = report.get("finished").and_then(Value::as_bool) == Some(true);
    let clips = report
        .get("clips")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);

    let passages = crate::sprint13::judge_passages(&report)?;
    let control_passages = crate::sprint13::judge_passages(&control)?;
    let needed = (passages.total as f64 * 0.95).ceil() as usize;
    let jumps = judge_jumps(&report)?;
    let jumps_needed = (jumps.total as f64 * 0.95).ceil() as usize;
    let (swaps, frames, _) = layer_swaps(&report, BROKEN_VOICE_CLIP)?;
    let (control_swaps, control_frames, broken) = layer_swaps(&control, BROKEN_VOICE_CLIP)?;

    let shares = sound_shares(&report, 0.0)?;
    let shifted = sound_shares(&report, 0.1)?;
    let bound = jump_bound(&report)?;
    let guard = ressalva_guard(&report, None)?;
    let smallest = smallest_clip(&report);
    let control_100 = ressalva_guard(&report, smallest.map(|clip| (clip, 0.1)))?;
    let control_40 = ressalva_guard(&report, smallest.map(|clip| (clip, 0.04)))?;
    let passes = |shares: &[(usize, f64, Option<f64>)]| {
        !shares.is_empty()
            && shares
                .iter()
                .all(|(_, voice, music)| *voice >= 0.95 && music.is_none_or(|music| music >= 0.95))
    };
    let worst_voice = shares.iter().map(|share| share.1).fold(1.0, f64::min);
    let worst_music = shares
        .iter()
        .filter_map(|share| share.2)
        .fold(1.0, f64::min);
    let with_music = shares.iter().filter(|share| share.2.is_some()).count();
    let music_failing: Vec<String> = shares
        .iter()
        .filter(|share| share.2.is_some_and(|music| music < 0.95))
        .map(|share| share.0.to_string())
        .collect();
    let [voice_total, music_total] = sound_totals(&report)?;

    Ok(vec![
        Metric {
            id: "S14-A2".into(),
            description: "passagens entre vídeos na prévia da sequência com legendas, voz e \
                          cor ligadas, em dia (|atraso| <= 1 quadro) e no quadro certo; 51 \
                          clipes de um projeto real que alternam 3 vídeos (30, 25 e 30 fps)"
                .into(),
            value: passages.on_time as f64,
            unit: format!("de {}", passages.total),
            target: format!(">= {needed} e 0 quadros errados"),
            pass: finished
                && clips == 51
                && passages.total >= 50
                && passages.wrong == 0
                && passages.on_time >= needed,
            note: Some(format!(
                "atraso de {:.2} a {:.2} quadro; {} errados ({} sem os quadros da regra); \
                 sonda do app (WebView2) sobre o projeto aberto como o app abre",
                passages.earliest, passages.latest, passages.wrong, passages.not_found
            )),
        },
        Metric {
            id: "S14-A2-pulos".into(),
            description: "pulos dos cortes dentro dos clipes, pela regra do S2-previa-pulos (o \
                          segundo quadro depois do corte, |atraso| <= 1 quadro)"
                .into(),
            value: jumps.on_time as f64,
            unit: format!("de {}", jumps.total),
            target: format!(">= {jumps_needed} e 0 quadros errados"),
            pass: jumps.total >= 50 && jumps.wrong == 0 && jumps.on_time >= jumps_needed,
            note: Some(format!("{} no quadro errado", jumps.wrong)),
        },
        Metric {
            id: "S14-A2-camadas".into(),
            description: "quadros do palco na tela com a legenda, a cor ou a voz de outro clipe \
                          que o da imagem"
                .into(),
            value: swaps as f64,
            unit: format!("de {frames} quadros"),
            target: "0".into(),
            pass: frames > 0 && swaps == 0,
            note: None,
        },
        Metric {
            id: "S14-A2-camadas-controle".into(),
            description: format!(
                "controle: na sonda sem espera, a voz do clipe {BROKEN_VOICE_CLIP} aponta para um \
                 arquivo que não existe; os quadros desse clipe precisam contar como errados"
            ),
            value: broken as f64,
            unit: format!("quadros do clipe {BROKEN_VOICE_CLIP} contados"),
            target: "> 0".into(),
            pass: broken > 0,
            note: Some(format!(
                "{control_swaps} de {control_frames} quadros errados na sonda sem espera"
            )),
        },
        Metric {
            id: "S14-A2-controle".into(),
            description: "controle: a mesma sonda sem espera; registrado, não reprova".into(),
            value: control_passages.on_time as f64,
            unit: format!("de {}", control_passages.total),
            target: "registrado (ADR 0025, item 19)".into(),
            pass: true,
            note: Some(format!(
                "atraso de {:.2} a {:.2} quadro; {} errados",
                control_passages.earliest, control_passages.latest, control_passages.wrong
            )),
        },
        Metric {
            id: "S14-A4".into(),
            description: "voz tratada e música da sequência a até 1 quadro (1/30 s) da imagem, a \
                          partir do 3º quadro de cada clipe; a música contra o tempo da \
                          exportação do quadro (item 9a)"
                .into(),
            value: (worst_voice.min(worst_music) * 1000.0).round() / 10.0,
            unit: "% (pior clipe)".into(),
            target: ">= 95 em todo clipe, voz e música".into(),
            pass: shares.len() == clips && with_music > 0 && passes(&shares),
            note: Some(format!(
                "pior voz {:.1} %, pior música {:.1} % ({} clipes com música; abaixo de 95 %: \
                 [{}]); amostras a até 1 quadro: voz {} de {} (pior {:.0} ms), música {} de {} \
                 (pior {:.0} ms); com ≥ 8 amostras por clipe, 95 % é nenhuma falta no clipe; \
                 faltas: [{}]",
                worst_voice * 100.0,
                worst_music * 100.0,
                with_music,
                music_failing.join(", "),
                voice_total.0,
                voice_total.1,
                voice_total.2,
                music_total.0,
                music_total.1,
                music_total.2,
                sound_misses(&report)?.join("; "),
            )),
        },
        Metric {
            id: "S14-A4-controle".into(),
            description: "controle: a mesma conta com o esperado deslocado de 100 ms precisa \
                          reprovar"
                .into(),
            value: f64::from(u8::from(passes(&shifted))),
            unit: "passou (1) ou não (0)".into(),
            target: "0".into(),
            pass: !passes(&shifted),
            note: None,
        },
        Metric {
            id: "S14-A4-pulo".into(),
            description: "diagnóstico: a música no quadro do pulo de um corte, nas duas pontas \
                          do instante possível na tela (o callback e 1 refresh depois); e a \
                          proposta de critério do item 13, registrada e não aplicada"
                .into(),
            value: bound.both as f64,
            unit: format!("de {} quadros de pulo fora nas duas pontas", bound.jumps),
            target: "registrado (não reprova)".into(),
            pass: true,
            note: Some(format!(
                "refresh medido {:.1} ms; quadros de pulo com música fora de 1 quadro: {} na \
                 ponta cedo (a regra de hoje), {} na tardia, {} nas duas; voz fora de 1 \
                 quadro: {} em quadros com o callback atrasado (menos de 8 ms antes da tela), \
                 {} nos outros",
                bound.refresh_ms,
                bound.early,
                bound.late,
                bound.both,
                bound.voice_late_callback,
                bound.voice_other,
            )),
        },
        Metric {
            id: "S14-A4-ressalva".into(),
            description: "diagnóstico: a guarda da ressalva (ADR 0028), escrita depois de todas \
                          as rodadas: em cada clipe e cada som, mediana a até 1 quadro e toda \
                          amostra a até 2 quadros"
                .into(),
            value: f64::from(u8::from(guard.0)),
            unit: "passou (1) ou não (0)".into(),
            target: "registrado (não reprova; o S14-A4 segue a regra do ADR 0027)".into(),
            pass: true,
            note: Some(format!(
                "pior amostra {:.1} ms, pior mediana {:.1} ms; clipes reprovados: {:?}",
                guard.2, guard.3, guard.1
            )),
        },
        Metric {
            id: "S14-A4-ressalva-controle".into(),
            description: "controle da guarda: o clipe com menos amostras deslocado 100 ms e \
                          40 ms precisa reprovar nos dois"
                .into(),
            value: f64::from(u8::from(!control_100.0 && !control_40.0)),
            unit: "reprovou nos dois (1) ou não (0)".into(),
            target: "1".into(),
            pass: !control_100.0 && !control_40.0,
            note: Some(format!(
                "clipe {:?}; 100 ms reprova os clipes {:?}; 40 ms reprova os clipes {:?}",
                smallest, control_100.1, control_40.1
            )),
        },
    ])
}

/// The project of S14-A1 and S14-A5 (items 10 and 14): three clips of 6 s,
/// one of each video, so the sequence joins 30 to 25 and 25 to 30 fps, two
/// cuts inside each, and the animated subtitles of social-media.
const CAPTIONS_PROJECT: ProjectSpec = ProjectSpec {
    file: "projeto das legendas.autoedit",
    clips: caption_clips,
    cuts: &[(40, 46), (100, 104)],
    template: "social-media",
    videos: VIDEOS,
    layers: Layers::Captions,
};

fn caption_clips(rates: [f64; 3]) -> Vec<ProbeClip> {
    [(0, 1.0), (1, 2.0), (2, 2.0)]
        .into_iter()
        .map(|(video, second)| {
            let fps = rates[video];
            (
                video,
                (second * fps).round() as i64,
                (6.0 * fps).round() as i64,
            )
        })
        .collect()
}

/// A clip of the project, as the xtask places it: where the export starts
/// it in frames of the sequence, the frames it keeps on the grid of the
/// sequence (the subtitles of the stage draw on it), and the frames of its
/// video it keeps, at the rate of the video.
pub(crate) struct PlacedClip {
    pub(crate) export_frame: i64,
    pub(crate) kept: Vec<ae_core::timemap::FrameSpan>,
    pub(crate) fps: f64,
    pub(crate) native: Vec<i64>,
    /// The subtitles of its video, in the output time of the clip, as the
    /// export burns them.
    scene: Option<ae_subtitles::Scene>,
}

pub(crate) fn placed_clips(
    project: &Path,
    work: &Path,
) -> Result<(Vec<PlacedClip>, ae_core::time::FrameRate)> {
    let store = ae_store::ProjectStore::open(project)?;
    let preview = ae_batch::sequence_preview(
        &store,
        &sounds(work)?,
        &work.join("cache"),
        ae_export::ExportPreset::Original,
    )?;
    let sequence_fps = rate_of(&preview);
    let mut clips = Vec::new();
    for clip in &preview.clips {
        let fps = clip
            .asset
            .probe
            .video
            .as_ref()
            .and_then(|video| video.frame_rate)
            .map(|rate| rate.num() as f64 / rate.den() as f64)
            .context("a clip without its rate")?;
        let map = &clip.edits.cuts;
        // The frames of the video the clip keeps: those whose start is kept.
        let first = (clip.source.start.0 as f64 * fps / 1e6).round() as i64;
        let last = (clip.source.end.0 as f64 * fps / 1e6).round() as i64;
        let native = (first..last)
            .filter(|&frame| {
                let start = Micros((frame as f64 / fps * 1e6).round() as i64 + 1);
                map.to_output(start).is_some()
            })
            .collect();
        clips.push(PlacedClip {
            export_frame: (clip.export_at_us as f64 * sequence_fps / 1e6).round() as i64,
            kept: clip.kept_frames.clone(),
            fps,
            native,
            scene: clip.edits.scene.clone(),
        });
    }
    Ok((clips, preview.rate))
}

/// The output frame of the clip and the time its subtitles show for the
/// frame of its video at `media_time` (as `outputFrame` of the layer).
fn caption_frame(
    clip: &PlacedClip,
    media_time: f64,
    rate: ae_core::time::FrameRate,
) -> Option<(i64, i64)> {
    let ratio = rate.as_rational();
    let fps = ratio.num() as f64 / ratio.den() as f64;
    let frame = (media_time * fps).round() as i64;
    let output = crate::sprint04::output_frame(&clip.kept, frame)?;
    Some((output, rate.frame_start(output)?.0))
}

/// Exports the sequence of `project` to `output`, as the app does, at the
/// constant quality `quality`, or that of the preset.
pub(crate) fn export_project(
    project: &Path,
    work: &Path,
    output: &Path,
    quality: Option<u8>,
) -> Result<()> {
    let store = ae_store::ProjectStore::open(project)?;
    let encoders = ae_media::available_h264_encoders(Path::new("ffmpeg"));
    let models = ae_transcribe::ModelStore::new(work.join("modelos"));
    let catalog = sounds(work)?;
    let fonts = ae_subtitles::builtin_fonts();
    let env = ae_batch::Environment {
        ffmpeg: Path::new("ffmpeg"),
        ffprobe: Path::new("ffprobe"),
        cache: &work.join("cache"),
        models: &models,
        fonts: &fonts,
        encoders: &encoders,
        use_gpu: false,
        sounds: &catalog,
        luts: &work.join("luts"),
    };
    ae_batch::export_sequence(
        &store,
        output,
        ae_export::ExportSettings {
            quality: quality.map(ae_export::Quality::Constant),
            ..ae_export::ExportSettings::default()
        },
        &env,
        &ae_tasks::CancelToken::new(),
        |_| {},
    )?;
    Ok(())
}

/// Fraction of the pixels of the export frame `with` (subtitles burnt in)
/// that differ by more than the tolerance of S4-A1 from the capture `rgba`
/// of the layer (at `x`, `y`, `width` × `height`) laid over the export
/// frame `without` subtitles, over the whole frame.
///
/// The picture under the layer is the export's own, so only the subtitles
/// are compared. Outside the crop the layer draws nothing, and the two
/// encodings of the noisy picture differ there by more than the tolerance
/// in about 1 % of the pixels; so outside the crop a pixel counts only
/// where the native engine, the one the export burns with (invariant 5),
/// draws the subtitle of that frame (`burnt`, one flag a pixel), at the
/// same tolerance. A subtitle of the export the preview did not draw fails,
/// crop or no crop (item 10, clarification of the audit).
fn caption_difference(
    with: &[u8],
    without: &[u8],
    frame_width: usize,
    crop: (usize, usize, usize, usize),
    rgba: &[u8],
    burnt: &[bool],
) -> f64 {
    let (x0, y0, width, height) = crop;
    let pixels = with.len() / 3;
    let mut different = 0usize;
    for (index, (got, under)) in with
        .chunks_exact(3)
        .zip(without.chunks_exact(3))
        .enumerate()
    {
        let (x, y) = (index % frame_width, index / frame_width);
        if !(x >= x0 && y >= y0 && x < x0 + width && y < y0 + height) {
            if burnt.get(index) == Some(&true)
                && (0..3).any(|channel| {
                    got[channel].abs_diff(under[channel]) > crate::sprint04::PIXEL_TOLERANCE
                })
            {
                different += 1;
            }
            continue;
        }
        let mut expected = [under[0], under[1], under[2]];
        let at = ((y - y0) * width + (x - x0)) * 4;
        let alpha = u32::from(rgba[at + 3]);
        for channel in 0..3 {
            let over =
                u32::from(rgba[at + channel]) * alpha + u32::from(under[channel]) * (255 - alpha);
            expected[channel] = ((over + 127) / 255) as u8;
        }
        if (0..3).any(|channel| {
            got[channel].abs_diff(expected[channel]) > crate::sprint04::PIXEL_TOLERANCE
        }) {
            different += 1;
        }
    }
    different as f64 / pixels as f64
}

/// Where the native engine draws the subtitles of `scene` at `at_us` of the
/// output of the clip, on a frame of `width` × `height`: one flag a pixel.
fn burnt_mask(
    engine: &mut ae_subtitles::Engine,
    scene: Option<&ae_subtitles::Scene>,
    at_us: i64,
    width: usize,
    height: usize,
) -> Vec<bool> {
    let mut canvas = ae_subtitles::Canvas::new(width as u32, height as u32);
    if let Some(scene) = scene {
        engine.render_scene(scene, at_us, &mut canvas);
    }
    canvas
        .pixels()
        .chunks_exact(4)
        .map(|pixel| pixel[3] > 0)
        .collect()
}

/// The 20 frames of S14-A1, as (clip, frame of its video): the two sides of
/// each seam, then 16 spread over the three clips.
fn caption_samples(clips: &[PlacedClip]) -> Vec<(usize, i64)> {
    let mut samples = Vec::new();
    for index in 0..clips.len().saturating_sub(1) {
        if let (Some(&last), Some(&first)) =
            (clips[index].native.last(), clips[index + 1].native.first())
        {
            samples.push((index, last));
            samples.push((index + 1, first));
        }
    }
    let all: Vec<(usize, i64)> = clips
        .iter()
        .enumerate()
        .flat_map(|(index, clip)| clip.native.iter().map(move |&frame| (index, frame)))
        .filter(|sample| !samples.contains(sample))
        .collect();
    let spread = 20 - samples.len();
    for n in 0..spread {
        if let Some(&sample) = all.get((n * 2 + 1) * all.len() / (spread * 2)) {
            samples.push(sample);
        }
    }
    samples
}

/// S14-A1 and S14-A5 (items 10 and 14).
fn caption_metrics(root: &Path, work: &Path) -> Result<Vec<Metric>> {
    let (project, _rates) = build_project(root, work, &CAPTIONS_PROJECT)?;
    let (clips, rate) = placed_clips(&project, work)?;
    let samples = caption_samples(&clips);

    // The export with the subtitles, and the same project without them.
    let with = work.join("legendas-com.mp4");
    export_project(&project, work, &with, None)?;
    let bare_project = work.join("projeto das legendas sem legendas.autoedit");
    fs::copy(&project, &bare_project)?;
    {
        let mut store = ae_store::ProjectStore::open(&bare_project)?;
        for asset in store.assets()? {
            ae_captions::disable(&mut store, &asset)?;
        }
    }
    let without = work.join("legendas-sem.mp4");
    export_project(&bare_project, work, &without, None)?;

    // The probe of the app: the captures, then four passes of 15 s.
    let plan = serde_json::json!({
        "samples": samples
            .iter()
            .map(|&(clip, frame)| serde_json::json!({
                "clip": clip,
                "sourceUs": ((frame as f64 + 0.5) / clips[clip].fps * 1e6).round() as i64,
            }))
            .collect::<Vec<_>>(),
        "playFromUs": 500_000,
        "playMs": 15_000,
    });
    let data = crate::sprint00::fresh_app_data(&work.join("app-legendas"))?;
    let report = project_probe(
        root,
        work,
        &project,
        "legendas",
        true,
        serde_json::json!({ "captions": plan }),
        &data,
    )?;
    let captured = report
        .get("samples")
        .and_then(Value::as_array)
        .context("the probe reported no captures")?;
    if captured.len() != samples.len() {
        bail!("{} of {} frames captured", captured.len(), samples.len());
    }

    // S14-A1: each capture over the export without subtitles, against the
    // export with them; the control, against the export frame before.
    let info = ae_media::probe(Path::new("ffprobe"), &with)?;
    let video = info.video.as_ref().context("the export has no picture")?;
    let (width, height) = (video.width as usize, video.height as usize);
    let mut wanted = std::collections::BTreeSet::new();
    let mut expected = Vec::new();
    // Where the export burnt the subtitles of each frame, and of the frame
    // before it (of the clip before, at a seam), by the native engine.
    let mut engine = ae_subtitles::Engine::new(ae_subtitles::builtin_fonts());
    let mut masks = Vec::new();
    for &(clip, frame) in &samples {
        let placed = &clips[clip];
        let (output, at_us) = caption_frame(placed, frame as f64 / placed.fps, rate)
            .with_context(|| format!("frame {frame} of clip {clip} is not kept"))?;
        let export = placed.export_frame + output;
        wanted.insert(export);
        wanted.insert(export - 1);
        expected.push((export, at_us));
        let (before_clip, before_output) = if output > 0 {
            (placed, output - 1)
        } else {
            let previous = &clips[clip.checked_sub(1).context("a frame before the first")?];
            (previous, placed.export_frame - previous.export_frame - 1)
        };
        let before_us = rate
            .frame_start(before_output)
            .context("a frame before the start")?
            .0;
        masks.push((
            burnt_mask(&mut engine, placed.scene.as_ref(), at_us, width, height),
            burnt_mask(
                &mut engine,
                before_clip.scene.as_ref(),
                before_us,
                width,
                height,
            ),
        ));
    }
    let decode = |video: &Path| crate::sprint04::decode_frames(video, &wanted, width * height * 3);
    let (with_frames, without_frames) = (decode(&with)?, decode(&without)?);
    let frame_of = |frames: &[Vec<u8>], export: i64| -> Result<Vec<u8>> {
        let index = wanted
            .iter()
            .position(|&frame| frame == export)
            .context("an export frame was not decoded")?;
        Ok(frames[index].clone())
    };
    let mut aligned = Vec::new();
    let mut before = Vec::new();
    let mut empty = Vec::new();
    let mut crops = Vec::new();
    let mut late = Vec::new();
    let mut changed = 0usize;
    for (((capture, &(export, at_us)), &(clip, frame)), (mask, mask_before)) in
        captured.iter().zip(&expected).zip(&samples).zip(&masks)
    {
        if let Some(error) = capture.get("error").and_then(Value::as_str) {
            bail!("frame {frame} of clip {clip}: {error}");
        }
        let number = |key: &str| capture.get(key).and_then(Value::as_u64).unwrap_or(0) as usize;
        let crop = (number("x"), number("y"), number("width"), number("height"));
        let rgba = crate::sprint04::decode_base64(
            capture.get("pixels").and_then(Value::as_str).unwrap_or(""),
        )?;
        if rgba.len() != crop.2 * crop.3 * 4 {
            bail!(
                "capture of frame {frame} of clip {clip}: {} bytes for {}x{}",
                rgba.len(),
                crop.2,
                crop.3
            );
        }
        let drawn = capture.get("atUs").and_then(Value::as_i64);
        if drawn != Some(at_us) {
            late.push(format!(
                "clipe {clip}, quadro {frame}: {drawn:?} µs, esperado {at_us}"
            ));
        }
        let (on, under) = (
            frame_of(&with_frames, export)?,
            frame_of(&without_frames, export)?,
        );
        aligned.push(caption_difference(&on, &under, width, crop, &rgba, mask));
        crops.push(format!("{}x{}", crop.2, crop.3));
        // The control of the empty capture: on every frame where the native
        // engine draws a subtitle, a preview that drew nothing must fail.
        if mask.iter().any(|&pixel| pixel) {
            empty.push(caption_difference(
                &on,
                &under,
                width,
                (0, 0, 0, 0),
                &[],
                mask,
            ));
        }
        // The control of the frame before: only the frames whose subtitles,
        // as the native engine draws them, differ from those of the frame
        // before; the capture is laid over the export frame before.
        let moved = mask.iter().zip(mask_before).filter(|(a, b)| a != b).count() as f64
            / mask.len().max(1) as f64;
        if moved > crate::sprint04::MAX_DIFFERENT {
            changed += 1;
            let (on_before, under_before) = (
                frame_of(&with_frames, export - 1)?,
                frame_of(&without_frames, export - 1)?,
            );
            before.push(caption_difference(
                &on_before,
                &under_before,
                width,
                crop,
                &rgba,
                mask_before,
            ));
        }
    }
    let worst = aligned.iter().copied().fold(0.0, f64::max);
    let caught = before
        .iter()
        .filter(|&&fraction| fraction > crate::sprint04::MAX_DIFFERENT)
        .count();
    let empty_caught = empty
        .iter()
        .filter(|&&fraction| fraction > crate::sprint04::MAX_DIFFERENT)
        .count();
    let percents = |list: &[f64]| {
        list.iter()
            .map(|fraction| format!("{:.3}", fraction * 100.0))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut metrics = vec![
        Metric {
            id: "S14-A1".into(),
            description: "pixels que diferem entre a camada de legendas do palco na tela e a \
                          exportação da sequência, pior de 20 quadros (as 2 emendas, 30→25 e \
                          25→30 fps, e 16 espalhados; 2 cortes em cada clipe)"
                .into(),
            value: worst * 100.0,
            unit: "% do quadro".into(),
            target: "<= 0,5 e todo atUs no começo do quadro esperado".into(),
            pass: worst <= crate::sprint04::MAX_DIFFERENT && late.is_empty(),
            note: Some(format!(
                "template social-media; captura sobre o quadro da exportação sem legendas, \
                 contra o mesmo quadro com elas; tolerância {} por canal, fora do recorte só \
                 onde o motor nativo desenha a legenda do quadro; por quadro: {}; recorte por \
                 quadro: {}; {}",
                crate::sprint04::PIXEL_TOLERANCE,
                percents(&aligned),
                crops.join(", "),
                if late.is_empty() {
                    "todo atUs foi o começo do quadro esperado, no tempo do clipe".to_owned()
                } else {
                    late.join("; ")
                }
            )),
        },
        Metric {
            id: "S14-A1-controle".into(),
            description: "controle: as mesmas capturas contra o quadro anterior da exportação, \
                          nos quadros cuja legenda muda dele"
                .into(),
            value: caught as f64,
            unit: format!("de {changed}"),
            target: format!("= {changed} (todos reprovam)"),
            pass: changed > 0 && caught == changed,
            note: Some(format!("por quadro: {}", percents(&before))),
        },
        Metric {
            id: "S14-A1-controle-vazio".into(),
            description: "controle: uma captura vazia (a prévia sem legenda) em cada quadro em \
                          que o motor nativo desenha legenda"
                .into(),
            value: empty_caught as f64,
            unit: format!("de {}", empty.len()),
            target: format!("= {} (todos reprovam)", empty.len()),
            pass: !empty.is_empty() && empty_caught == empty.len(),
            note: Some(format!("por quadro: {}", percents(&empty))),
        },
    ];
    metrics.extend(animation_metrics(&report, &clips, rate)?);
    Ok(metrics)
}

/// S14-A5 (item 14): per pass, the frames of the videos the stage on screen
/// presented against the frames the clips keep between the first and the
/// last presented, and, in the passes with the layer, the redraws and the
/// presented frames whose own subtitle frame a worker drew.
fn animation_metrics(
    report: &Value,
    clips: &[PlacedClip],
    rate: ae_core::time::FrameRate,
) -> Result<Vec<Metric>> {
    let passes = report
        .get("passes")
        .and_then(Value::as_array)
        .context("the probe reported no passes")?;
    let mut worst_share = f64::INFINITY;
    let mut worst_sync = f64::INFINITY;
    let mut fewest_redraws = usize::MAX;
    let mut lines = Vec::new();
    for (number, pass) in passes.iter().enumerate() {
        let layer = pass.get("layer").and_then(Value::as_bool) == Some(true);
        let presented: Vec<(usize, f64)> = pass
            .get("presented")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|frame| Some((frame.get(0)?.as_u64()? as usize, frame.get(1)?.as_f64()?)))
            .collect();
        let (Some(&(first_clip, first_time)), Some(&(last_clip, last_time))) =
            (presented.first(), presented.last())
        else {
            bail!("pass {} presented no frame", number + 1);
        };
        let frame_of = |clip: usize, time: f64| (time * clips[clip].fps).round() as i64;
        let seen: std::collections::HashSet<(usize, i64)> = presented
            .iter()
            .map(|&(clip, time)| (clip, frame_of(clip, time)))
            .collect();
        // The entry of a clip after the first is on screen as its stage is
        // shown, parked there: no frame is presented for it then (item 11).
        let (from, to) = (
            frame_of(first_clip, first_time),
            frame_of(last_clip, last_time),
        );
        let mut expected = Vec::new();
        for (clip, placed) in clips
            .iter()
            .enumerate()
            .take(last_clip + 1)
            .skip(first_clip)
        {
            for (index, &frame) in placed.native.iter().enumerate() {
                if clip > first_clip && index == 0 {
                    continue;
                }
                if (clip == first_clip && frame < from) || (clip == last_clip && frame > to) {
                    continue;
                }
                expected.push((clip, frame));
            }
        }
        let shown = expected.iter().filter(|frame| seen.contains(frame)).count();
        let share = shown as f64 / expected.len().max(1) as f64;
        let redraws = pass
            .get("renderMs")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        let drawn: std::collections::HashSet<(usize, i64)> = pass
            .get("drawn")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|frame| Some((frame.get(0)?.as_i64()? as usize, frame.get(1)?.as_i64()?)))
            .collect();
        let in_sync = presented
            .iter()
            .filter(|&&(clip, time)| {
                caption_frame(&clips[clip], time, rate)
                    .is_some_and(|(_, at_us)| drawn.contains(&(clip, at_us)))
            })
            .count();
        let sync = in_sync as f64 / presented.len().max(1) as f64;
        if layer {
            worst_share = worst_share.min(share);
            worst_sync = worst_sync.min(sync);
            fewest_redraws = fewest_redraws.min(redraws);
        }
        let raf: Vec<f64> = pass
            .get("rafIntervals")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_f64)
            .collect();
        lines.push(format!(
            "passada {} ({}): {shown} de {} ({:.1} %), {redraws} redesenhos, {:.1} % em dia, \
             quadros da página p95 {:.1} ms",
            number + 1,
            if layer { "camada" } else { "parada" },
            expected.len(),
            share * 100.0,
            sync * 100.0,
            crate::sprint04::percentile(&raf, 0.95),
        ));
    }
    if !worst_share.is_finite() {
        bail!("the probe played no pass with the layer");
    }
    Ok(vec![
        Metric {
            id: "S14-A5".into(),
            description: "quadros mantidos apresentados pelo palco na tela enquanto as legendas \
                          social-media animam, 15 s da sequência por passada, pior passada com a \
                          camada"
                .into(),
            value: worst_share * 100.0,
            unit: "%".into(),
            target: ">= 97, com >= 20 redesenhos".into(),
            pass: worst_share >= 0.97 && fewest_redraws >= 20,
            note: Some(lines.join("; ")),
        },
        Metric {
            id: "S14-A5-sincronia".into(),
            description: "quadros apresentados cujo quadro de legenda o worker do clipe \
                          desenhou, pior passada com a camada"
                .into(),
            value: worst_sync * 100.0,
            unit: "%".into(),
            target: ">= 95".into(),
            pass: worst_sync >= 0.95,
            note: None,
        },
    ])
}

/// The project of S14-A3 (item 12): three clips of 4 s from 1 s, one of
/// each video, all at 30 fps like the sequence, so that each frame of the
/// export is a frame of its source; no cuts and no subtitles.
const FRAMING_PROJECT: ProjectSpec = ProjectSpec {
    file: "projeto da cor.autoedit",
    clips: framing_clips,
    cuts: &[],
    template: "minimalista",
    videos: [
        "fala-base.mp4",
        "fala-ruido-snr10.mp4",
        "fala-duas-faixas.mp4",
    ],
    layers: Layers::Framing,
};

/// First frame of each clip of S14-A3, and its length in frames.
pub(crate) const FRAMING_FIRST: i64 = 30;
pub(crate) const FRAMING_FRAMES: i64 = 120;

/// The frames of S14-A3 inside each clip, from its first: at a fifth, half
/// and four fifths of it. The middle one of the second clip is in the zoom.
const FRAMING_SAMPLES: [i64; 3] = [24, 60, 96];

fn framing_clips(_rates: [f64; 3]) -> Vec<ProbeClip> {
    (0..3)
        .map(|video| (video, FRAMING_FIRST, FRAMING_FRAMES))
        .collect()
}

/// The layers of S14-A3: the format 9:16 on the first video (a 16:9 source
/// framed 9:16 in a 16:9 sequence, with bars), a zoom of 1.25 on the word
/// at 2.75 s of the second, and a LUT with adjustments on the third; and
/// no subtitles. The LUT is imported into `work/luts`, where the export
/// reads it.
fn framing_layers(
    store: &mut ae_store::ProjectStore,
    assets: &[ae_core::project::MediaAsset],
    work: &Path,
) -> Result<()> {
    use ae_frame::{ZoomCentre, ZoomParams, ZoomStyle};
    let [vertical, zoomed, graded] = assets else {
        bail!("the project of the colour has {} videos", assets.len());
    };
    ae_frame::reframe::set_format(
        store,
        vertical,
        Some((ae_frame::Aspect::Vertical, ae_frame::FollowMode::Center)),
        false,
    )?;
    let word = store
        .words(zoomed.id)?
        .into_iter()
        .find(|word| word.start.0 == 2_750_000)
        .context("the second video has no word at 2.75 s")?
        .id
        .0;
    ae_frame::zoom::add_zoom(
        store,
        zoomed,
        word,
        ZoomParams {
            scale: 1.25,
            style: ZoomStyle::Smooth,
            centre: ZoomCentre::Target,
        },
    )?;
    // A warm table of 2 points: red up, blue down.
    let cube = work.join("quente ação.cube");
    let mut text = String::from("TITLE \"Quente\"\nLUT_3D_SIZE 2\n");
    for b in [0.0, 1.0] {
        for g in [0.0, 1.0] {
            for r in [0.0, 1.0] {
                let (r, g, b): (f64, f64, f64) = (r, g, b);
                text.push_str(&format!(
                    "{} {} {}\n",
                    0.08 + 0.92 * r,
                    0.03 + 0.9 * g,
                    0.75 * b
                ));
            }
        }
    }
    fs::write(&cube, text)?;
    let luts = work.join("luts");
    fs::create_dir_all(&luts)?;
    let lut = ae_frame::colour::import_lut(&cube, &luts)?;
    ae_frame::colour::set_colour(
        store,
        graded,
        Some(ae_frame::ColourParams {
            lut: Some(lut),
            intensity: 80.0,
            exposure: 0.2,
            contrast: 10.0,
            saturation: 110.0,
        }),
    )?;
    for asset in assets {
        ae_captions::disable(store, asset)?;
    }
    Ok(())
}

/// Mean absolute difference, in % of 255, of the pixels of `a` and `b`
/// (RGB frames `width` wide) inside `columns` × `rows`, `b` read `shift`
/// pixels to the right (0 for the measure, 2 for the control of the
/// geometry).
pub(crate) fn region_difference(
    a: &[u8],
    b: &[u8],
    width: usize,
    columns: std::ops::Range<usize>,
    rows: std::ops::Range<usize>,
    shift: usize,
) -> f64 {
    let mut sum = 0u64;
    let mut count = 0u64;
    for y in rows {
        for x in columns.clone() {
            let from = x + shift;
            if from >= width {
                continue;
            }
            for channel in 0..3 {
                sum += u64::from(
                    a[(y * width + x) * 3 + channel].abs_diff(b[(y * width + from) * 3 + channel]),
                );
            }
            count += 3;
        }
    }
    if count == 0 {
        0.0
    } else {
        sum as f64 / count as f64 / 255.0 * 100.0
    }
}

/// The columns of the picture of the clip in a frame of the export, the
/// rest being the black bars: those whose brightest pixel passes 40 levels
/// in any of `frames`.
pub(crate) fn picture_columns(frames: &[&[u8]], width: usize) -> std::ops::Range<usize> {
    let lit = |x: usize| {
        frames.iter().any(|frame| {
            frame
                .chunks_exact(3)
                .skip(x)
                .step_by(width)
                .any(|pixel| pixel.iter().any(|&v| v > 40))
        })
    };
    let first = (0..width).find(|&x| lit(x)).unwrap_or(0);
    let end = (0..width).rev().find(|&x| lit(x)).map_or(width, |x| x + 1);
    first..end
}

/// How the pixels of a source are read: as the colour chain reads them
/// (`ae_media::source_colour`), by its marks or, without them, by its shown
/// height (ADR 0032, item 1 and the S18-T08 note on item 16).
pub(crate) fn source_reading(asset: &ae_core::project::MediaAsset) -> (&'static str, &'static str) {
    asset.probe.video.as_ref().map_or(("bt709", "tv"), |video| {
        ae_media::source_colour(video, asset.flags.hdr.is_some())
    })
}

/// How the webview reads the pixels of an exported file: by its marks or,
/// without them, by its coded height (`ae_media::file_colour`; ADR 0032,
/// item 12 and the S18-T08 note on item 16).
pub(crate) fn file_reading(video: &Path) -> Result<(&'static str, &'static str)> {
    let info = ae_media::probe(Path::new("ffprobe"), video)?;
    let stream = info
        .video
        .as_ref()
        .with_context(|| format!("{}: no video stream", video.display()))?;
    Ok(ae_media::file_colour(stream))
}

/// Decodes the frames `wanted` of `video` as RGB, reading its pixels with
/// the matrix and the range of `reading` (`source_reading` or
/// `file_reading`), so that the frames the stage draws and those of the
/// export are read as the preview and the webview read them. FFmpeg alone
/// reads a file that says nothing as BT.601 at any height (item 12,
/// clarification).
pub(crate) fn decode_read(
    video: &Path,
    wanted: &std::collections::BTreeSet<i64>,
    size: usize,
    reading: (&str, &str),
) -> Result<Vec<Vec<u8>>> {
    let (matrix, range) = reading;
    let select = wanted
        .iter()
        .map(|frame| format!("eq(n\\,{frame})"))
        .collect::<Vec<_>>()
        .join("+");
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-v", "error", "-nostdin", "-i"])
        .arg(video)
        .args([
            "-vf",
            &format!(
                "select='{select}',scale=in_color_matrix={matrix}:in_range={range}:\
                 flags=accurate_rnd+full_chroma_int,format=rgb24"
            ),
            "-fps_mode",
            "passthrough",
        ])
        .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"])
        .stdin(Stdio::null())
        .output()
        .context("failed to start ffmpeg")?;
    if !output.status.success() {
        bail!("ffmpeg: {}", String::from_utf8_lossy(&output.stderr));
    }
    let frames: Vec<Vec<u8>> = output
        .stdout
        .chunks_exact(size)
        .map(<[u8]>::to_vec)
        .collect();
    if frames.len() != wanted.len() {
        bail!("{} frames decoded, {} wanted", frames.len(), wanted.len());
    }
    Ok(frames)
}

/// Decodes a picture the browser saved (PNG) as RGB.
pub(crate) fn decode_picture(file: &Path, size: usize) -> Result<Vec<u8>> {
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-v", "error", "-nostdin", "-i"])
        .arg(file)
        .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"])
        .stdin(Stdio::null())
        .output()
        .context("failed to start ffmpeg")?;
    if !output.status.success() || output.stdout.len() != size {
        bail!(
            "{}: {} bytes decoded, {size} wanted; {}",
            file.display(),
            output.stdout.len(),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(output.stdout)
}

/// S14-A3 (item 12): the stage of the page, fed with what the app read for
/// a real project and with the lossless frame of each source, against the
/// export, 3 frames of each of the 3 clips.
pub(crate) fn colour_metrics(root: &Path, work: &Path) -> Result<Vec<Metric>> {
    let (project, _rates) = build_project(root, work, &FRAMING_PROJECT)?;
    let (clips, _rate) = placed_clips(&project, work)?;
    let exported = work.join("cor.mp4");
    export_project(&project, work, &exported, None)?;

    // What the app reads for the project: the dump of the project probe.
    let data = crate::sprint00::fresh_app_data(&work.join("app-cor"))?;
    let app_luts = data.join("Roaming").join("ParecerEdit").join("luts");
    fs::create_dir_all(&app_luts)?;
    for entry in fs::read_dir(work.join("luts"))? {
        let entry = entry?;
        fs::copy(entry.path(), app_luts.join(entry.file_name()))?;
    }
    let dump = project_probe(
        root,
        work,
        &project,
        "cor",
        true,
        serde_json::json!({ "dump": true }),
        &data,
    )?;
    let folder = work.join("cor");
    fs::create_dir_all(&folder)?;
    fs::write(folder.join("dump.json"), serde_json::to_vec(&dump)?)?;

    // The frames: the export's, and the lossless frame of each source.
    let info = ae_media::probe(Path::new("ffprobe"), &exported)?;
    let video = info.video.as_ref().context("the export has no picture")?;
    let (width, height) = (video.width as usize, video.height as usize);
    let size = width * height * 3;
    let store = ae_store::ProjectStore::open(&project)?;
    let assets = store.assets()?;
    let mut samples = Vec::new();
    let mut wanted = std::collections::BTreeSet::new();
    for (clip, placed) in clips.iter().enumerate() {
        for &offset in &FRAMING_SAMPLES {
            let source = FRAMING_FIRST + offset;
            let output = crate::sprint04::output_frame(&placed.kept, source)
                .with_context(|| format!("frame {source} of clip {clip} is not kept"))?;
            let export = placed.export_frame + output;
            wanted.insert(export);
            samples.push((clip, source, export));
        }
    }
    let export_frames = decode_read(&exported, &wanted, size, file_reading(&exported)?)?;
    let export_of = |export: i64| -> Result<&Vec<u8>> {
        let index = wanted
            .iter()
            .position(|&frame| frame == export)
            .context("an export frame was not decoded")?;
        Ok(&export_frames[index])
    };
    let mut manifest = Vec::new();
    for (index, &(clip, source, _)) in samples.iter().enumerate() {
        let asset = assets
            .get(clip)
            .with_context(|| format!("no video for clip {clip}"))?;
        let path = Path::new(&asset.original_path);
        let frames = decode_read(path, &[source].into(), size, source_reading(asset))?;
        let file = format!("fonte-{index}.rgb");
        fs::write(folder.join(&file), &frames[0])?;
        manifest.push(serde_json::json!({
            "clip": clip,
            "sourceUs": ((source as f64 + 0.5) / clips[clip].fps * 1e6).round() as i64,
            "source": file,
            "sourceWidth": width,
            "sourceHeight": height,
            // The LUT control: the second and the third clip swap tables.
            "neighbour": match clip { 1 => Some(2), 2 => Some(1), _ => None },
        }));
    }
    fs::write(
        folder.join("manifest.json"),
        serde_json::to_vec(&serde_json::json!({
            "width": width,
            "height": height,
            "samples": manifest,
        }))?,
    )?;
    let passed = crate::sprint09::playwright(
        root,
        "e2e/sequence-colour.spec.ts",
        "accept-playwright-s14-cor.log",
        &[("PARECEREDIT_STAGE_DUMP", &folder)],
    )?;
    let results: Value = serde_json::from_str(
        &fs::read_to_string(folder.join("results.json"))
            .context("the browser test wrote no results: see logs/accept-playwright-s14-cor.log")?,
    )?;
    if !passed {
        bail!("the browser test failed: see logs/accept-playwright-s14-cor.log");
    }
    if let Some(errors) = results.get("errors").and_then(Value::as_array) {
        if !errors.is_empty() {
            bail!("the page failed: {errors:?}");
        }
    }
    // The box of the format must be the export's, on whole pixels.
    for box_ in results
        .get("boxes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let number = |key: &str| box_.get(key).and_then(Value::as_f64).unwrap_or(-1.0);
        if number("width") != width as f64
            || number("height") != height as f64
            || number("left").fract() != 0.0
            || number("top").fract() != 0.0
        {
            bail!(
                "the box of the format on the page is {box_}, not {width}x{height} on whole pixels"
            );
        }
    }
    let file_list = |key: &str| -> Vec<Option<String>> {
        results
            .get(key)
            .and_then(Value::as_array)
            .map(|list| list.iter().map(|v| v.as_str().map(str::to_owned)).collect())
            .unwrap_or_default()
    };
    let (captures, neighbours) = (file_list("captures"), file_list("neighbours"));
    if captures.len() != samples.len() {
        bail!("{} of {} frames captured", captures.len(), samples.len());
    }

    let mut lines = Vec::new();
    let mut worst = 0.0f64;
    let mut shift_least = f64::INFINITY;
    let mut lut_least = f64::INFINITY;
    for clip in 0..clips.len() {
        let mine: Vec<usize> = (0..samples.len())
            .filter(|&i| samples[i].0 == clip)
            .collect();
        let frames: Vec<&[u8]> = mine
            .iter()
            .map(|&i| export_of(samples[i].2).map(Vec::as_slice))
            .collect::<Result<_>>()?;
        let columns = picture_columns(&frames, width);
        for (&i, export) in mine.iter().zip(&frames) {
            let file = captures[i].as_ref().context("a frame was not captured")?;
            let shown = decode_picture(&folder.join(file), size)?;
            let picture = region_difference(export, &shown, width, columns.clone(), 0..height, 0);
            let bars = if columns.len() < width {
                let left = region_difference(export, &shown, width, 0..columns.start, 0..height, 0);
                let right =
                    region_difference(export, &shown, width, columns.end..width, 0..height, 0);
                Some(left.max(right))
            } else {
                None
            };
            let shifted = region_difference(export, &shown, width, columns.clone(), 0..height, 2);
            worst = worst.max(picture).max(bars.unwrap_or(0.0));
            shift_least = shift_least.min(shifted);
            let mut line = format!(
                "clipe {clip}, quadro {} da fonte: imagem {picture:.3} %{}, deslocada 2 px {shifted:.3} %",
                samples[i].1,
                bars.map_or(String::new(), |bars| format!(", barras {bars:.3} %"))
            );
            if let Some(file) = &neighbours[i] {
                let other = decode_picture(&folder.join(file), size)?;
                let lut = region_difference(export, &other, width, columns.clone(), 0..height, 0);
                lut_least = lut_least.min(lut);
                line.push_str(&format!(", LUT do vizinho {lut:.3} %"));
            }
            lines.push(line);
        }
        lines.push(format!(
            "clipe {clip}: imagem nas colunas {}..{} de {width}",
            columns.start, columns.end
        ));
    }
    let note = lines.join("; ");
    Ok(vec![
        Metric {
            id: "S14-A3".into(),
            description: "diferença absoluta média entre o palco da página (o player da \
                          sequência, com o quadro sem perdas da fonte) e a exportação, pior de \
                          9 quadros (3 de cada clipe: 9:16 com barras, zoom, LUT e ajustes), na \
                          imagem do clipe e nas barras"
                .into(),
            value: worst,
            unit: "% de 255".into(),
            target: "<= 1 em todo quadro, imagem e barras".into(),
            pass: worst <= 1.0,
            note: Some(note.clone()),
        },
        Metric {
            id: "S14-A3-controle-lut".into(),
            description: "controle: o segundo e o terceiro clipe com a tabela do vizinho, menor \
                          diferença na imagem"
                .into(),
            value: lut_least,
            unit: "% de 255".into(),
            target: "> 1 em todo quadro".into(),
            pass: lut_least > 1.0,
            note: None,
        },
        Metric {
            id: "S14-A3-controle-geometria".into(),
            description: "controle: a captura lida 2 px deslocada, menor diferença na imagem"
                .into(),
            value: shift_least,
            unit: "% de 255".into(),
            target: "> 1 em todo quadro".into(),
            pass: shift_least > 1.0,
            note: None,
        },
    ])
}

/// The auxiliary metrics of item 15, by the functions of the sprints that
/// fixed them: the ceiling of the empty page right before the timeline of
/// the sequence at 58 fps or more (S13-A4, the player changed), and the
/// compatibility of S13-A5 (no new operation is written in this sprint).
fn auxiliary_metrics(root: &Path, work: &Path) -> Result<Vec<Metric>> {
    let again = |mut metric: Metric, id: &str| {
        metric.description = format!("de novo, ADR 0027, item 15: {}", metric.description);
        metric.id = id.into();
        metric
    };
    let ceiling = crate::sprint11::ceiling(root, "S14-teto-fps")?;
    let timeline = crate::sprint13::fps_metric(root, work)?;
    let compat = crate::sprint13::compat_metric(root)?;
    Ok(vec![
        ceiling,
        again(timeline, "S14-S13-A4"),
        again(compat, "S14-S13-A5"),
    ])
}

/// S14-A4 and the guard of its ressalva, measured again by a later sprint
/// (ADR 0029, item 16): the app built, the project of the passages, the
/// two probes.
pub(crate) fn passage_regression(root: &Path, work: &Path) -> Result<Vec<Metric>> {
    fs::create_dir_all(work)?;
    crate::sprint00::build_app(root)?;
    let (project, _rates) = sequence_project(root, work)?;
    passage_metrics(root, work, &project)
}

/// The metrics a development run measures: all of them, unless
/// `PARECEREDIT_ACCEPT_ONLY` names some (relogio, passagens, legendas). The
/// acceptance of the sprint always runs without it.
fn wanted(group: &str) -> bool {
    std::env::var("PARECEREDIT_ACCEPT_ONLY").map_or(true, |only| {
        only.split(',').any(|name| name.trim() == group)
    })
}

pub fn measure(root: &Path) -> Result<Vec<Metric>> {
    let work = root.join("target/accept/sprint14");
    if work.exists() {
        fs::remove_dir_all(&work)?;
    }
    fs::create_dir_all(&work)?;
    fs::create_dir_all(root.join("logs"))?;
    let mut metrics = Vec::new();
    if wanted("passagens") || wanted("legendas") || wanted("cor") {
        crate::sprint00::build_app(root)?;
    }
    if wanted("relogio") || wanted("passagens") {
        let (project, _rates) = sequence_project(root, &work)?;
        if wanted("relogio") {
            metrics.extend(clock_metrics(&project, &work)?);
        }
        if wanted("passagens") {
            metrics.extend(passage_metrics(root, &work, &project)?);
        }
    }
    if wanted("legendas") {
        metrics.extend(caption_metrics(root, &work)?);
    }
    if wanted("cor") {
        metrics.extend(colour_metrics(root, &work)?);
    }
    if wanted("auxiliares") {
        metrics.extend(auxiliary_metrics(root, &work)?);
    }
    Ok(metrics)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_guard_of_the_ressalva_fails_a_clip_off_as_a_whole() {
        // Two clips of 8 settled samples, the sound at +10 ms, one sample
        // of clip 1 a frame and a half off (a held picture): it passes.
        let mut samples = Vec::new();
        for clip in 0..2_u64 {
            for index in 0..8 {
                let music = if clip == 1 && index == 3 { 0.05 } else { 0.01 };
                samples.push(serde_json::json!({
                    "settled": true, "clip": clip, "voice": 0.01, "music": [music]
                }));
            }
        }
        samples.push(serde_json::json!({"settled": true, "clip": 2, "voice": 0.01, "music": []}));
        let report = serde_json::json!({ "samples": samples });
        let (pass, failing, worst, _) = ressalva_guard(&report, None).unwrap();
        assert!(pass, "{failing:?}");
        assert!((worst - 50.0).abs() < 1e-6);
        assert_eq!(smallest_clip(&report), Some(2));
        // The same clip 100 ms or 40 ms further off fails; a paused sound
        // fails too.
        assert_eq!(ressalva_guard(&report, Some((0, 0.1))).unwrap().1, vec![0]);
        assert_eq!(ressalva_guard(&report, Some((0, 0.04))).unwrap().1, vec![0]);
        let paused = serde_json::json!({ "samples": [
            {"settled": true, "clip": 0, "voice": null, "music": []}
        ]});
        assert!(!ressalva_guard(&paused, None).unwrap().0);
    }

    #[test]
    fn a_layer_that_failed_or_a_stage_hidden_counts_as_wrong() {
        let sample = |clip: u64, layers: [i64; 4], opacity: [&str; 2], element: u64| serde_json::json!({ "clip": clip, "layers": layers, "opacity": opacity, "element": element });
        let report = serde_json::json!({ "samples": [
            sample(3, [3, 3, 3, 3], ["1", "0"], 0),
            sample(3, [3, 3, 3, -2], ["1", "0"], 0),
            sample(4, [4, 4, -2, 4], ["0", "1"], 1),
            sample(4, [4, 4, 4, 4], ["1", "0"], 1),
            sample(4, [4, 3, 4, 4], ["0", "1"], 1),
            sample(5, [5, 5, 5, 5], ["0", "1"], 1),
        ]});
        assert_eq!(layer_swaps(&report, 4).unwrap(), (4, 6, 3));
        assert_eq!(layer_swaps(&report, 3).unwrap(), (4, 6, 1));
    }

    #[test]
    fn the_clips_alternate_the_three_videos_without_overlapping_in_any() {
        let clips = passage_clips([30.0, 25.0, 30.0]);
        assert_eq!(clips.len(), 51);
        // Both elements hold each video in turn: clip i is on element i % 2.
        for element in 0..2 {
            let videos: std::collections::BTreeSet<usize> = clips
                .iter()
                .enumerate()
                .filter(|(index, _)| index % 2 == element)
                .map(|(_, clip)| clip.0)
                .collect();
            assert_eq!(videos.len(), 3);
        }
        for video in 0..3 {
            let mine: Vec<_> = clips.iter().filter(|clip| clip.0 == video).collect();
            for pair in mine.windows(2) {
                assert!(pair[0].1 + pair[0].2 < pair[1].1);
            }
        }
    }
}
