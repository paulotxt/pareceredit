//! Preview probe: lets `cargo xtask accept` measure cut playback inside the
//! real app (docs/adr/0004-previa-com-pulos.md).
//!
//! It is active only when both environment variables below are set. In normal
//! use `preview_probe_config` returns `None` and the app starts as usual.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager, State};

use crate::stream::{self, MediaRegistry};

/// Media file to play.
const MEDIA_VAR: &str = "PARECEREDIT_PROBE_MEDIA";
/// File that receives the measurements as JSON.
const REPORT_VAR: &str = "PARECEREDIT_PROBE_REPORT";
const MEDIA_ID: &str = "preview-probe";

/// 51 kept pieces give the 50 jumps the acceptance criterion asks for.
const PIECES: u32 = 51;
/// Each kept piece lasts 15 frames, followed by 9 dropped frames.
const KEEP_FRAMES: u32 = 15;
const DROP_FRAMES: u32 = 9;
const FRAME_RATE: u32 = 30;

/// Where the measurements go; `None` when the app was started normally.
#[derive(Default)]
pub struct ProbeTarget {
    report: Option<PathBuf>,
}

/// A piece of the source to play, in microseconds.
#[derive(Debug, Clone, Serialize, Type)]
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
}

/// What the webview measured at one jump between two kept pieces.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProbeJump {
    /// How late playback resumed after the jump, in frames. Zero is perfect.
    pub delay_frames: f64,
    /// Media time of the second frame of the next piece as presented, in
    /// microseconds. Tells whether a frame was skipped or repeated.
    pub resumed_us: u32,
}
/// Registers the probe media when the environment asks for the probe.
/// Must run before the webview can call the commands below.
pub fn setup(app: &AppHandle) {
    let target = match (std::env::var_os(MEDIA_VAR), std::env::var_os(REPORT_VAR)) {
        (Some(media), Some(report)) => {
            app.state::<MediaRegistry>()
                .register(MEDIA_ID, PathBuf::from(media));
            ProbeTarget {
                report: Some(PathBuf::from(report)),
            }
        }
        _ => ProbeTarget::default(),
    };
    app.manage(target);
}

/// Probe parameters, or `None` when the app was started normally.
#[tauri::command]
pub fn preview_probe_config(target: State<'_, ProbeTarget>) -> Option<PreviewProbeConfig> {
    target.report.as_ref()?;
    let frame_us = 1_000_000 / FRAME_RATE;
    let segments = (0..PIECES)
        .map(|index| {
            let start = index * (KEEP_FRAMES + DROP_FRAMES);
            ProbeSegment {
                start_us: start * frame_us,
                end_us: (start + KEEP_FRAMES) * frame_us,
            }
        })
        .collect();
    Some(PreviewProbeConfig {
        media_url: stream::url_for(MEDIA_ID),
        frame_rate: FRAME_RATE,
        segments,
    })
}

/// Stores the measurements and closes the app. Does nothing outside the probe.
#[tauri::command]
pub fn preview_probe_report(
    app: AppHandle,
    target: State<'_, ProbeTarget>,
    jumps: Vec<ProbeJump>,
) -> Result<(), String> {
    let Some(report) = target.report.as_ref() else {
        return Ok(());
    };
    let json = serde_json::to_string_pretty(&jumps).map_err(|error| error.to_string())?;
    std::fs::write(report, json).map_err(|error| error.to_string())?;
    app.exit(0);
    Ok(())
}
