//! The emphasis zoom (ADR 0020, items 12 to 15): `Zoom` operations on
//! words, their shape in time, the final window of each frame and the
//! warnings about the resolution available.
//!
//! Everything is in source time. A zoom whose word is cut leaves the output
//! and stays in the project, as the subtitles do.

use ae_core::ops::{Anchor, OpId, OpKind, OpState, Operation, Origin, SourceRange};
use ae_core::project::MediaAsset;
use ae_core::time::Micros;
use ae_core::words::Word;
use ae_store::{Applied, Change, ProjectStore};
use serde::{Deserialize, Serialize};

use crate::geometry::{window_size, Size};
use crate::plan::Centre;
use crate::reframe::{centre_at, FrameError, Reframe};

/// The module that owns the automatic zooms.
pub const ZOOM_MODULE: &str = "zoom";

/// The range of the scale at the peak, both ends allowed.
pub const MIN_SCALE: f64 = 1.0;
pub const MAX_SCALE: f64 = 2.0;

/// A smooth zoom rises over this long, ending where the word starts.
pub const RISE_US: i64 = 200_000;
/// The peak lasts this long past the end of the word.
pub const LINGER_US: i64 = 150_000;
/// Every zoom goes back over this long.
pub const FALL_US: i64 = 300_000;
/// Two zooms closer than this, peak to peak, are one.
pub const MERGE_GAP_US: i64 = 600_000;

/// The scales of the automatic zooms, by the level of the mark.
pub const AUTO_HIGHLIGHT: f64 = 1.12;
pub const AUTO_IMPACT: f64 = 1.25;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZoomStyle {
    /// Rises over 200 ms into the word.
    Smooth,
    /// Jumps in at the start of the word.
    Punch,
}

/// What the zoom closes in on.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ZoomCentre {
    /// The middle of the reframing window: the target it follows.
    Target,
    /// A point of the reframing window, as fractions of it.
    Point { x: f64, y: f64 },
}

/// The parameters of a `Zoom` operation as stored.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ZoomParams {
    /// The scale at the peak, 1.0 to 2.0.
    pub scale: f64,
    pub style: ZoomStyle,
    pub centre: ZoomCentre,
}

impl ZoomParams {
    /// Refuses a scale out of range or a point outside the window: neither
    /// is ever clamped in silence (ADR 0020, item 12).
    pub fn check(&self) -> Result<(), FrameError> {
        if !(MIN_SCALE..=MAX_SCALE).contains(&self.scale) {
            return Err(FrameError::Invalid("the zoom scale goes from 1.0 to 2.0"));
        }
        if let ZoomCentre::Point { x, y } = self.centre {
            if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
                return Err(FrameError::Invalid(
                    "the point of a zoom is outside the picture",
                ));
            }
        }
        Ok(())
    }
}

/// An accepted zoom of the project, on the word that `start`..`end` covers.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Zoom {
    pub id: OpId,
    pub word_id: i64,
    pub start: Micros,
    pub end: Micros,
    pub params: ZoomParams,
}

fn params_of(op: &Operation) -> Result<ZoomParams, FrameError> {
    serde_json::from_value(op.params.clone())
        .map_err(|error| FrameError::Corrupt(format!("zoom {}: {error}", op.id.0)))
}

fn json(params: ZoomParams) -> Result<serde_json::Value, FrameError> {
    serde_json::to_value(params).map_err(|error| FrameError::Corrupt(error.to_string()))
}

fn word_of(op: &Operation) -> Result<i64, FrameError> {
    match op.anchor {
        Anchor::Word { word_id, .. } => Ok(word_id),
        _ => Err(FrameError::Corrupt(format!(
            "zoom {}: not anchored on a word",
            op.id.0
        ))),
    }
}

