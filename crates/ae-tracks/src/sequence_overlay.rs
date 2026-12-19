//! Overlays of the sequence of several videos: a still picture or a text,
//! on the timeline of the sequence, over every clip it crosses (ADR 0031,
//! items 1 to 7 and the amendment of item 2).
//!
//! They are `OpKind::Overlay` operations on the anchor of the sequence, with
//! parameters of their own: the readers of the overlays of a video read
//! only the operations of that video, and never see these.

use ae_core::ops::{OpId, OpKind, OpState, Operation};
use ae_store::{Applied, ProjectStore};
use ae_subtitles::template::{Animation, Effect};
use ae_subtitles::{Caption, CaptionWord, Scene};
use serde::{Deserialize, Serialize};

use crate::common::{self, Track, TracksError};
use crate::music::MAX_FADE_MS;
use crate::overlay::{Placement, IMAGE_SECONDS, MAX_LAYER, MIN_WIDTH};
use crate::reference::FileRef;

const WHAT: &str = "overlay of the sequence";

/// Longest text, in characters.
pub const TEXT_MAX_CHARS: usize = 500;
/// Smallest and largest size of a text, as fractions of the frame height.
pub const TEXT_MIN_SIZE: f32 = 0.02;
pub const TEXT_MAX_SIZE: f32 = 0.2;
/// The template a new text takes, and its size.
pub const TEXT_TEMPLATE: &str = "minimalista";
pub const TEXT_SIZE: f32 = 0.06;

/// A text drawn by the engine of the subtitles (ADR 0031, item 4): still,
/// without the animation and the highlighted word of its template.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextParams {
    pub content: String,
    /// The id of a built-in template of subtitles: its font, weight, colour,
    /// outline, shadow, background and alignment.
    pub template: String,
    /// Size of the font, as a fraction of the frame height.
    pub size: f32,
}

/// What an overlay of the sequence keeps besides its place on the timeline
/// of the sequence. Exactly one of `file` (a still picture) and `text`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SequenceOverlayParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<FileRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<TextParams>,
    /// A picture: its centre, as fractions of the frame of the sequence. A
    /// text: `y` is the bottom edge of its block, and `x` does not count.
    pub x: f32,
    pub y: f32,
    /// A picture: its width; a text: the widest a line may be. Fractions of
    /// the width of the frame of the sequence.
    pub width: f32,
    pub opacity: f32,
    /// 0 is under every other overlay of the sequence.
    pub layer: u8,
    #[serde(default)]
    pub fade_in_ms: u32,
    #[serde(default)]
    pub fade_out_ms: u32,
}

