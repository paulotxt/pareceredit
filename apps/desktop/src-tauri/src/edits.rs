//! Commands for the edits of one media file: cuts, their review, undo and
//! redo, and the waveform the timeline draws.

use ae_analysis::{jobs, Versions};
use ae_core::analysis::AnalysisKind;
use ae_core::ops::{OpId, OpKind, OpState, Operation, Origin, SourceRange};
use ae_core::project::{AssetId, MediaAsset};
use ae_core::time::Micros;
use ae_cuts::{BreathHandling, CutParams, CutsError, Intensity};
use ae_store::ProjectStore;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::dto::{CommandError, ErrorCode};
use crate::state::AppState;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum OperationKindView {
    Cut,
    /// A stretch turned down, such as a breath.
    Gain,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum OperationStateView {
    Suggested,
    Accepted,
    Rejected,
}

impl From<OperationStateView> for OpState {
    fn from(state: OperationStateView) -> Self {
        match state {
            OperationStateView::Suggested => Self::Suggested,
            OperationStateView::Accepted => Self::Accepted,
            OperationStateView::Rejected => Self::Rejected,
        }
    }
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OperationView {
    pub id: u32,
    pub kind: OperationKindView,
    pub start_ms: u32,
    pub end_ms: u32,
    pub state: OperationStateView,
    /// Adjusted by hand: the engine leaves it alone.
    pub manual: bool,
    /// How sure the engine is, in per cent; absent for manual operations.
    pub confidence: Option<u8>,
    /// Gain of a `gain` operation, in hundredths of a dB.
    pub gain_cdb: Option<i32>,
    /// Why the operation exists: `silence`, `breath`, `filler`, `take`,
    /// `text`... as the module that made it says.
    pub reason: Option<String>,
    /// The words a filler or a take cut removes, as transcribed.
    pub text: Option<String>,
}

/// The edits of one asset and what undo and redo would do.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EditView {
    pub asset_id: u32,
    pub revision: u32,
    pub operations: Vec<OperationView>,
    pub source_duration_ms: u32,
    /// Length of the result once the accepted cuts are removed.
    pub output_duration_ms: u32,
    /// Kind of the command undo would revert, for example `cuts.accept`.
    pub undo: Option<String>,
    pub redo: Option<String>,
}

#[derive(Debug, Clone, Copy, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum IntensityView {
    Soft,
    Balanced,
    Dynamic,
}

#[derive(Debug, Clone, Copy, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum BreathModeView {
    Keep,
    Attenuate,
    Cut,
}

/// The custom mode: every rule of the engine.
#[derive(Debug, Clone, Copy, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CustomCutsView {
    pub min_silence_ms: u32,
    pub kept_pause_ms: u32,
    pub margin_before_ms: u32,
    pub margin_after_ms: u32,
    pub breaths: BreathModeView,
    /// Used when `breaths` is `attenuate`; hundredths of a dB, negative.
    pub breath_gain_cdb: i32,
}

#[derive(Debug, Clone, Copy, Deserialize, Type)]
#[serde(tag = "mode", rename_all = "camelCase")]
pub enum CutsRequest {
    Preset { intensity: IntensityView },
    Custom { params: CustomCutsView },
}

impl CutsRequest {
    fn params(self) -> CutParams {
        match self {
            Self::Preset { intensity } => CutParams::preset(match intensity {
                IntensityView::Soft => Intensity::Soft,
                IntensityView::Balanced => Intensity::Balanced,
                IntensityView::Dynamic => Intensity::Dynamic,
            }),
            Self::Custom { params } => CutParams {
                min_silence: Micros::from_millis(i64::from(params.min_silence_ms)),
                kept_pause: Micros::from_millis(i64::from(params.kept_pause_ms)),
                margin_before: Micros::from_millis(i64::from(params.margin_before_ms)),
                margin_after: Micros::from_millis(i64::from(params.margin_after_ms)),
                breaths: match params.breaths {
                    BreathModeView::Keep => BreathHandling::Keep,
                    BreathModeView::Cut => BreathHandling::Cut,
                    BreathModeView::Attenuate => BreathHandling::Attenuate {
                        // Never louder, and never past silence.
                        gain_cdb: params.breath_gain_cdb.clamp(-6000, 0),
                    },
                },
            },
        }
    }
}

