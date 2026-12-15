//! Video overlays on the timeline: B-roll and logos (ADR 0019, items 11
//! and 12).

use ae_core::ops::{OpId, OpKind, OpState, Operation};
use ae_core::project::MediaAsset;
use ae_store::{Applied, Change, ProjectStore};
use serde::{Deserialize, Serialize};

use crate::common::{self, TracksError};
use crate::reference::FileRef;

/// Highest layer: four layers of overlays at most.
pub const MAX_LAYER: u8 = 3;
/// How long a still picture lasts when it is added.
pub const IMAGE_SECONDS: i64 = 5;
/// Narrowest overlay, as a fraction of the width of the output.
pub const MIN_WIDTH: f32 = 0.02;

const WHAT: &str = "overlay";

/// What an `Overlay` operation keeps besides its place on the timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverlayParams {
    pub file: FileRef,
    /// Where the overlay starts inside a video; zero for a still picture.
    pub trim_us: i64,
    /// Centre of the overlay, as fractions of the width and height of the
    /// output.
    pub x: f32,
    pub y: f32,
    /// Width as a fraction of the width of the output; the height keeps the
    /// proportions of the file.
    pub width: f32,
    pub opacity: f32,
    /// 0 is under every other overlay.
    pub layer: u8,
}

impl OverlayParams {
    fn check(&self) -> Result<(), TracksError> {
        let inside = |value: f32| (0.0..=1.0).contains(&value);
        if !inside(self.x) || !inside(self.y) {
            return Err(TracksError::Invalid("the centre is outside the picture"));
        }
        if !(MIN_WIDTH..=1.0).contains(&self.width) {
            return Err(TracksError::Invalid("the width is outside 2% to 100%"));
        }
        if !inside(self.opacity) {
            return Err(TracksError::Invalid("the opacity is outside 0 to 100%"));
        }
        if self.layer > MAX_LAYER {
            return Err(TracksError::Invalid("there are four layers at most"));
        }
        Ok(())
    }

    /// The length of the file left after `trim_us`; `None` for a still
    /// picture, which lasts as long as wanted.
    fn available_us(&self) -> Option<i64> {
        (!self.file.image).then_some(self.file.duration_us)
    }
}

/// An overlay as it is drawn: its place in output time and its settings.
#[derive(Debug, Clone, PartialEq)]
pub struct OverlayClip {
    pub op: OpId,
    pub start_us: i64,
    pub end_us: i64,
    pub params: OverlayParams,
}

/// The overlays of `operations` that are drawn, from the lowest layer up
/// and in time order inside a layer.
pub fn overlays(operations: &[Operation]) -> Result<Vec<OverlayClip>, TracksError> {
    let mut clips = operations
        .iter()
        .filter(|op| op.kind == OpKind::Overlay && op.state == OpState::Accepted)
        .map(|op| {
            Ok(OverlayClip {
                op: op.id,
                start_us: op.range.start.0,
                end_us: op.range.end.0,
                params: common::params(op, WHAT)?,
            })
        })
        .collect::<Result<Vec<_>, TracksError>>()?;
    clips.sort_by_key(|clip| (clip.params.layer, clip.start_us, clip.op.0));
    Ok(clips)
}

/// Lays `file` over the video from `at_us`: a video over the whole picture
/// on layer 0 for all its length, a still picture in the top right corner
/// on layer 1 for [`IMAGE_SECONDS`].
pub fn add_overlay(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    file: FileRef,
    at_us: i64,
) -> Result<Applied, TracksError> {
    if !file.has_picture() {
        return Err(TracksError::NoPicture(file.path));
    }
    let params = if file.image {
        OverlayParams {
            file,
            trim_us: 0,
            x: 0.88,
            y: 0.12,
            width: 0.18,
            opacity: 1.0,
            layer: 1,
        }
    } else {
        OverlayParams {
            file,
            trim_us: 0,
            x: 0.5,
            y: 0.5,
            width: 1.0,
            opacity: 1.0,
            layer: 0,
        }
    };
    let length = params.available_us().unwrap_or(IMAGE_SECONDS * 1_000_000);
    common::check_span(at_us, at_us + length, 0, params.available_us())?;
    let op = common::manual_on_timeline(
        asset,
        OpKind::Overlay,
        at_us,
        at_us + length,
        common::json(&params, WHAT)?,
    );
    Ok(store.apply("overlay.add", vec![Change::Insert { op }])?)
}

/// A logo over the whole video on the top layer, for a command that does
/// more in the same undo step (a brand kit, ADR 0022, item 16). The span
/// ends at the length of the source, which no edit makes shorter than the
/// output; the export stops every overlay at the end of the output.
pub fn logo_overlay(
    asset: &MediaAsset,
    file: FileRef,
    x: f32,
    y: f32,
    width: f32,
    opacity: f32,
) -> Result<Operation, TracksError> {
    if !file.has_picture() {
        return Err(TracksError::NoPicture(file.path));
    }
    let params = OverlayParams {
        file,
        trim_us: 0,
        x,
        y,
        width,
        opacity,
        layer: MAX_LAYER,
    };
    params.check()?;
    let end_us = asset.probe.duration.0.max(1);
    common::check_span(0, end_us, 0, params.available_us())?;
    Ok(common::manual_on_timeline(
        asset,
        OpKind::Overlay,
        0,
        end_us,
        common::json(&params, WHAT)?,
    ))
}

/// Moves or trims an overlay, as [`crate::music::set_music_span`] does.
pub fn set_overlay_span(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    id: OpId,
    start_us: i64,
    end_us: i64,
    trim_us: i64,
) -> Result<Applied, TracksError> {
    let before = common::find(store, asset, id, OpKind::Overlay, WHAT)?;
    let mut params: OverlayParams = common::params(&before, WHAT)?;
    let trim_us = if params.file.image { 0 } else { trim_us };
    common::check_span(start_us, end_us, trim_us, params.available_us())?;
    params.trim_us = trim_us;
    let after = common::moved(&before, start_us, end_us, common::json(&params, WHAT)?);
    common::update(store, "overlay.span", before, after)
}

/// Places an overlay on the picture and on a layer.
pub fn set_overlay_placement(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    id: OpId,
    placement: Placement,
) -> Result<Applied, TracksError> {
    let before = common::find(store, asset, id, OpKind::Overlay, WHAT)?;
    let mut params: OverlayParams = common::params(&before, WHAT)?;
    params.x = placement.x;
    params.y = placement.y;
    params.width = placement.width;
    params.opacity = placement.opacity;
    params.layer = placement.layer;
    params.check()?;
    let after = common::moved(
        &before,
        before.range.start.0,
        before.range.end.0,
        common::json(&params, WHAT)?,
    );
    common::update(store, "overlay.placement", before, after)
}

/// Where an overlay goes on the picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub opacity: f32,
    pub layer: u8,
}

pub fn delete_overlay(
    store: &mut ProjectStore,
    asset: &MediaAsset,
    id: OpId,
) -> Result<Applied, TracksError> {
    let op = common::find(store, asset, id, OpKind::Overlay, WHAT)?;
    common::delete(store, "overlay.delete", op)
}