/// The accepted zooms of a video, by start. Fails on one that cannot be
/// read: leaving it out would drop the user's zoom in silence.
pub fn zooms(operations: &[Operation]) -> Result<Vec<Zoom>, FrameError> {
    let mut out = Vec::new();
    for op in operations
        .iter()
        .filter(|op| op.kind == OpKind::Zoom && op.state == OpState::Accepted)
    {
        out.push(Zoom {
            id: op.id,
            word_id: word_of(op)?,
            start: op.range.start,
            end: op.range.end,
            params: params_of(op)?,
        });
    }
    out.sort_by_key(|zoom| (zoom.start, zoom.id.0));
    Ok(out)
}

fn zoom_op(
    asset: &MediaAsset,
    word: &Word,
    params: serde_json::Value,
    origin: Origin,
) -> Operation {
    let manual = origin == Origin::Manual;
    Operation {
        id: OpId(0),
        kind: OpKind::Zoom,
        anchor: Anchor::Word {
            asset_id: asset.id,
            word_id: word.id.0,
        },
        range: SourceRange::new(word.start, word.end),
        params,
        origin,
        state: OpState::Accepted,
        pinned: manual,
        confidence: None,
        revision: 0,
    }
}

fn zoom_ops(store: &ProjectStore, asset: &MediaAsset) -> Result<Vec<Operation>, FrameError> {
    Ok(store
        .operations(Some(asset.id))?
        .into_iter()
        .filter(|op| op.kind == OpKind::Zoom)
        .collect())
}

/// Adds a zoom on the word `word_id`. A word has at most one zoom in
/// effect; a refused automatic zoom does not count.
pub fn add_zoom(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    word_id: i64,
    params: ZoomParams,
) -> Result<Applied, FrameError> {
    params.check()?;
    let words = store.words(asset.id)?;
    let word = words
        .iter()
        .find(|word| word.id.0 == word_id)
        .ok_or(FrameError::Invalid("the word is not in this video"))?;
    for op in zoom_ops(store, asset)? {
        if op.state != OpState::Rejected && word_of(&op)? == word_id {
            return Err(FrameError::Invalid("the word already has a zoom"));
        }
    }
    let op = zoom_op(asset, word, json(params)?, Origin::Manual);
    Ok(store.apply("zoom.add", vec![Change::Insert { op }])?)
}

fn find_zoom(store: &ProjectStore, asset: &MediaAsset, id: OpId) -> Result<Operation, FrameError> {
    zoom_ops(store, asset)?
        .into_iter()
        .find(|op| op.id == id)
        .ok_or(FrameError::Invalid(
            "the operation is not a zoom of this video",
        ))
}

/// Changes a zoom. A changed automatic zoom is pinned: running the
/// automatic zoom again leaves it alone (ADR 0020, item 13).
pub fn set_zoom(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    id: OpId,
    params: ZoomParams,
) -> Result<Applied, FrameError> {
    params.check()?;
    let before = find_zoom(store, asset, id)?;
    let after = Operation {
        params: json(params)?,
        pinned: true,
        state: OpState::Accepted,
        ..before.clone()
    };
    Ok(store.apply("zoom.set", vec![Change::Update { before, after }])?)
}

/// Removes a zoom. An automatic one is kept as refused, so that running
/// the automatic zoom again does not bring it back to the same word.
pub fn delete_zoom(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    id: OpId,
) -> Result<Applied, FrameError> {
    let op = find_zoom(store, asset, id)?;
    let change = match op.origin {
        Origin::Manual => Change::Delete { op },
        Origin::Auto { .. } => {
            let after = Operation {
                state: OpState::Rejected,
                ..op.clone()
            };
            Change::Update { before: op, after }
        }
    };
    Ok(store.apply("zoom.delete", vec![change])?)
}

/// The level of an `Emphasis` mark, as ADR 0017 stores it. Read here
/// rather than through `ae-effects`, which depends on the export.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum MarkLevel {
    Highlight,
    Impact,
}

#[derive(Deserialize)]
struct MarkParams {
    level: MarkLevel,
}