impl From<CutsError> for CommandError {
    fn from(error: CutsError) -> Self {
        let detail = error.to_string();
        match error {
            CutsError::Store(error) => error.into(),
            CutsError::NotAnalysed(_) => Self::new(ErrorCode::NotAnalysed, detail),
            CutsError::NoAudio => Self::new(ErrorCode::NoAudio, detail),
            CutsError::UnknownOperation(_) | CutsError::InvalidRange | CutsError::UnknownWord => {
                Self::new(ErrorCode::Conflict, detail)
            }
            CutsError::InvalidText => Self::new(ErrorCode::InvalidText, detail),
            CutsError::Analysis(_) => Self::new(ErrorCode::Internal, detail),
        }
    }
}

fn millis(time: Micros) -> u32 {
    u32::try_from(time.0.max(0) / 1000).unwrap_or(u32::MAX)
}

fn operation_view(operation: &Operation) -> Option<OperationView> {
    let kind = match operation.kind {
        OpKind::Cut => OperationKindView::Cut,
        OpKind::Volume => OperationKindView::Gain,
        _ => return None,
    };
    Some(OperationView {
        id: u32::try_from(operation.id.0).ok()?,
        kind,
        start_ms: millis(operation.range.start),
        end_ms: millis(operation.range.end),
        state: match operation.state {
            OpState::Suggested => OperationStateView::Suggested,
            OpState::Accepted => OperationStateView::Accepted,
            OpState::Rejected => OperationStateView::Rejected,
        },
        manual: operation.pinned || operation.origin == Origin::Manual,
        confidence: operation
            .confidence
            .filter(|_| operation.origin != Origin::Manual)
            .map(|value| (value.clamp(0.0, 1.0) * 100.0).round() as u8),
        gain_cdb: operation
            .params
            .get("gain_cdb")
            .and_then(serde_json::Value::as_i64)
            .and_then(|gain| i32::try_from(gain).ok()),
        reason: operation
            .params
            .get("reason")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
        text: operation
            .params
            .get("text")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
    })
}

fn asset_of(store: &ProjectStore, asset_id: u32) -> Result<MediaAsset, CommandError> {
    store
        .assets()?
        .into_iter()
        .find(|asset| asset.id == AssetId(i64::from(asset_id)))
        .ok_or_else(|| CommandError::new(ErrorCode::UnknownAsset, asset_id.to_string()))
}

fn view(store: &ProjectStore, asset: &MediaAsset) -> Result<EditView, CommandError> {
    let operations = store.operations(Some(asset.id))?;
    let (map, _) = ae_cuts::edits(store, asset)?;
    let state = store.undo_state()?;
    Ok(EditView {
        asset_id: u32::try_from(asset.id.0).unwrap_or(u32::MAX),
        revision: u32::try_from(store.revision()?).unwrap_or(u32::MAX),
        operations: operations.iter().filter_map(operation_view).collect(),
        source_duration_ms: millis(map.source_duration()),
        output_duration_ms: millis(map.output_duration()),
        undo: state.undo.map(|command| command.kind),
        redo: state.redo.map(|command| command.kind),
    })
}

/// Runs `action` on the open project, on the blocking pool, and returns the
/// edits of `asset_id` as they are afterwards.
pub(crate) async fn edit(
    app: AppHandle,
    asset_id: u32,
    action: impl FnOnce(&AppState, &mut ProjectStore, &MediaAsset) -> Result<(), CommandError>
        + Send
        + 'static,
) -> Result<EditView, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let mut guard = state.project();
        let open = guard
            .as_mut()
            .ok_or_else(|| CommandError::new(ErrorCode::NoProject, "no project is open"))?;
        let asset = asset_of(&open.store, asset_id)?;
        action(&state, &mut open.store, &asset)?;
        view(&open.store, &asset)
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

/// The edits of one asset.
#[tauri::command]
pub async fn edit_view(app: AppHandle, asset_id: u32) -> Result<EditView, CommandError> {
    edit(app, asset_id, |_, _, _| Ok(())).await
}

