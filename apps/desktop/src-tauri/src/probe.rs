//! Probes: let `cargo xtask accept` check the real app from the outside
//! (docs/adr/0004-previa-com-pulos.md).
//!
//! A probe is active only when `PARECEREDIT_PROBE_REPORT` names the file that
//! receives the result. With `PARECEREDIT_PROBE_MEDIA` also set, the player of
//! the app plays the probe cut lists and reports every jump; with
//! `PARECEREDIT_PROBE_CAPTIONS`, the player draws a subtitle scene and the
//! app reports the pixels of chosen frames and how playback went; with
//! `PARECEREDIT_PROBE_STRESS`, the app edits without pause and appends each
//! confirmed command to the report file, until it is killed (S6-A2); with
//! `PARECEREDIT_PROBE_SEQUENCE`, the player of the sequence plays clips of
//! two videos and reports every frame either element presented (S13-A1); with
//! `PARECEREDIT_PROBE_FLOW`, the app
//! takes a media file through the whole Sprint 1 flow, using the same commands
//! as the interface; with neither, the app reports the base layout it
//! rendered. In normal use `probe_request` returns `None` and the
//! report commands do nothing.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager, State};

use crate::stream::{self, MediaRegistry};

/// Media file to play in the preview probe.
const MEDIA_VAR: &str = "PARECEREDIT_PROBE_MEDIA";
/// Media file to import, play and export in the flow probe.
const FLOW_VAR: &str = "PARECEREDIT_PROBE_FLOW";
/// Model file the flow probe imports and transcribes with. Without it the
/// probe stops before the transcription.
const MODEL_VAR: &str = "PARECEREDIT_PROBE_MODEL";
/// JSON file with the media and the subtitle scene of the captions probe
/// (`CaptionsProbeConfig`), written by `cargo xtask accept --sprint 4`.
const CAPTIONS_VAR: &str = "PARECEREDIT_PROBE_CAPTIONS";
const CAPTIONS_MEDIA_ID: &str = "captions-probe";
/// JSON file with the project and media of the crash probe
/// (`StressProbeConfig`), written by `cargo xtask accept --sprint 6`.
const STRESS_VAR: &str = "PARECEREDIT_PROBE_STRESS";
/// JSON file with the videos and clips of the sequence probe
/// (`SequenceProbeConfig`), written by `cargo xtask accept --sprint 13`.
const SEQUENCE_VAR: &str = "PARECEREDIT_PROBE_SEQUENCE";
/// File that receives the probe result as JSON.
const REPORT_VAR: &str = "PARECEREDIT_PROBE_REPORT";
const MEDIA_ID: &str = "preview-probe";

/// 51 kept pieces give the 50 jumps the acceptance criterion asks for.
const PIECES: u32 = 51;
/// Pieces of the list that has kept pieces of one and two frames.
const SHORT_PIECES: u32 = 13;
/// Pieces of the list with long cuts.
const LONG_PIECES: u32 = 25;
const FRAME_RATE: u32 = 30;

/// What was asked for at startup.
#[derive(Default)]
pub struct ProbeTarget {
    report: Option<PathBuf>,
    preview: bool,
    flow: Option<FlowProbeConfig>,
    captions: Option<CaptionsProbeConfig>,
    stress: Option<StressProbeConfig>,
    sequence: Option<SequenceProbeConfig>,
}

/// A video of the sequence probe: a proxy and its rate.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SequenceProbeVideo {
    pub path: String,
    /// Filled at startup: where the webview reads the video.
    #[serde(default)]
    pub url: String,
    pub frame_rate: (u32, u32),
    pub duration_ms: u32,
}

/// A clip of the sequence probe: `video` is an index into the videos.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SequenceProbeClip {
    pub video: u32,
    pub start_us: u32,
    pub end_us: u32,
}

