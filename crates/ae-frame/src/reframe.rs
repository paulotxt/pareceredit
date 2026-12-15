//! The `Reframe` operations of a video (ADR 0020, item 5) and the window
//! they give at each moment of the source.
//!
//! Two kinds share the operation kind, as the `Ducking` of ADR 0019 does:
//!
//! - **format:** one per video, anchored on the source at 0: the output
//!   proportions and whether the window stays in the middle or follows the
//!   face. Without it the video keeps the proportions of the source;
//! - **hold:** a stretch of the source where the window stays on a point
//!   the user chose, easing in and out over 300 ms inside the stretch. In
//!   source time, so it follows the content when the cuts change.
//!
//! Every change is one command of the project and can be undone.

use ae_core::ops::{Anchor, OpId, OpKind, OpState, Operation, Origin, SourceRange};
use ae_core::project::MediaAsset;
use ae_core::time::Micros;
use ae_store::{Applied, Change, ProjectStore, StoreError};
use serde::{Deserialize, Serialize};

use crate::geometry::{window_size, Aspect, Size};
use crate::plan::Centre;

/// How long a hold takes to reach its point, and to leave it.
pub const HOLD_RAMP_US: i64 = 300_000;

/// A hold lasts at least this long.
pub const MIN_HOLD_US: i64 = 100_000;

#[derive(Debug, thiserror::Error)]
pub enum FrameError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("{0}")]
    Invalid(&'static str),
    #[error("two fixed framings cannot overlap")]
    Overlap,
    #[error("the operation is not a fixed framing of this video")]
    NotAHold,
    #[error("the stored framing cannot be read: {0}")]
    Corrupt(String),
    #[error("following the face is not available: the face model is not installed")]
    FacesUnavailable,
    #[error("{file}: {error}")]
    Cube {
        file: String,
        error: crate::colour::CubeError,
    },
    #[error("the LUT \"{0}\" is not in the LUT folder: import it again")]
    LutMissing(String),
    #[error("i/o error on {path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
}

/// Where the window goes outside the holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FollowMode {
    /// In the middle of the frame.
    Center,
    /// On the face (ADR 0020, items 7 to 9).
    Face,
}

/// The parameters of a `Reframe` operation as stored.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReframeParams {
    Format {
        aspect: Aspect,
        mode: FollowMode,
    },
    /// The centre of the window, as fractions of the source frame.
    Hold {
        x: f64,
        y: f64,
    },
}

/// A stretch where the window stays on a chosen point.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Hold {
    pub id: OpId,
    pub start: Micros,
    pub end: Micros,
    /// Centre of the window, as fractions of the source frame.
    pub x: f64,
    pub y: f64,
}

/// Everything the operations say about the framing of one video.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reframe {
    pub aspect: Aspect,
    pub mode: FollowMode,
    /// Sorted by start, never overlapping.
    pub holds: Vec<Hold>,
}

fn params_of(op: &Operation) -> Result<ReframeParams, FrameError> {
    serde_json::from_value(op.params.clone())
        .map_err(|error| FrameError::Corrupt(error.to_string()))
}

fn json(params: ReframeParams) -> Result<serde_json::Value, FrameError> {
    serde_json::to_value(params).map_err(|error| FrameError::Corrupt(error.to_string()))
}

/// The accepted `Reframe` operations of one video.
fn reframe_ops(operations: &[Operation]) -> impl Iterator<Item = &Operation> {
    operations
        .iter()
        .filter(|op| op.kind == OpKind::Reframe && op.state == OpState::Accepted)
}

/// The framing of a video from its operations, or `None` when it keeps the
/// proportions of the source. Holds without a format are kept but do
/// nothing.
pub fn read(operations: &[Operation]) -> Result<Option<Reframe>, FrameError> {
    let mut format = None;
    let mut holds = Vec::new();
    for op in reframe_ops(operations) {
        match params_of(op)? {
            ReframeParams::Format { aspect, mode } => format = Some((aspect, mode)),
            ReframeParams::Hold { x, y } => holds.push(Hold {
                id: op.id,
                start: op.range.start,
                end: op.range.end,
                x,
                y,
            }),
        }
    }
    holds.sort_by_key(|hold| hold.start);
    Ok(format.map(|(aspect, mode)| Reframe {
        aspect,
        mode,
        holds,
    }))
}

fn manual(asset: &MediaAsset, start: Micros, end: Micros, params: serde_json::Value) -> Operation {
    Operation {
        id: OpId(0),
        kind: OpKind::Reframe,
        anchor: Anchor::Source {
            asset_id: asset.id,
            at: start,
        },
        range: SourceRange::new(start, end),
        params,
        origin: Origin::Manual,
        state: OpState::Accepted,
        pinned: true,
        confidence: None,
        revision: 0,
    }
}