/// "Zoom on the marked words": an automatic zoom on each word with an
/// accepted mark, 1.12 for a highlight and 1.25 for an impact, smooth, on
/// the target. Running it again replaces only its own zooms that nobody
/// touched; a word whose zoom was refused, pinned or placed by hand keeps
/// it. One command, which one undo takes back.
pub fn zoom_marked_words(
    store: &mut ProjectStore,
    asset: &MediaAsset,
) -> Result<Applied, FrameError> {
    // The run is named after the revision it will create.
    let run_id = i64::try_from(store.revision()? + 1).unwrap_or(i64::MAX);
    let operations = store.operations(Some(asset.id))?;
    let words = store.words(asset.id)?;
    let mut changes = Vec::new();
    let mut taken = std::collections::BTreeSet::new();
    for op in operations.iter().filter(|op| op.kind == OpKind::Zoom) {
        if op.is_replaceable_by(ZOOM_MODULE) {
            changes.push(Change::Delete { op: op.clone() });
        } else {
            taken.insert(word_of(op)?);
        }
    }
    for op in operations
        .iter()
        .filter(|op| op.kind == OpKind::Emphasis && op.state == OpState::Accepted)
    {
        let word_id = word_of(op)?;
        let mark: MarkParams = serde_json::from_value(op.params.clone())
            .map_err(|error| FrameError::Corrupt(format!("mark {}: {error}", op.id.0)))?;
        if !taken.insert(word_id) {
            continue;
        }
        let word = words
            .iter()
            .find(|word| word.id.0 == word_id)
            .ok_or_else(|| FrameError::Corrupt(format!("mark {}: the word is gone", op.id.0)))?;
        let scale = match mark.level {
            MarkLevel::Highlight => AUTO_HIGHLIGHT,
            MarkLevel::Impact => AUTO_IMPACT,
        };
        let params = ZoomParams {
            scale,
            style: ZoomStyle::Smooth,
            centre: ZoomCentre::Target,
        };
        let origin = Origin::Auto {
            run_id,
            module: ZOOM_MODULE.to_owned(),
        };
        changes.push(Change::Insert {
            op: zoom_op(asset, word, json(params)?, origin),
        });
    }
    Ok(store.apply("zoom.auto", changes)?)
}

/// One zoom in time, after merging: the scale rises from 1 over
/// `rise_start..peak_start`, stays at `scale` until `peak_end` and goes
/// back to 1 at `fall_end`.
#[derive(Debug, Clone, PartialEq)]
pub struct ZoomSpan {
    /// The zooms it is made of.
    pub ids: Vec<OpId>,
    pub rise_start: Micros,
    pub peak_start: Micros,
    pub peak_end: Micros,
    pub fall_end: Micros,
    pub scale: f64,
    pub centre: ZoomCentre,
}

fn eased(from: f64, to: f64, u: f64) -> f64 {
    from + (to - from) * (1.0 - (std::f64::consts::PI * u.clamp(0.0, 1.0)).cos()) / 2.0
}

impl ZoomSpan {
    fn of(zoom: &Zoom) -> Self {
        let rise = match zoom.params.style {
            ZoomStyle::Smooth => RISE_US,
            ZoomStyle::Punch => 0,
        };
        let peak_end = zoom.end + Micros(LINGER_US);
        Self {
            ids: vec![zoom.id],
            rise_start: zoom.start - Micros(rise),
            peak_start: zoom.start,
            peak_end,
            fall_end: peak_end + Micros(FALL_US),
            scale: zoom.params.scale,
            centre: zoom.params.centre,
        }
    }

    /// The scale at `at`: 1 outside the span.
    pub fn scale_at(&self, at: Micros) -> f64 {
        if at < self.rise_start || at >= self.fall_end {
            1.0
        } else if at < self.peak_start {
            let u =
                (at.0 - self.rise_start.0) as f64 / (self.peak_start.0 - self.rise_start.0) as f64;
            eased(1.0, self.scale, u)
        } else if at < self.peak_end {
            self.scale
        } else {
            let u = (at.0 - self.peak_end.0) as f64 / (self.fall_end.0 - self.peak_end.0) as f64;
            eased(self.scale, 1.0, u)
        }
    }
}

/// The zooms of a video in the output: the ones whose word is cut left
/// out, the close ones merged.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ZoomTrack {
    pub spans: Vec<ZoomSpan>,
}