/// The sequence probe (ADR 0025, item 19): the player of the sequence plays
/// `clips` from the first to the last, and the webview reports every frame
/// either `<video>` presented. With `standby` off, nothing waits on the next
/// clip: the control of the criterion.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SequenceProbeConfig {
    pub videos: Vec<SequenceProbeVideo>,
    pub clips: Vec<SequenceProbeClip>,
    pub standby: bool,
    /// A project to open instead of `videos` and `clips` (ADR 0027, item
    /// 11): its sequence, the layers of its clips and its sound, read as the
    /// app reads them, with the proxies and the treated voices the app makes.
    #[serde(default)]
    pub project_path: Option<String>,
    /// With `project_path`: the subtitles of the sequence are measured
    /// instead of its passages (ADR 0027, items 10 and 14).
    #[serde(default)]
    pub captions: Option<SequenceCaptionsPlan>,
    /// With `project_path`: once the project is ready, the probe reports
    /// what the player of the sequence reads, as the app read it, and the
    /// file behind each address it reads (ADR 0027, item 12).
    #[serde(default)]
    pub dump: bool,
    /// The control of S14-A2-camadas: the voice of this clip gets an
    /// address that does not exist, so its frames must count as wrong.
    #[serde(default)]
    pub break_voice: Option<u32>,
}

/// A frame the subtitles probe of the sequence captures: the source time
/// of clip `clip` it is positioned on.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SequenceCaptionSample {
    pub clip: u32,
    pub source_us: u32,
}

/// The subtitles probe of the sequence (ADR 0027, items 10 and 14): the
/// layer of the stage on screen captured at `samples`, then `play_ms` played
/// from `play_from_us` of the sequence four times, the layer following the
/// picture and still in turn.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SequenceCaptionsPlan {
    pub samples: Vec<SequenceCaptionSample>,
    pub play_from_us: u32,
    pub play_ms: u32,
}

/// The crash probe (ADR 0016, items 7 to 9): the app opens (or creates) the
/// project and edits it without pause, appending a line to the report for
/// each command it confirmed, until `cargo xtask` kills it.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StressProbeConfig {
    pub media_path: String,
    pub project_path: String,
    /// Seed of the commands of this launch.
    pub seed: u32,
    /// How many times the app was started on this project before.
    pub launch: u32,
}

/// A piece of the source to play, in microseconds.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProbeSegment {
    pub start_us: u32,
    pub end_us: u32,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PreviewProbeConfig {
    pub media_url: String,
    pub frame_rate: u32,
    pub segments: Vec<ProbeSegment>,
    /// A second list, played after the first: see `short_segments`.
    pub short_segments: Vec<ProbeSegment>,
    /// A third list, played only when the media is long enough for it: see
    /// `long_segments`.
    pub long_segments: Vec<ProbeSegment>,
}

/// Frames `[start, end)` of the source kept in the output.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProbeFrameSpan {
    pub start: u32,
    pub end: u32,
}

/// The captions probe: the player of the app plays `media_path` with the
/// subtitle layer drawing `scene`, as the interface does. The webview
/// captures the layer at each frame of `samples` (S4-A1), then plays
/// `play_ms` from `play_from_us` and reports the frames presented (S4-A4).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CaptionsProbeConfig {
    /// Filled at startup: where the webview reads the media.
    #[serde(default)]
    pub media_url: String,
    pub media_path: String,
    pub duration_ms: u32,
    /// Rate of the export, numerator and denominator.
    pub frame_rate: (u32, u32),
    /// Size of the export.
    pub width: u32,
    pub height: u32,
    /// The scene, as `ae_subtitles::Scene` JSON.
    pub scene: String,
    pub kept_frames: Vec<ProbeFrameSpan>,
    /// The cuts, which the player jumps over.
    pub skips: Vec<ProbeSegment>,
    /// Source frames whose subtitles are captured.
    pub samples: Vec<u32>,
    pub play_from_us: u32,
    pub play_ms: u32,
}