fn ops_of(store: &ProjectStore, asset: &MediaAsset) -> Result<Vec<Operation>, FrameError> {
    Ok(store
        .operations(Some(asset.id))?
        .into_iter()
        .filter(|op| op.kind == OpKind::Reframe)
        .collect())
}

/// Sets the format of the video, or removes it with `None` (the video then
/// keeps its proportions; the holds stay, without effect, and come back with
/// a format). `faces_available` says whether the face model is installed:
/// following the face is refused without it.
pub fn set_format(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    format: Option<(Aspect, FollowMode)>,
    faces_available: bool,
) -> Result<Applied, FrameError> {
    if matches!(format, Some((_, FollowMode::Face))) && !faces_available {
        return Err(FrameError::FacesUnavailable);
    }
    let mut current = None;
    for op in ops_of(store, asset)? {
        if matches!(params_of(&op)?, ReframeParams::Format { .. }) {
            current = Some(op);
        }
    }
    let change = match (current, format) {
        (None, None) => return Err(FrameError::Invalid("the video has no format to remove")),
        (Some(op), None) => Change::Delete { op },
        (None, Some((aspect, mode))) => Change::Insert {
            op: manual(
                asset,
                Micros::ZERO,
                asset.probe.duration,
                json(ReframeParams::Format { aspect, mode })?,
            ),
        },
        (Some(before), Some((aspect, mode))) => {
            let after = Operation {
                params: json(ReframeParams::Format { aspect, mode })?,
                ..before.clone()
            };
            Change::Update { before, after }
        }
    };
    Ok(store.apply("reframe.format", vec![change])?)
}

fn check_hold(start: Micros, end: Micros, x: f64, y: f64) -> Result<(), FrameError> {
    if start.0 < 0 || end.0 - start.0 < MIN_HOLD_US {
        return Err(FrameError::Invalid(
            "a fixed framing lasts at least 0.1 s, inside the video",
        ));
    }
    if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
        return Err(FrameError::Invalid(
            "the point of a fixed framing is outside the picture",
        ));
    }
    Ok(())
}

fn holds_of(store: &ProjectStore, asset: &MediaAsset) -> Result<Vec<Operation>, FrameError> {
    let mut holds = Vec::new();
    for op in ops_of(store, asset)? {
        if matches!(params_of(&op)?, ReframeParams::Hold { .. }) {
            holds.push(op);
        }
    }
    Ok(holds)
}

fn check_free(
    store: &ProjectStore,
    asset: &MediaAsset,
    except: Option<OpId>,
    start: Micros,
    end: Micros,
) -> Result<(), FrameError> {
    let busy = holds_of(store, asset)?
        .iter()
        .filter(|op| Some(op.id) != except && op.state == OpState::Accepted)
        .any(|op| op.range.start < end && start < op.range.end);
    if busy {
        Err(FrameError::Overlap)
    } else {
        Ok(())
    }
}

/// Keeps the window on (`x`, `y`) from `start` to `end` of the source.
pub fn add_hold(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    start: Micros,
    end: Micros,
    x: f64,
    y: f64,
) -> Result<Applied, FrameError> {
    check_hold(start, end, x, y)?;
    check_free(store, asset, None, start, end)?;
    let op = manual(asset, start, end, json(ReframeParams::Hold { x, y })?);
    Ok(store.apply("reframe.hold.add", vec![Change::Insert { op }])?)
}

/// Moves a hold, in time or in the picture.
pub fn set_hold(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    id: OpId,
    start: Micros,
    end: Micros,
    x: f64,
    y: f64,
) -> Result<Applied, FrameError> {
    check_hold(start, end, x, y)?;
    let before = holds_of(store, asset)?
        .into_iter()
        .find(|op| op.id == id)
        .ok_or(FrameError::NotAHold)?;
    check_free(store, asset, Some(id), start, end)?;
    let after = Operation {
        anchor: Anchor::Source {
            asset_id: asset.id,
            at: start,
        },
        range: SourceRange::new(start, end),
        params: json(ReframeParams::Hold { x, y })?,
        pinned: true,
        ..before.clone()
    };
    Ok(store.apply("reframe.hold.set", vec![Change::Update { before, after }])?)
}

pub fn delete_hold(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    id: OpId,
) -> Result<Applied, FrameError> {
    let op = holds_of(store, asset)?
        .into_iter()
        .find(|op| op.id == id)
        .ok_or(FrameError::NotAHold)?;
    Ok(store.apply("reframe.hold.delete", vec![Change::Delete { op }])?)
}