impl ZoomTrack {
    /// `kept` says whether a moment of the source is in the output; a zoom
    /// whose word starts in a cut leaves the output (ADR 0020, item 12).
    ///
    /// Two zooms whose peaks are less than 600 ms apart become one: the
    /// peak runs from the first to the second at the larger scale, and
    /// closes in on the centre of the larger one (the first on a tie). Apart
    /// by 600 ms or more, the fall of one (300 ms) and the rise of the next
    /// (200 ms) never meet.
    pub fn new(zooms: &[Zoom], kept: impl Fn(Micros) -> bool) -> Self {
        let mut sorted: Vec<&Zoom> = zooms.iter().filter(|zoom| kept(zoom.start)).collect();
        sorted.sort_by_key(|zoom| (zoom.start, zoom.id.0));
        let mut spans: Vec<ZoomSpan> = Vec::new();
        for zoom in sorted {
            let next = ZoomSpan::of(zoom);
            match spans.last_mut() {
                Some(last) if next.peak_start.0 - last.peak_end.0 < MERGE_GAP_US => {
                    last.ids.push(zoom.id);
                    if next.scale > last.scale {
                        last.scale = next.scale;
                        last.centre = next.centre;
                    }
                    if next.peak_end > last.peak_end {
                        last.peak_end = next.peak_end;
                        last.fall_end = next.fall_end;
                    }
                }
                _ => spans.push(next),
            }
        }
        Self { spans }
    }

    /// The span that acts at `at`, if any. Spans never overlap.
    pub fn span_at(&self, at: Micros) -> Option<&ZoomSpan> {
        self.spans
            .iter()
            .find(|span| at >= span.rise_start && at < span.fall_end)
    }

    pub fn is_empty(&self) -> bool {
        self.spans.is_empty()
    }
}

/// A rectangle of the source frame as shown, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// The window of the frame at `at` of the source (ADR 0020, item 14): the
/// reframing window (the whole frame without a format), closed in on by
/// the zoom around its centre and kept inside the reframing window. The
/// export crops exactly this; the preview gets it as fractions.
pub fn final_window(
    reframe: Option<&Reframe>,
    zooms: &ZoomTrack,
    source: Size,
    follow: &dyn Fn(Micros) -> Centre,
    at: Micros,
) -> Rect {
    let (sw, sh) = (f64::from(source.width), f64::from(source.height));
    let base = match reframe {
        None => Rect {
            x: 0.0,
            y: 0.0,
            width: sw,
            height: sh,
        },
        Some(reframe) => {
            let window = window_size(source, reframe.aspect);
            let (ww, wh) = (f64::from(window.width), f64::from(window.height));
            let centre = centre_at(reframe, source, follow, at);
            Rect {
                x: centre.x - ww / 2.0,
                y: centre.y - wh / 2.0,
                width: ww,
                height: wh,
            }
        }
    };
    let Some(span) = zooms.span_at(at) else {
        return base;
    };
    let scale = span.scale_at(at);
    let (width, height) = (base.width / scale, base.height / scale);
    let (cx, cy) = match span.centre {
        ZoomCentre::Target => (base.x + base.width / 2.0, base.y + base.height / 2.0),
        ZoomCentre::Point { x, y } => (base.x + x * base.width, base.y + y * base.height),
    };
    Rect {
        x: (cx - width / 2.0).clamp(base.x, base.x + base.width - width),
        y: (cy - height / 2.0).clamp(base.y, base.y + base.height - height),
        width,
        height,
    }
}

/// How much the picture is enlarged, when it is (ADR 0020, item 15).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Upscale {
    /// The reframing window has fewer pixels than the output: by this
    /// factor, before any zoom.
    pub format: Option<f64>,
    /// The zoom passes the resolution available: the final factor at its peak.
    pub zoom: Option<f64>,
}

