//! The picture transforms of step 2 of the render order
//! (docs/ESPECIFICACAO.md §4): reframing, emphasis zoom and colour (v2,
//! ADR 0020).
//!
//! This crate holds the arithmetic only: the window of each frame, the
//! smoothing of the face track and, later, the colour table. Reading the
//! project, decoding frames and running FFmpeg live in the callers, so the
//! same functions serve the export and the preview.

pub mod colour;
pub mod geometry;
pub mod one_euro;
pub mod plan;
pub mod reframe;
pub mod track;
pub mod zoom;

pub use colour::{ColourParams, Cube, CubeError, LutRef};
pub use geometry::{window_size, Aspect, Size};
pub use plan::{centre_path, face_path, Centre, PlanParams};
pub use reframe::{centre_at, FollowMode, FrameError, Hold, Reframe, ReframeParams};
pub use track::Detection;
pub use zoom::{
    final_window, upscale, Rect, Upscale, Zoom, ZoomCentre, ZoomParams, ZoomSpan, ZoomStyle,
    ZoomTrack,
};