/// Files of the flow probe. Everything but the media file is created by the
/// probe, in a folder next to the report.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FlowProbeConfig {
    pub media_path: String,
    pub project_path: String,
    /// A second project that imports the same media, to find the proxy in the cache.
    pub second_project_path: String,
    pub export_path: String,
    /// Where the export made after the cuts are accepted goes.
    pub cuts_export_path: String,
    /// Where the export made after words are deleted goes.
    pub text_export_path: String,
    /// Where the export with subtitles goes; its SRT, VTT and ASS go beside it.
    pub captions_export_path: String,
    pub diagnostics_path: String,
    /// Where the cuts go as an EDL for another editor.
    pub interchange_path: String,
    /// Model file to import for the transcription steps.
    pub model_path: Option<String>,
}

/// One step of the flow probe, as the webview saw it.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FlowStep {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

/// What the webview should do instead of, or after, starting normally.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ProbeRequest {
    /// Normal start.
    None,
    /// Render the app as usual and report the base layout.
    Layout,
    /// Play the cut lists with the player of the app and report every jump.
    Preview(PreviewProbeConfig),
    /// Play a media file with a subtitle scene and report pixels and frames.
    Captions(CaptionsProbeConfig),
    /// Render the app as usual, then edit a project until killed.
    Stress(StressProbeConfig),
    /// Play clips of two videos with the player of the sequence and report
    /// every frame presented.
    Sequence(SequenceProbeConfig),
    /// Render the app as usual, then create a project, import the media
    /// file, wait for its proxy, play it, export it and reopen the project;
    /// then wait for the analyses, cut the silences, undo and redo, export
    /// with the cuts and reopen again.
    Flow(FlowProbeConfig),
}

/// What the webview measured at one jump between two kept pieces.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProbeJump {
    /// How late (positive) or early (negative) playback resumed, in frames.
    pub delay_frames: f64,
    /// Media time of the second frame presented after the piece, in
    /// microseconds. Tells whether a frame of the cut was shown, or a kept
    /// one skipped.
    pub resumed_us: u32,
}

/// Texts of the base layout as found in the rendered page.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LayoutReport {
    pub navigation_label: String,
    pub navigation_items: Vec<String>,
    pub topbar_label: String,
    pub heading: String,
    pub panel_label: String,
    pub timeline_label: String,
}

#[derive(Serialize)]
struct PreviewReport<'a> {
    segments: &'a [ProbeSegment],
    jumps: &'a [ProbeJump],
    short_segments: &'a [ProbeSegment],
    short_jumps: &'a [ProbeJump],
    long_segments: &'a [ProbeSegment],
    /// Empty when the media was too short for the list.
    long_jumps: &'a [ProbeJump],
}

/// Cut list of the preview probe: pieces of 10, 15 or 20 frames separated by
/// cuts of 3, 7, 11 or 15 frames, so jumps of several sizes are exercised.
fn probe_segments() -> Vec<ProbeSegment> {
    let frame_us = 1_000_000 / FRAME_RATE;
    let mut frame = 0;
    (0..PIECES)
        .map(|index| {
            let keep = 10 + (index % 3) * 5;
            let segment = ProbeSegment {
                start_us: frame * frame_us,
                end_us: (frame + keep) * frame_us,
            };
            frame += keep + 3 + (index % 4) * 4;
            segment
        })
        .collect()
}

/// A second cut list, where every other kept piece has one or two frames:
/// the player gets no time between the jump into such a piece and the jump
/// out of it (docs/adr/0004 asked for this measurement).
fn short_segments() -> Vec<ProbeSegment> {
    let frame_us = 1_000_000 / FRAME_RATE;
    let mut frame = 0;
    (0..SHORT_PIECES)
        .map(|index| {
            let keep = match index % 4 {
                1 => 1,
                3 => 2,
                _ => 15,
            };
            let segment = ProbeSegment {
                start_us: frame * frame_us,
                end_us: (frame + keep) * frame_us,
            };
            frame += keep + 5;
            segment
        })
        .collect()
}