impl SequenceOverlayParams {
    fn check(&self) -> Result<(), TracksError> {
        let inside = |value: f32| (0.0..=1.0).contains(&value);
        match (&self.file, &self.text) {
            (Some(file), None) => {
                if !file.image {
                    return Err(TracksError::Invalid(
                        "an overlay of the sequence is a still picture or a text",
                    ));
                }
            }
            (None, Some(text)) => check_text(text)?,
            _ => {
                return Err(TracksError::Invalid(
                    "an overlay of the sequence has a picture or a text, not both",
                ))
            }
        }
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
}

fn check_text(text: &TextParams) -> Result<(), TracksError> {
    if text.content.trim().is_empty() {
        return Err(TracksError::Invalid("the text is empty"));
    }
    if text.content.chars().count() > TEXT_MAX_CHARS {
        return Err(TracksError::Invalid(
            "the text is longer than 500 characters",
        ));
    }
    if !(TEXT_MIN_SIZE..=TEXT_MAX_SIZE).contains(&text.size) {
        return Err(TracksError::Invalid(
            "the size of the text is outside 2% to 20%",
        ));
    }
    if ae_subtitles::builtin_template(&text.template).is_none() {
        return Err(TracksError::Invalid(
            "the template of the text does not exist",
        ));
    }
    Ok(())
}

/// The scene the engine of the subtitles draws a text with, the same for the
/// export and the preview (ADR 0031, items 4 and 13): the style of its
/// template at `text.size`, its bottom at `y` and its lines at most `width`
/// of the frame, with neither highlight nor animation; one line of the text
/// per line of the block, the words split at spaces.
pub fn text_scene(text: &TextParams, y: f32, width: f32) -> Result<Scene, TracksError> {
    let mut template = ae_subtitles::builtin_template(&text.template).ok_or(
        TracksError::Invalid("the template of the text does not exist"),
    )?;
    template.style.font_size = text.size;
    template.style.position.bottom = y;
    template.style.position.max_width = width;
    template.style.highlight = None;
    template.animation = Animation {
        enter: Effect::None,
        exit: Effect::None,
        duration_ms: 0,
    };
    let lines = text
        .content
        .lines()
        .map(|line| {
            line.split_whitespace()
                .map(|word| CaptionWord {
                    text: word.to_owned(),
                    start_us: 0,
                    end_us: i64::MAX,
                })
                .collect::<Vec<_>>()
        })
        .filter(|line| !line.is_empty())
        .collect();
    Ok(Scene {
        template,
        captions: vec![Caption {
            start_us: 0,
            end_us: i64::MAX,
            lines,
            style: None,
        }],
    })
}

/// An overlay of the sequence as it is drawn: its place in the time of the
/// sequence and its settings.
#[derive(Debug, Clone, PartialEq)]
pub struct SequenceOverlay {
    pub op: OpId,
    pub start_us: i64,
    pub end_us: i64,
    pub params: SequenceOverlayParams,
}

impl SequenceOverlay {
    /// The fade in and the fade out, in microseconds: as the music has them
    /// (`MusicClip::fades_us`), without its least fade at each edge, shared
    /// out in proportion when they do not fit (ADR 0031, item 6).
    pub fn fades_us(&self) -> (i64, i64) {
        let length = (self.end_us - self.start_us).max(0);
        let (fade_in, fade_out) = (
            i64::from(self.params.fade_in_ms) * 1000,
            i64::from(self.params.fade_out_ms) * 1000,
        );
        if fade_in + fade_out <= length {
            (fade_in, fade_out)
        } else {
            let share = length as f64 / (fade_in + fade_out) as f64;
            (
                (fade_in as f64 * share) as i64,
                (fade_out as f64 * share) as i64,
            )
        }
    }
}

/// The overlays of the sequence among `operations` (those of
/// [`crate::sequence_operations`]), from the lowest layer up and in time
/// order inside a layer.
pub fn sequence_overlays(operations: &[Operation]) -> Result<Vec<SequenceOverlay>, TracksError> {
    let mut overlays = operations
        .iter()
        .filter(|op| {
            op.kind == OpKind::Overlay
                && op.state == OpState::Accepted
                && matches!(op.anchor, ae_core::ops::Anchor::Sequence { .. })
        })
        .map(|op| {
            Ok(SequenceOverlay {
                op: op.id,
                start_us: op.range.start.0,
                end_us: op.range.end.0,
                params: common::params(op, WHAT)?,
            })
        })
        .collect::<Result<Vec<_>, TracksError>>()?;
    overlays.sort_by_key(|overlay| (overlay.params.layer, overlay.start_us, overlay.op.0));
    Ok(overlays)
}

/// The length a new overlay gets at `at_us`: [`IMAGE_SECONDS`], up to the
/// end of the sequence.
fn new_length(at_us: i64, sequence_end_us: i64) -> i64 {
    (IMAGE_SECONDS * 1_000_000).min(sequence_end_us - at_us)
}

fn add(
    store: &mut ProjectStore,
    label: &str,
    params: SequenceOverlayParams,
    at_us: i64,
    sequence_end_us: i64,
) -> Result<Applied, TracksError> {
    params.check()?;
    let end_us = at_us + new_length(at_us, sequence_end_us);
    common::check_span(at_us, end_us, 0, None)?;
    let op = common::manual_on_timeline(
        Track::Sequence,
        OpKind::Overlay,
        at_us,
        end_us,
        common::json(&params, WHAT)?,
    );
    Ok(store.apply(label, vec![ae_store::Change::Insert { op }])?)
}

/// Lays the still picture `file` over the sequence from `at_us`, in the top
/// right corner of the frame, on layer 1, for [`IMAGE_SECONDS`] or up to
/// `sequence_end_us`.
pub fn add_sequence_image(
    store: &mut ProjectStore,
    file: FileRef,
    at_us: i64,
    sequence_end_us: i64,
) -> Result<Applied, TracksError> {
    if !file.has_picture() {
        return Err(TracksError::NoPicture(file.path));
    }
    let params = SequenceOverlayParams {
        file: Some(file),
        text: None,
        x: 0.88,
        y: 0.12,
        width: 0.18,
        opacity: 1.0,
        layer: 1,
        fade_in_ms: 0,
        fade_out_ms: 0,
    };
    add(
        store,
        "sequence.overlay.add",
        params,
        at_us,
        sequence_end_us,
    )
}

/// Lays `content` over the sequence from `at_us`, in the template
/// [`TEXT_TEMPLATE`], low in the frame, on layer 2.
pub fn add_sequence_text(
    store: &mut ProjectStore,
    content: &str,
    at_us: i64,
    sequence_end_us: i64,
) -> Result<Applied, TracksError> {
    let params = SequenceOverlayParams {
        file: None,
        text: Some(TextParams {
            content: content.to_owned(),
            template: TEXT_TEMPLATE.to_owned(),
            size: TEXT_SIZE,
        }),
        x: 0.5,
        y: 0.9,
        width: 0.8,
        opacity: 1.0,
        layer: 2,
        fade_in_ms: 0,
        fade_out_ms: 0,
    };
    add(
        store,
        "sequence.overlay.text",
        params,
        at_us,
        sequence_end_us,
    )
}

fn edit(
    store: &mut ProjectStore,
    id: OpId,
    label: &str,
    change: impl FnOnce(&mut SequenceOverlayParams),
) -> Result<Applied, TracksError> {
    let before = common::find(store, Track::Sequence, id, OpKind::Overlay, WHAT)?;
    let mut params: SequenceOverlayParams = common::params(&before, WHAT)?;
    change(&mut params);
    params.check()?;
    let after = common::moved(
        &before,
        before.range.start.0,
        before.range.end.0,
        common::json(&params, WHAT)?,
    );
    common::update(store, label, before, after)
}

/// Moves or trims an overlay of the sequence.
pub fn set_sequence_overlay_span(
    store: &mut ProjectStore,
    id: OpId,
    start_us: i64,
    end_us: i64,
) -> Result<Applied, TracksError> {
    let before = common::find(store, Track::Sequence, id, OpKind::Overlay, WHAT)?;
    let params: SequenceOverlayParams = common::params(&before, WHAT)?;
    common::check_span(start_us, end_us, 0, None)?;
    let after = common::moved(&before, start_us, end_us, common::json(&params, WHAT)?);
    common::update(store, "sequence.overlay.span", before, after)
}

/// Places an overlay of the sequence on the frame and on a layer.
pub fn set_sequence_overlay_placement(
    store: &mut ProjectStore,
    id: OpId,
    placement: Placement,
) -> Result<Applied, TracksError> {
    edit(store, id, "sequence.overlay.placement", |params| {
        params.x = placement.x;
        params.y = placement.y;
        params.width = placement.width;
        params.opacity = placement.opacity;
        params.layer = placement.layer;
    })
}

/// Sets the fades of an overlay of the sequence, up to 10 s each, as the
/// music's.
pub fn set_sequence_overlay_fades(
    store: &mut ProjectStore,
    id: OpId,
    fade_in_ms: u32,
    fade_out_ms: u32,
) -> Result<Applied, TracksError> {
    edit(store, id, "sequence.overlay.fades", |params| {
        params.fade_in_ms = fade_in_ms.min(MAX_FADE_MS);
        params.fade_out_ms = fade_out_ms.min(MAX_FADE_MS);
    })
}

/// Changes the text, its template and its size; a picture has no text and
/// is refused.
pub fn set_sequence_overlay_text(
    store: &mut ProjectStore,
    id: OpId,
    text: TextParams,
) -> Result<Applied, TracksError> {
    let before = common::find(store, Track::Sequence, id, OpKind::Overlay, WHAT)?;
    let params: SequenceOverlayParams = common::params(&before, WHAT)?;
    if params.text.is_none() {
        return Err(TracksError::Invalid("a picture has no text"));
    }
    edit(store, id, "sequence.overlay.text", |params| {
        params.text = Some(text);
    })
}

pub fn delete_sequence_overlay(store: &mut ProjectStore, id: OpId) -> Result<Applied, TracksError> {
    let op = common::find(store, Track::Sequence, id, OpKind::Overlay, WHAT)?;
    common::delete(store, "sequence.overlay.delete", op)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overlay(start_us: i64, end_us: i64, fade_in_ms: u32, fade_out_ms: u32) -> SequenceOverlay {
        SequenceOverlay {
            op: OpId(1),
            start_us,
            end_us,
            params: SequenceOverlayParams {
                file: None,
                text: Some(TextParams {
                    content: "Título".into(),
                    template: TEXT_TEMPLATE.into(),
                    size: TEXT_SIZE,
                }),
                x: 0.5,
                y: 0.9,
                width: 0.8,
                opacity: 1.0,
                layer: 2,
                fade_in_ms,
                fade_out_ms,
            },
        }
    }

    #[test]
    fn fades_that_do_not_fit_are_shared_out_and_none_has_a_least_fade() {
        assert_eq!(overlay(0, 5_000_000, 0, 0).fades_us(), (0, 0));
        assert_eq!(
            overlay(0, 5_000_000, 400, 600).fades_us(),
            (400_000, 600_000)
        );
        assert_eq!(
            overlay(0, 1_000_000, 1500, 500).fades_us(),
            (750_000, 250_000)
        );
    }

    #[test]
    fn a_text_and_a_picture_are_checked() {
        let mut params = overlay(0, 1, 0, 0).params;
        assert!(params.check().is_ok());
        params.text.as_mut().unwrap().template = "nenhum".into();
        assert!(params.check().is_err());
        params.text.as_mut().unwrap().template = TEXT_TEMPLATE.into();
        params.text.as_mut().unwrap().content = "  ".into();
        assert!(params.check().is_err());
        params.text.as_mut().unwrap().content = "a".repeat(501);
        assert!(params.check().is_err());
        params.text = None;
        assert!(params.check().is_err(), "neither a picture nor a text");
    }

    #[test]
    fn a_text_is_drawn_with_its_lines_and_without_animation() {
        let text = TextParams {
            content: "Primeira linha\n\n  segunda   linha ".into(),
            template: TEXT_TEMPLATE.into(),
            size: 0.08,
        };
        let scene = text_scene(&text, 0.7, 0.5).unwrap();
        let caption = &scene.captions[0];
        assert_eq!(caption.text(), "Primeira linha\nsegunda linha");
        assert_eq!(scene.template.style.font_size, 0.08);
        assert_eq!(scene.template.style.position.bottom, 0.7);
        assert_eq!(scene.template.style.position.max_width, 0.5);
        assert!(scene.template.style.highlight.is_none());
        assert_eq!(scene.template.animation.enter, Effect::None);
        // Drawn by the engine at any instant, the same pixels.
        let mut engine = ae_subtitles::Engine::new(ae_subtitles::builtin_fonts());
        let mut first = ae_subtitles::Canvas::new(320, 180);
        let mut later = ae_subtitles::Canvas::new(320, 180);
        let drawn = engine.render_scene(&scene, 0, &mut first).unwrap();
        engine.render_scene(&scene, 3_600_000_000, &mut later);
        assert_eq!(first.pixels(), later.pixels());
        // The bottom of the block near 70% of the height.
        let bottom = drawn.y + drawn.height;
        assert!((110..=135).contains(&bottom), "bottom at {bottom}");
    }

    #[test]
    fn parameters_without_fades_read_with_fades_at_zero() {
        let params: SequenceOverlayParams = serde_json::from_value(serde_json::json!({
            "text": { "content": "a", "template": TEXT_TEMPLATE, "size": 0.06 },
            "x": 0.5, "y": 0.9, "width": 0.8, "opacity": 1.0, "layer": 2,
        }))
        .unwrap();
        assert_eq!((params.fade_in_ms, params.fade_out_ms), (0, 0));
        assert!(params.file.is_none());
    }
}