/// How much `hold` decides the window at `at`: 0 outside it, 1 in its
/// middle, a raised-cosine ramp of [`HOLD_RAMP_US`] at each end (shorter
/// when the hold is shorter than two ramps).
fn hold_weight(hold: &Hold, at: Micros) -> f64 {
    if at < hold.start || at >= hold.end {
        return 0.0;
    }
    let ramp = HOLD_RAMP_US.min((hold.end.0 - hold.start.0) / 2).max(1) as f64;
    let from_edge = (at.0 - hold.start.0).min(hold.end.0 - at.0) as f64;
    if from_edge >= ramp {
        1.0
    } else {
        (1.0 - (std::f64::consts::PI * from_edge / ramp).cos()) / 2.0
    }
}

/// The centre of the window at `at` of the source: `follow(at)` (the middle,
/// or the face path) blended with the hold that covers `at`, kept so that
/// the window stays inside the frame. `source` is the frame as shown.
pub fn centre_at(
    reframe: &Reframe,
    source: Size,
    follow: impl Fn(Micros) -> Centre,
    at: Micros,
) -> Centre {
    let window = window_size(source, reframe.aspect);
    let (sw, sh) = (f64::from(source.width), f64::from(source.height));
    let (ww, wh) = (f64::from(window.width), f64::from(window.height));
    let keep = |c: Centre| Centre {
        x: c.x.clamp(ww / 2.0, (sw - ww / 2.0).max(ww / 2.0)),
        y: c.y.clamp(wh / 2.0, (sh - wh / 2.0).max(wh / 2.0)),
    };
    let base = keep(follow(at));
    // Holds never overlap: at most one covers `at`.
    let hold = reframe
        .holds
        .iter()
        .find(|hold| at >= hold.start && at < hold.end);
    match hold {
        None => base,
        Some(hold) => {
            let target = keep(Centre {
                x: hold.x * sw,
                y: hold.y * sh,
            });
            let w = hold_weight(hold, at);
            Centre {
                x: base.x + (target.x - base.x) * w,
                y: base.y + (target.y - base.y) * w,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: Size = Size::new(1920, 1080);

    fn reframe(holds: Vec<Hold>) -> Reframe {
        Reframe {
            aspect: Aspect::Vertical,
            mode: FollowMode::Center,
            holds,
        }
    }

    fn middle(_: Micros) -> Centre {
        Centre { x: 960.0, y: 540.0 }
    }

    fn hold(start_ms: i64, end_ms: i64, x: f64) -> Hold {
        Hold {
            id: OpId(1),
            start: Micros::from_millis(start_ms),
            end: Micros::from_millis(end_ms),
            x,
            y: 0.5,
        }
    }

    #[test]
    fn without_holds_the_window_follows() {
        let c = centre_at(&reframe(vec![]), SOURCE, middle, Micros::from_millis(500));
        assert_eq!(c, Centre { x: 960.0, y: 540.0 });
    }

    #[test]
    fn a_hold_eases_in_stays_and_eases_out() {
        let r = reframe(vec![hold(1000, 3000, 0.25)]);
        let x = |ms: i64| centre_at(&r, SOURCE, middle, Micros::from_millis(ms)).x;
        assert_eq!(x(999), 960.0);
        assert_eq!(x(1000), 960.0, "starts from the window it replaces");
        assert!(
            (x(1150) - 720.0).abs() < 1e-9,
            "halfway through the ramp: {}",
            x(1150)
        );
        assert_eq!(x(1300), 480.0);
        assert_eq!(x(2000), 480.0);
        assert!((x(2850) - 720.0).abs() < 1e-9, "{}", x(2850));
        assert_eq!(x(3000), 960.0);
    }

    #[test]
    fn a_short_hold_shares_its_length_between_the_ramps() {
        let r = reframe(vec![hold(1000, 1200, 0.25)]);
        let x = |ms: i64| centre_at(&r, SOURCE, middle, Micros::from_millis(ms)).x;
        assert_eq!(x(1100), 480.0, "the top of a 200 ms hold");
        assert!(x(1050) > 480.0 && x(1050) < 960.0);
    }

    #[test]
    fn a_hold_near_the_edge_keeps_the_window_inside() {
        let r = reframe(vec![hold(0, 2000, 0.0)]);
        let c = centre_at(&r, SOURCE, middle, Micros::from_millis(1000));
        assert_eq!(c.x, 304.0);
    }

    #[test]
    fn stored_params_have_a_stable_shape() {
        let format = json(ReframeParams::Format {
            aspect: Aspect::Portrait,
            mode: FollowMode::Center,
        })
        .unwrap();
        assert_eq!(
            format,
            serde_json::json!({"kind": "format", "aspect": "4:5", "mode": "center"})
        );
        let hold = json(ReframeParams::Hold { x: 0.25, y: 0.5 }).unwrap();
        assert_eq!(
            hold,
            serde_json::json!({"kind": "hold", "x": 0.25, "y": 0.5})
        );
    }
}