/// A third cut list, for a file of ten minutes: pieces of half a second
/// separated by cuts of about twenty seconds, so every jump goes to a part of
/// the file the player has not read yet (docs/adr/0004 left long proxies to
/// be measured). The cuts have different lengths so the jumps do not all
/// land at the same distance from a keyframe.
fn long_segments() -> Vec<ProbeSegment> {
    let frame_us = 1_000_000 / FRAME_RATE;
    let mut frame = 0;
    (0..LONG_PIECES)
        .map(|index| {
            let segment = ProbeSegment {
                start_us: frame * frame_us,
                end_us: (frame + 15) * frame_us,
            };
            frame += 15 + 580 + (index % 5) * 31;
            segment
        })
        .collect()
}

/// Reads the environment. Must run before the webview can call the commands.
/// Only a build with the `probes` feature reads it: in the build that is
/// distributed, every probe command stays inert (docs/adr/0004).
pub fn setup(app: &AppHandle) {
    let report = if cfg!(feature = "probes") {
        std::env::var_os(REPORT_VAR).map(PathBuf::from)
    } else {
        None
    };
    let mut target = ProbeTarget {
        report,
        preview: false,
        flow: None,
        captions: None,
        stress: None,
        sequence: None,
    };
    if let (Some(report), Some(media)) = (&target.report, std::env::var_os(FLOW_VAR)) {
        // The folder has an accent and a space on purpose (CLAUDE.md section 6).
        let dir = report.with_file_name("sonda ação");
        let file = |name: &str| dir.join(name).to_string_lossy().into_owned();
        target.flow = Some(FlowProbeConfig {
            media_path: PathBuf::from(media).to_string_lossy().into_owned(),
            project_path: file("projeto da sonda.autoedit"),
            second_project_path: file("segundo projeto.autoedit"),
            export_path: file("exportado.mp4"),
            cuts_export_path: file("exportado com cortes.mp4"),
            text_export_path: file("exportado do texto.mp4"),
            captions_export_path: file("exportado com legendas.mp4"),
            diagnostics_path: file("diagnóstico.txt"),
            interchange_path: file("para outro editor.edl"),
            model_path: std::env::var_os(MODEL_VAR)
                .map(|path| PathBuf::from(path).to_string_lossy().into_owned()),
        });
    }
    if let (Some(_), Some(config)) = (&target.report, std::env::var_os(CAPTIONS_VAR)) {
        let read = std::fs::read_to_string(&config)
            .map_err(|error| error.to_string())
            .and_then(|json| {
                serde_json::from_str::<CaptionsProbeConfig>(&json)
                    .map_err(|error| error.to_string())
            });
        match read {
            Ok(mut config) => {
                app.state::<MediaRegistry>()
                    .register(CAPTIONS_MEDIA_ID, PathBuf::from(&config.media_path));
                config.media_url = stream::url_for(CAPTIONS_MEDIA_ID);
                target.captions = Some(config);
            }
            // The report then holds the layout, which the measurement rejects.
            Err(error) => tracing::error!(%error, "captions probe configuration"),
        }
    }
    if let (Some(_), Some(config)) = (&target.report, std::env::var_os(STRESS_VAR)) {
        let read = std::fs::read_to_string(&config)
            .map_err(|error| error.to_string())
            .and_then(|json| {
                serde_json::from_str::<StressProbeConfig>(&json).map_err(|error| error.to_string())
            });
        match read {
            Ok(config) => target.stress = Some(config),
            // Without it the app runs the layout probe, which the measurement rejects.
            Err(error) => tracing::error!(%error, "crash probe configuration"),
        }
    }
    if let (Some(_), Some(config)) = (&target.report, std::env::var_os(SEQUENCE_VAR)) {
        let read = std::fs::read_to_string(&config)
            .map_err(|error| error.to_string())
            .and_then(|json| {
                serde_json::from_str::<SequenceProbeConfig>(&json)
                    .map_err(|error| error.to_string())
            });
        match read {
            Ok(mut config) => {
                for (index, video) in config.videos.iter_mut().enumerate() {
                    let id = format!("sequence-probe-{index}");
                    app.state::<MediaRegistry>()
                        .register(&id, PathBuf::from(&video.path));
                    video.url = stream::url_for(&id);
                }
                target.sequence = Some(config);
            }
            // The report then holds the layout, which the measurement rejects.
            Err(error) => tracing::error!(%error, "sequence probe configuration"),
        }
    }
    if let (Some(_), Some(media)) = (&target.report, std::env::var_os(MEDIA_VAR)) {
        app.state::<MediaRegistry>()
            .register(MEDIA_ID, PathBuf::from(media));
        target.preview = true;
    }
    app.manage(target);
}