/// The warnings for a source of width `source_width`, a reframing window
/// of width `window_width` (the source width without a format), an output
/// of width `output_width` and a zoom of `scale` at its peak. The zoom
/// warns when the final window is narrower than the output **and** than
/// the reframing window: it enlarges past what the format already did, or
/// enlarges where nothing did.
pub fn upscale(window_width: u32, output_width: u32, scale: f64) -> Upscale {
    let (window, output) = (f64::from(window_width), f64::from(output_width));
    let format = (window < output).then(|| output / window);
    let zoomed = window / scale;
    let zoom = (zoomed < output && zoomed < window).then(|| output / zoomed);
    Upscale { format, zoom }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Aspect;
    use crate::reframe::FollowMode;

    fn zoom(id: i64, start_ms: i64, end_ms: i64, scale: f64, style: ZoomStyle) -> Zoom {
        Zoom {
            id: OpId(id),
            word_id: id,
            start: Micros::from_millis(start_ms),
            end: Micros::from_millis(end_ms),
            params: ZoomParams {
                scale,
                style,
                centre: ZoomCentre::Target,
            },
        }
    }

    fn all(_: Micros) -> bool {
        true
    }

    #[test]
    fn a_smooth_zoom_rises_into_the_word_lingers_and_falls() {
        let track = ZoomTrack::new(&[zoom(1, 1000, 1400, 1.2, ZoomStyle::Smooth)], all);
        let span = &track.spans[0];
        let s = |ms: i64| span.scale_at(Micros::from_millis(ms));
        assert_eq!(s(799), 1.0);
        assert!((s(900) - 1.1).abs() < 1e-9, "halfway up: {}", s(900));
        assert_eq!(s(1000), 1.2);
        assert_eq!(s(1549), 1.2);
        assert!((s(1700) - 1.1).abs() < 1e-9, "halfway down: {}", s(1700));
        assert_eq!(s(1850), 1.0);
    }

    #[test]
    fn a_punch_jumps_in_at_the_word() {
        let track = ZoomTrack::new(&[zoom(1, 1000, 1400, 1.2, ZoomStyle::Punch)], all);
        let s = |ms: i64| track.spans[0].scale_at(Micros::from_millis(ms));
        assert_eq!(s(999), 1.0);
        assert_eq!(s(1000), 1.2);
    }

    #[test]
    fn close_zooms_merge_at_the_larger_scale_and_far_ones_do_not() {
        // Peak of the first ends at 1.55 s; the second starts 0.5 s later.
        let close = ZoomTrack::new(
            &[
                zoom(1, 1000, 1400, 1.12, ZoomStyle::Smooth),
                zoom(2, 2050, 2300, 1.25, ZoomStyle::Smooth),
            ],
            all,
        );
        assert_eq!(close.spans.len(), 1);
        let span = &close.spans[0];
        assert_eq!(span.scale, 1.25);
        assert_eq!(
            span.scale_at(Micros::from_millis(1800)),
            1.25,
            "no dip between"
        );
        assert_eq!(span.fall_end, Micros::from_millis(2750));
        // 0.6 s apart: two zooms, back to 1 in between.
        let far = ZoomTrack::new(
            &[
                zoom(1, 1000, 1400, 1.12, ZoomStyle::Smooth),
                zoom(2, 2150, 2300, 1.25, ZoomStyle::Smooth),
            ],
            all,
        );
        assert_eq!(far.spans.len(), 2);
        assert_eq!(far.spans[0].fall_end, Micros::from_millis(1850));
        assert_eq!(far.spans[1].rise_start, Micros::from_millis(1950));
    }

    #[test]
    fn a_zoom_on_a_cut_word_leaves_the_output() {
        let zooms = [zoom(1, 1000, 1400, 1.2, ZoomStyle::Smooth)];
        let track = ZoomTrack::new(&zooms, |at| at < Micros::from_millis(900));
        assert!(track.is_empty());
    }

    #[test]
    fn scales_out_of_range_are_refused_not_clamped() {
        let params = |scale| ZoomParams {
            scale,
            style: ZoomStyle::Smooth,
            centre: ZoomCentre::Target,
        };
        assert!(params(1.0).check().is_ok());
        assert!(params(2.0).check().is_ok());
        assert!(matches!(params(2.5).check(), Err(FrameError::Invalid(_))));
        assert!(matches!(params(0.9).check(), Err(FrameError::Invalid(_))));
        assert!(matches!(
            params(f64::NAN).check(),
            Err(FrameError::Invalid(_))
        ));
    }

    fn middle(_: Micros) -> Centre {
        Centre { x: 960.0, y: 540.0 }
    }

    #[test]
    fn the_final_window_closes_in_inside_the_reframing_window() {
        let source = Size::new(1920, 1080);
        let reframe = Reframe {
            aspect: Aspect::Vertical,
            mode: FollowMode::Center,
            holds: vec![],
        };
        let mut z = zoom(1, 1000, 1400, 2.0, ZoomStyle::Punch);
        let track = ZoomTrack::new(&[z], all);
        let at = Micros::from_millis(1200);
        let none = final_window(Some(&reframe), &ZoomTrack::default(), source, &middle, at);
        assert_eq!(
            none,
            Rect {
                x: 656.0,
                y: 0.0,
                width: 608.0,
                height: 1080.0
            }
        );
        let zoomed = final_window(Some(&reframe), &track, source, &middle, at);
        assert_eq!(
            zoomed,
            Rect {
                x: 808.0,
                y: 270.0,
                width: 304.0,
                height: 540.0
            }
        );
        // A point at the right edge: the window stays inside the reframing one.
        z.params.centre = ZoomCentre::Point { x: 1.0, y: 0.0 };
        let track = ZoomTrack::new(&[z], all);
        let edge = final_window(Some(&reframe), &track, source, &middle, at);
        assert_eq!(
            edge,
            Rect {
                x: 960.0,
                y: 0.0,
                width: 304.0,
                height: 540.0
            }
        );
        // Without a format the whole frame is the window.
        let plain = final_window(None, &track, source, &middle, at);
        assert_eq!(
            plain,
            Rect {
                x: 960.0,
                y: 0.0,
                width: 960.0,
                height: 540.0
            }
        );
    }

    /// The cases of ADR 0020, item 23.
    #[test]
    fn the_resolution_warnings_of_s9_a2() {
        let window = |w, h, aspect| window_size(Size::new(w, h), aspect).width;
        // 3840×2160 to 9:16 in 1080×1920.
        let w4k = window(3840, 2160, Aspect::Vertical);
        assert_eq!(w4k, 1216);
        assert_eq!((f64::from(w4k) / 1.10).floor(), 1105.0);
        assert_eq!(
            upscale(w4k, 1080, 1.0),
            Upscale {
                format: None,
                zoom: None
            }
        );
        assert_eq!(
            upscale(w4k, 1080, 1.10),
            Upscale {
                format: None,
                zoom: None
            }
        );
        let at_115 = upscale(w4k, 1080, 1.15);
        assert_eq!(at_115.format, None);
        assert!((at_115.zoom.unwrap_or(0.0) - 1080.0 * 1.15 / 1216.0).abs() < 1e-9);
        // 1920×1080 to 9:16 in 1080×1920: the format warns alone, any zoom warns too.
        let hd = window(1920, 1080, Aspect::Vertical);
        assert_eq!(hd, 608);
        let plain = upscale(hd, 1080, 1.0);
        assert!((plain.format.unwrap_or(0.0) - 1.776).abs() < 0.001);
        assert_eq!(plain.zoom, None);
        assert!(upscale(hd, 1080, 1.01).zoom.is_some());
        // 1920×1080 without a format, in 1920×1080.
        assert_eq!(
            upscale(1920, 1920, 1.0),
            Upscale {
                format: None,
                zoom: None
            }
        );
        let small = upscale(1920, 1920, 1.05);
        assert_eq!(small.format, None);
        assert!((small.zoom.unwrap_or(0.0) - 1.05).abs() < 1e-9);
        // A 4K source without a format into 1080p has room for a 2× zoom.
        assert_eq!(
            upscale(3840, 1920, 2.0),
            Upscale {
                format: None,
                zoom: None
            }
        );
    }
}