/// Runs the cuts engine. Earlier results that the user did not adjust are
/// replaced; adjusted, accepted and rejected ones are respected.
#[tauri::command]
pub async fn suggest_cuts(
    app: AppHandle,
    asset_id: u32,
    request: CutsRequest,
) -> Result<EditView, CommandError> {
    edit(app, asset_id, move |state, store, asset| {
        let applied = ae_cuts::suggest_cuts(store, asset, &state.paths.cache, &request.params())?;
        tracing::info!(
            asset = asset.id.0,
            changes = applied.changes.len(),
            revision = applied.revision,
            "cuts suggested"
        );
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn set_operation_state(
    app: AppHandle,
    asset_id: u32,
    operation_id: u32,
    state: OperationStateView,
) -> Result<EditView, CommandError> {
    edit(app, asset_id, move |_, store, _| {
        ae_cuts::set_state(store, OpId(i64::from(operation_id)), state.into())?;
        Ok(())
    })
    .await
}

/// Accepts every undecided suggestion of the asset, as one undoable step.
#[tauri::command]
pub async fn accept_all_cuts(app: AppHandle, asset_id: u32) -> Result<EditView, CommandError> {
    edit(app, asset_id, |_, store, asset| {
        ae_cuts::accept_all(store, asset)?;
        Ok(())
    })
    .await
}

/// Moves the edges of an operation. It becomes the user's own: accepted,
/// and never replaced by the engine.
#[tauri::command]
pub async fn adjust_operation(
    app: AppHandle,
    asset_id: u32,
    operation_id: u32,
    start_ms: u32,
    end_ms: u32,
) -> Result<EditView, CommandError> {
    edit(app, asset_id, move |_, store, asset| {
        let range = SourceRange::new(
            Micros::from_millis(i64::from(start_ms)),
            // The view rounds the end of the media down to a millisecond.
            Micros::from_millis(i64::from(end_ms)).min(asset.probe.duration),
        );
        ae_cuts::adjust_range(store, asset, OpId(i64::from(operation_id)), range)?;
        Ok(())
    })
    .await
}

/// Cuts a stretch marked by hand in the player (I, O and Delete).
#[tauri::command]
pub async fn cut_range(
    app: AppHandle,
    asset_id: u32,
    start_ms: u32,
    end_ms: u32,
) -> Result<EditView, CommandError> {
    edit(app, asset_id, move |_, store, asset| {
        let range = SourceRange::new(
            Micros::from_millis(i64::from(start_ms)),
            // The player can stand a little past the last millisecond.
            Micros::from_millis(i64::from(end_ms)).min(asset.probe.duration),
        );
        ae_cuts::cut_range(store, asset, range)?;
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn undo(app: AppHandle, asset_id: u32) -> Result<EditView, CommandError> {
    edit(app, asset_id, |_, store, _| {
        store.undo()?;
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn redo(app: AppHandle, asset_id: u32) -> Result<EditView, CommandError> {
    edit(app, asset_id, |_, store, _| {
        store.redo()?;
        Ok(())
    })
    .await
}

/// One command of the project, for the history screen.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntryView {
    pub id: u32,
    /// Kind of the command, for example `cuts.accept`.
    pub kind: String,
    /// When it was made, in seconds since the Unix epoch.
    pub at: u32,
    /// Undone, and still there to be redone.
    pub undone: bool,
}

/// How many commands the history shows, the newest ones.
const HISTORY_LIMIT: usize = 200;

/// The edits made to the open project, newest first.
#[tauri::command]
pub async fn edit_history(app: AppHandle) -> Result<Vec<HistoryEntryView>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<AppState>().with_project(|open| {
            let entries = open.store.history(HISTORY_LIMIT)?;
            Ok(entries
                .into_iter()
                .map(|entry| HistoryEntryView {
                    id: u32::try_from(entry.command.id).unwrap_or(u32::MAX),
                    kind: entry.command.kind,
                    at: u32::try_from(entry.created_at_ms / 1000).unwrap_or(0),
                    undone: entry.undone,
                })
                .collect())
        })
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

/// A stretch of the waveform for the timeline, already reduced to about one
/// (minimum, maximum) pair per pixel.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WaveformWindow {
    /// Pairs per thousand seconds of audio in `peaks` (an integer, so the
    /// generated TypeScript type is a plain number).
    pub peaks_per_kilosecond: u32,
    /// Time of the first pair, in milliseconds.
    pub start_ms: u32,
    /// Minimum and maximum of each stretch, interleaved, from -32768 to 32767.
    pub peaks: Vec<i16>,
}

/// The waveform of `[start_ms, end_ms)` of an asset, for `pixels` of width.
/// Only the visible stretch travels, at the resolution it will be drawn in.
#[tauri::command]
pub async fn waveform_window(
    app: AppHandle,
    asset_id: u32,
    start_ms: u32,
    end_ms: u32,
    pixels: u32,
) -> Result<WaveformWindow, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let asset = state.with_project(|open| asset_of(&open.store, asset_id))?;
        let subject = ae_cuts::subject(&asset);
        let job = jobs(&state.paths.cache, &subject, &Versions::default())
            .into_iter()
            .find(|job| job.kind == AnalysisKind::Waveform && job.is_cached())
            .ok_or_else(|| CommandError::new(ErrorCode::NotAnalysed, "waveform"))?;
        let waveform = state
            .waveform(&job)
            .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?;

        let seconds = f64::from(end_ms.saturating_sub(start_ms).max(1)) / 1000.0;
        // At most a few thousand pairs, whatever is asked for.
        let wanted = f64::from(pixels.clamp(1, 8192)) / seconds;
        let level = waveform.level_for(wanted);
        let (first, peaks) = waveform.window(
            level,
            Micros::from_millis(i64::from(start_ms)),
            Micros::from_millis(i64::from(end_ms)),
        );
        let rate = waveform.peaks_per_second(level);
        Ok(WaveformWindow {
            peaks_per_kilosecond: (rate * 1000.0).round() as u32,
            start_ms: (first as f64 / rate * 1000.0).round() as u32,
            peaks: peaks.iter().flat_map(|peak| [peak.min, peak.max]).collect(),
        })
    })
    .await
    .map_err(|error| CommandError::new(ErrorCode::Internal, error.to_string()))?
}

#[cfg(test)]
mod tests {
    use ae_core::ops::Anchor;

    use super::*;

    fn cut() -> Operation {
        Operation {
            id: OpId(7),
            kind: OpKind::Cut,
            anchor: Anchor::Source {
                asset_id: AssetId(1),
                at: Micros(1_500_000),
            },
            range: SourceRange::new(Micros(1_500_400), Micros(2_250_999)),
            params: serde_json::json!({ "reason": "silence" }),
            origin: Origin::Auto {
                run_id: 1,
                module: "cuts".into(),
            },
            state: OpState::Suggested,
            pinned: false,
            confidence: Some(0.756),
            revision: 3,
        }
    }

    #[test]
    fn operations_are_shown_in_milliseconds() {
        let view = operation_view(&cut()).unwrap();
        assert_eq!((view.id, view.start_ms, view.end_ms), (7, 1500, 2250));
        assert_eq!(view.kind, OperationKindView::Cut);
        assert_eq!(view.state, OperationStateView::Suggested);
        assert!(!view.manual);
        assert_eq!(view.confidence, Some(76));
        assert_eq!(view.gain_cdb, None);
    }

    #[test]
    fn manual_work_and_gains_are_told_apart() {
        let adjusted = Operation {
            origin: Origin::Manual,
            pinned: true,
            state: OpState::Accepted,
            ..cut()
        };
        let view = operation_view(&adjusted).unwrap();
        assert!(view.manual);
        assert_eq!(view.confidence, None);

        let breath = Operation {
            kind: OpKind::Volume,
            params: serde_json::json!({ "reason": "breath", "gain_cdb": -1200 }),
            ..cut()
        };
        let view = operation_view(&breath).unwrap();
        assert_eq!(view.kind, OperationKindView::Gain);
        assert_eq!(view.gain_cdb, Some(-1200));

        // Kinds this version has no interface for are not sent.
        let caption = Operation {
            kind: OpKind::CaptionBlock,
            ..cut()
        };
        assert!(operation_view(&caption).is_none());
    }

    #[test]
    fn a_request_becomes_the_rules_of_the_engine() {
        let preset = CutsRequest::Preset {
            intensity: IntensityView::Dynamic,
        };
        assert_eq!(preset.params(), CutParams::preset(Intensity::Dynamic));
        let custom = CutsRequest::Custom {
            params: CustomCutsView {
                min_silence_ms: 450,
                kept_pause_ms: 200,
                margin_before_ms: 70,
                margin_after_ms: 110,
                breaths: BreathModeView::Attenuate,
                // A positive gain would make breaths louder: not allowed.
                breath_gain_cdb: 900,
            },
        };
        assert_eq!(
            custom.params(),
            CutParams {
                min_silence: Micros::from_millis(450),
                kept_pause: Micros::from_millis(200),
                margin_before: Micros::from_millis(70),
                margin_after: Micros::from_millis(110),
                breaths: BreathHandling::Attenuate { gain_cdb: 0 },
            }
        );
    }
}