/// What the webview should do at startup.
#[tauri::command]
pub fn probe_request(target: State<'_, ProbeTarget>) -> ProbeRequest {
    if let (Some(_), Some(flow)) = (&target.report, &target.flow) {
        return ProbeRequest::Flow(flow.clone());
    }
    if let (Some(_), Some(stress)) = (&target.report, &target.stress) {
        return ProbeRequest::Stress(stress.clone());
    }
    if let (Some(_), Some(captions)) = (&target.report, &target.captions) {
        return ProbeRequest::Captions(captions.clone());
    }
    if let (Some(_), Some(sequence)) = (&target.report, &target.sequence) {
        return ProbeRequest::Sequence(sequence.clone());
    }
    match (&target.report, target.preview) {
        (None, _) => ProbeRequest::None,
        (Some(_), false) => ProbeRequest::Layout,
        (Some(_), true) => ProbeRequest::Preview(PreviewProbeConfig {
            media_url: stream::url_for(MEDIA_ID),
            frame_rate: FRAME_RATE,
            segments: probe_segments(),
            short_segments: short_segments(),
            long_segments: long_segments(),
        }),
    }
}

fn finish(
    app: &AppHandle,
    target: &ProbeTarget,
    json: serde_json::Result<String>,
) -> Result<(), String> {
    let Some(report) = target.report.as_ref() else {
        return Ok(());
    };
    let json = json.map_err(|error| error.to_string())?;
    std::fs::write(report, json).map_err(|error| error.to_string())?;
    app.exit(0);
    Ok(())
}

/// Stores the jump measurements and closes the app. Does nothing outside a probe.
#[tauri::command]
pub fn preview_probe_report(
    app: AppHandle,
    target: State<'_, ProbeTarget>,
    jumps: Vec<ProbeJump>,
    short_jumps: Vec<ProbeJump>,
    long_jumps: Vec<ProbeJump>,
) -> Result<(), String> {
    let report = PreviewReport {
        segments: &probe_segments(),
        jumps: &jumps,
        short_segments: &short_segments(),
        short_jumps: &short_jumps,
        long_segments: &long_segments(),
        long_jumps: &long_jumps,
    };
    finish(&app, &target, serde_json::to_string_pretty(&report))
}

/// Stores the report of the captions probe, JSON made by the webview, and
/// closes the app. Does nothing outside a probe.
#[tauri::command]
pub fn captions_probe_report(
    app: AppHandle,
    target: State<'_, ProbeTarget>,
    report: String,
) -> Result<(), String> {
    finish(&app, &target, Ok(report))
}

/// Stores the report of the sequence probe, JSON made by the webview, and
/// closes the app. Does nothing outside a probe.
#[tauri::command]
pub fn sequence_probe_report(
    app: AppHandle,
    target: State<'_, ProbeTarget>,
    media: State<'_, MediaRegistry>,
    report: String,
) -> Result<(), String> {
    finish(&app, &target, Ok(with_media(report, &media)))
}

/// `report`, and when it is a dump (`"dump": true`) the file behind each
/// address the webview reads, so that a page outside the app can read the
/// same files (S14-A3). Any other report is kept as it came.
fn with_media(report: String, media: &MediaRegistry) -> String {
    let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&report) else {
        return report;
    };
    if value.get("dump").and_then(serde_json::Value::as_bool) != Some(true) {
        return report;
    }
    let files: serde_json::Map<String, serde_json::Value> = media
        .entries()
        .into_iter()
        .map(|(id, path)| {
            (
                stream::url_for(&id),
                path.to_string_lossy().into_owned().into(),
            )
        })
        .collect();
    value["media"] = files.into();
    serde_json::to_string(&value).unwrap_or(report)
}

/// Stores the layout texts and closes the app. Does nothing outside a probe.
#[tauri::command]
pub fn layout_probe_report(
    app: AppHandle,
    target: State<'_, ProbeTarget>,
    layout: LayoutReport,
) -> Result<(), String> {
    finish(&app, &target, serde_json::to_string_pretty(&layout))
}

/// Appends `line` to the report of the crash probe and waits until it is on
/// the disk: a line there means the command before it was confirmed. Does
/// nothing outside that probe.
#[tauri::command]
pub fn stress_probe_journal(target: State<'_, ProbeTarget>, line: String) -> Result<(), String> {
    use std::io::Write;
    let (Some(report), Some(_)) = (&target.report, &target.stress) else {
        return Ok(());
    };
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(report)
        .map_err(|error| error.to_string())?;
    file.write_all(format!("{line}\n").as_bytes())
        .and_then(|()| file.sync_data())
        .map_err(|error| error.to_string())
}

/// Stores the steps of the flow probe and closes the app. Does nothing outside a probe.
#[tauri::command]
pub fn flow_probe_report(
    app: AppHandle,
    target: State<'_, ProbeTarget>,
    steps: Vec<FlowStep>,
) -> Result<(), String> {
    finish(&app, &target, serde_json::to_string_pretty(&steps))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dump_names_the_file_of_each_address_and_other_reports_stay() {
        let media = MediaRegistry::default();
        media.register("proxy-1", PathBuf::from(r"C:\vídeos\proxy 1.mp4"));
        let dump: serde_json::Value =
            serde_json::from_str(&with_media(r#"{"dump":true,"x":1}"#.into(), &media))
                .unwrap_or_default();
        assert_eq!(dump["x"], 1);
        assert_eq!(
            dump["media"][stream::url_for("proxy-1")],
            r"C:\vídeos\proxy 1.mp4"
        );
        for report in [r#"{"ready":true}"#, "not json"] {
            assert_eq!(with_media(report.into(), &media), report);
        }
    }

    #[test]
    fn probe_cut_list_is_ordered_and_varied() {
        let segments = probe_segments();
        assert_eq!(segments.len(), 51);
        assert!(segments
            .iter()
            .all(|segment| segment.start_us < segment.end_us));
        assert!(segments
            .windows(2)
            .all(|pair| pair[0].end_us < pair[1].start_us));
        let gaps: std::collections::BTreeSet<u32> = segments
            .windows(2)
            .map(|pair| pair[1].start_us - pair[0].end_us)
            .collect();
        assert_eq!(gaps.len(), 4);
        // Must fit in the 44 s fixture.
        assert!(segments[50].end_us < 44_000_000);
    }

    #[test]
    fn short_cut_list_has_pieces_of_one_and_two_frames() {
        let segments = short_segments();
        assert!(segments
            .windows(2)
            .all(|pair| pair[0].end_us < pair[1].start_us));
        let frame_us = 1_000_000 / FRAME_RATE;
        let frames: Vec<u32> = segments
            .iter()
            .map(|segment| (segment.end_us - segment.start_us) / frame_us)
            .collect();
        assert_eq!(frames, [15, 1, 15, 2, 15, 1, 15, 2, 15, 1, 15, 2, 15]);
    }

    #[test]
    fn long_cut_list_fits_in_ten_minutes_with_cuts_of_about_twenty_seconds() {
        let segments = long_segments();
        assert_eq!(segments.len(), 25);
        let cuts: Vec<u32> = segments
            .windows(2)
            .map(|pair| pair[1].start_us - pair[0].end_us)
            .collect();
        assert!(cuts
            .iter()
            .all(|cut| (19_000_000..24_000_000).contains(cut)));
        assert!(segments[24].end_us < 590_000_000);
    }
}
