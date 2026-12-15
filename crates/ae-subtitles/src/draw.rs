//! Drawing a whole subtitle block at one instant: layout, background, shadow,
//! outline, highlight and text, composed in a layer that is then laid over
//! the frame with the block's opacity.

use cosmic_text::{Attrs, Buffer, Family, Metrics, Shaping, Weight, Wrap};

use crate::animate::{frame_state, FrameState};
use crate::caption::{Caption, Scene};
use crate::raster::Mask;
use crate::template::{Align, BackgroundShape, HighlightKind, Style, Template, SAFE_MARGIN};
use crate::{Canvas, Engine, Rgba};

/// Line height as a multiple of the font size.
const LINE_HEIGHT: f32 = 1.25;

/// Area of the frame a block covers, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// One glyph placed on the frame.
struct PlacedGlyph {
    cache_key: cosmic_text::CacheKey,
    /// Pen position (whole pixels) of the glyph origin on the frame.
    x: i32,
    y: i32,
    /// Horizontal extent of the glyph advance, for boxes and highlights.
    left: f32,
    right: f32,
    word: Option<usize>,
    visible: bool,
}

struct PlacedLine {
    top: f32,
    height: f32,
    glyphs: Vec<PlacedGlyph>,
}

/// The words of one line as shaped text: the line string, and for each word
/// its index in the block and its byte range in that string.
struct LineText {
    text: String,
    words: Vec<(usize, usize, usize)>,
}

fn line_text(caption: &Caption, style: &Style) -> Vec<LineText> {
    let mut index = 0;
    caption
        .lines
        .iter()
        .map(|line| {
            let mut text = String::new();
            let mut words = Vec::new();
            for (position, word) in line.iter().enumerate() {
                if position > 0 {
                    text.push(' ');
                }
                let shown = if style.uppercase {
                    word.text.to_uppercase()
                } else {
                    word.text.clone()
                };
                let start = text.len();
                text.push_str(&shown);
                words.push((index, start, text.len()));
                index += 1;
            }
            LineText { text, words }
        })
        .collect()
}

impl Engine {
    /// Whether a font of `family` was given to the engine. A missing family
    /// must be reported, never replaced silently by another font.
    pub fn has_family(&self, family: &str) -> bool {
        self.fonts.db().faces().any(|face| {
            face.families
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case(family))
        })
    }

    /// Draws the block of `scene` on screen at `at_us` (output time) over
    /// `canvas`. The preview and the export both draw through here.
    pub fn render_scene(&mut self, scene: &Scene, at_us: i64, canvas: &mut Canvas) -> Option<Rect> {
        let caption = scene.caption_at(at_us)?;
        self.render_caption(&scene.template, caption, at_us, canvas)
    }

    /// Makes `font` (TTF or OTF bytes) available to the templates.
    pub fn add_font(&mut self, font: Vec<u8>) {
        self.fonts.db_mut().load_font_data(font);
    }

    /// Draws `caption` as it looks at `at_us` (output time) over `canvas`.
    /// Returns the area drawn on, or `None` when the block is not on screen
    /// at that instant or draws nothing.
    pub fn render_caption(
        &mut self,
        template: &Template,
        caption: &Caption,
        at_us: i64,
        canvas: &mut Canvas,
    ) -> Option<Rect> {
        let state = frame_state(&template.animation, caption, at_us)?;
        if state.opacity == 0 {
            return None;
        }
        let style = caption.style.as_ref().unwrap_or(&template.style);
        let lines = line_text(caption, style);
        let frame_width = canvas.width() as f32;
        let frame_height = canvas.height() as f32;

        // Shrink the whole block when its widest line does not fit.
        let safe_width = (1.0 - 2.0 * SAFE_MARGIN) * frame_width;
        let max_width = (style.position.max_width * frame_width).min(safe_width);
        let mut font_px = style.font_size * frame_height;
        let widest = self.widest_line(&lines, style, font_px, None);
        if widest > max_width && widest > 0.0 {
            font_px *= max_width / widest;
        }
        let laid_px = font_px * state.scale;
        let placed = self.place_lines(
            &lines,
            style,
            laid_px,
            font_px,
            &state,
            frame_width,
            frame_height,
        );

        let outline_px = style
            .outline
            .map_or(0, |o| (o.width * font_px).round().max(0.0) as usize);
        let (shadow_dx, shadow_dy, shadow_blur) = style.shadow.map_or((0, 0, 0), |s| {
            (
                (s.offset_x * font_px).round() as i64,
                (s.offset_y * font_px).round() as i64,
                (s.blur * font_px).round().max(0.0) as usize,
            )
        });
        let padding = style.background.map_or(0.0, |b| b.padding * font_px);
        let highlight_pad = 0.2 * font_px;

        // Bounding box of everything that may be drawn.
        let mut left = f32::MAX;
        let mut right = f32::MIN;
        let top = placed.first().map_or(0.0, |line| line.top);
        let bottom = placed.last().map_or(0.0, |line| line.top + line.height);
        for glyph in placed.iter().flat_map(|line| &line.glyphs) {
            left = left.min(glyph.left);
            right = right.max(glyph.right);
        }
        if left > right {
            return None;
        }
        let margin = outline_px as f32
            + (shadow_dx.unsigned_abs().max(shadow_dy.unsigned_abs()) + shadow_blur as u64) as f32
            + padding.max(highlight_pad)
            + 2.0;
        let x0 = (left - margin).floor().max(0.0) as i64;
        let y0 = (top - margin).floor().max(0.0) as i64;
        let x1 = ((right + margin).ceil() as i64).min(i64::from(canvas.width()));
        let y1 = ((bottom + margin).ceil() as i64).min(i64::from(canvas.height()));
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let (width, height) = ((x1 - x0) as usize, (y1 - y0) as usize);

        // Coverage of the visible text.
        let mut text = Mask::new(width, height);
        for glyph in placed.iter().flat_map(|line| &line.glyphs) {
            if glyph.visible {
                self.stamp_glyph(glyph, x0, y0, &mut text);
            }
        }

        let mut layer = Canvas::new(width as u32, height as u32);
        if let Some(background) = style.background {
            let mut boxes = Mask::new(width, height);
            for line in &placed {
                let visible = line.glyphs.iter().filter(|glyph| glyph.visible);
                let (l, r) = visible.fold((f32::MAX, f32::MIN), |(l, r), glyph| {
                    (l.min(glyph.left), r.max(glyph.right))
                });
                if l > r {
                    continue;
                }
                let (bl, bt) = (l - padding - x0 as f32, line.top - y0 as f32);
                let (br, bb) = (r + padding - x0 as f32, line.top + line.height - y0 as f32);
                let radius = match background.shape {
                    BackgroundShape::Box => 0.12 * font_px,
                    BackgroundShape::Pill => (bb - bt) / 2.0,
                };
                boxes.fill_rounded_rect(bl, bt, br, bb, radius);
            }
            layer.fill_mask(&boxes, 0, 0, background.color);
        }
        let outlined = style.outline.map(|_| text.dilate(outline_px));
        if let Some(shadow) = style.shadow {
            let source = outlined.as_ref().unwrap_or(&text).blur(shadow_blur);
            layer.fill_mask(&source, shadow_dx, shadow_dy, shadow.color);
        }
        if let (Some(outline), Some(mask)) = (style.outline, outlined.as_ref()) {
            layer.fill_mask(mask, 0, 0, outline.color);
        }
        let highlight = style.highlight;
        if let (Some(h), Some(active)) = (highlight, state.active_word) {
            if h.kind == HighlightKind::Background {
                let mut pill = Mask::new(width, height);
                for line in &placed {
                    let word = line
                        .glyphs
                        .iter()
                        .filter(|glyph| glyph.word == Some(active) && glyph.visible);
                    let (l, r) = word.fold((f32::MAX, f32::MIN), |(l, r), glyph| {
                        (l.min(glyph.left), r.max(glyph.right))
                    });
                    if l <= r {
                        let (pl, pt) = (l - highlight_pad - x0 as f32, line.top - y0 as f32);
                        let (pr, pb) = (
                            r + highlight_pad - x0 as f32,
                            line.top + line.height - y0 as f32,
                        );
                        pill.fill_rounded_rect(pl, pt, pr, pb, 0.25 * (pb - pt));
                    }
                }
                layer.fill_mask(&pill, 0, 0, h.color);
            }
        }
        for glyph in placed.iter().flat_map(|line| &line.glyphs) {
            if !glyph.visible {
                continue;
            }
            let active = glyph.word.is_some() && glyph.word == state.active_word;
            let color = match highlight {
                Some(h) if active && h.kind == HighlightKind::Background => {
                    h.text_color.unwrap_or(style.color)
                }
                Some(h) if active => h.color,
                _ => style.color,
            };
            self.paint_glyph(glyph, x0, y0, color, &mut layer);
        }

        canvas.draw_layer(&layer, x0, y0, state.opacity);
        Some(Rect {
            x: x0 as u32,
            y: y0 as u32,
            width: width as u32,
            height: height as u32,
        })
    }

    fn attrs<'a>(&self, style: &'a Style) -> Attrs<'a> {
        Attrs::new()
            .family(Family::Name(&style.font_family))
            .weight(Weight(style.font_weight))
    }

    /// Shapes one line at `font_px`, the active word at its highlight scale
    /// and each word at its own scale while it pops in.
    fn shape_line(
        &mut self,
        line: &LineText,
        style: &Style,
        font_px: f32,
        active: Option<usize>,
        word_scales: &[f32],
    ) -> Buffer {
        let metrics = Metrics::new(font_px, font_px * LINE_HEIGHT);
        let mut buffer = Buffer::new(&mut self.fonts, metrics);
        buffer.set_wrap(&mut self.fonts, Wrap::None);
        buffer.set_size(&mut self.fonts, None, None);
        let base = self.attrs(style);
        let scaled = style
            .highlight
            .filter(|h| h.kind == HighlightKind::Scale)
            .map(|h| font_px * h.scale);
        let mut spans: Vec<(&str, Attrs)> = Vec::new();
        let mut cursor = 0;
        for &(index, start, end) in &line.words {
            if start > cursor {
                spans.push((&line.text[cursor..start], base.clone()));
            }
            let mut attrs = base.clone().metadata(index + 1);
            let size = match (scaled, active == Some(index)) {
                (Some(size), true) => size,
                _ => font_px,
            };
            let size = size * word_scales.get(index).copied().unwrap_or(1.0);
            if size != font_px {
                attrs = attrs.metrics(Metrics::new(size, size * LINE_HEIGHT));
            }
            spans.push((&line.text[start..end], attrs));
            cursor = end;
        }
        buffer.set_rich_text(&mut self.fonts, spans, &base, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.fonts, false);
        buffer
    }

    fn widest_line(
        &mut self,
        lines: &[LineText],
        style: &Style,
        font_px: f32,
        active: Option<usize>,
    ) -> f32 {
        lines
            .iter()
            .map(|line| {
                let buffer = self.shape_line(line, style, font_px, active, &[]);
                buffer
                    .layout_runs()
                    .map(|run| run.line_w)
                    .fold(0.0, f32::max)
            })
            .fold(0.0, f32::max)
    }

    /// Lays the lines out at `laid_px` (the animated size), centred where the
    /// block sits at its resting size `font_px`.
    #[allow(clippy::too_many_arguments)]
    fn place_lines(
        &mut self,
        lines: &[LineText],
        style: &Style,
        laid_px: f32,
        font_px: f32,
        state: &FrameState,
        frame_width: f32,
        frame_height: f32,
    ) -> Vec<PlacedLine> {
        let resting_height = lines.len() as f32 * font_px * LINE_HEIGHT;
        let lowest = (1.0 - SAFE_MARGIN) * frame_height;
        let highest = SAFE_MARGIN * frame_height + resting_height;
        let bottom = (style.position.bottom * frame_height).clamp(highest.min(lowest), lowest)
            + state.offset_y * font_px;
        let centre = bottom - resting_height / 2.0;

        let shaped: Vec<(Buffer, &LineText)> = lines
            .iter()
            .map(|line| {
                let buffer =
                    self.shape_line(line, style, laid_px, state.active_word, &state.word_scales);
                (buffer, line)
            })
            .collect();
        let heights: Vec<f32> = shaped
            .iter()
            .map(|(buffer, _)| {
                buffer
                    .layout_runs()
                    .map(|run| run.line_height)
                    .fold(laid_px * LINE_HEIGHT, f32::max)
            })
            .collect();
        let total: f32 = heights.iter().sum();
        let mut top = centre - total / 2.0;

        let safe_left = SAFE_MARGIN * frame_width;
        let safe_right = (1.0 - SAFE_MARGIN) * frame_width;
        let mut placed = Vec::new();
        for ((buffer, line), height) in shaped.iter().zip(heights) {
            let mut glyphs = Vec::new();
            for run in buffer.layout_runs() {
                let line_left = match style.position.align {
                    Align::Left => safe_left,
                    Align::Center => (frame_width - run.line_w) / 2.0,
                    Align::Right => safe_right - run.line_w,
                };
                // Whole pixels keep glyph positions identical between frames.
                let origin_x = line_left.round();
                let baseline = (top + (height - run.line_height) / 2.0).round() + run.line_y;
                for glyph in run.glyphs {
                    let physical = glyph.physical((origin_x, baseline), 1.0);
                    let word = glyph.metadata.checked_sub(1);
                    let visible = word.is_some_and(|index| {
                        let shown = state
                            .visible_chars
                            .get(index)
                            .copied()
                            .unwrap_or(usize::MAX);
                        if shown == usize::MAX {
                            return true;
                        }
                        line.words.iter().find(|(i, _, _)| *i == index).is_some_and(
                            |&(_, start, end)| {
                                let word_text = &line.text[start..end];
                                let limit = word_text
                                    .char_indices()
                                    .nth(shown)
                                    .map_or(word_text.len(), |(at, _)| at);
                                glyph.start < start + limit
                            },
                        )
                    });
                    glyphs.push(PlacedGlyph {
                        cache_key: physical.cache_key,
                        x: physical.x,
                        y: physical.y,
                        left: origin_x + glyph.x,
                        right: origin_x + glyph.x + glyph.w,
                        word,
                        visible,
                    });
                }
            }
            placed.push(PlacedLine {
                top,
                height,
                glyphs,
            });
            top += height;
        }
        placed
    }

    /// Adds the coverage of one glyph to `mask`, whose origin is (x0, y0).
    fn stamp_glyph(&mut self, glyph: &PlacedGlyph, x0: i64, y0: i64, mask: &mut Mask) {
        self.for_each_glyph_pixel(glyph, x0, y0, |x, y, value| mask.stamp(x, y, value));
    }

    /// Blends one glyph in `color` onto `layer`, whose origin is (x0, y0).
    fn paint_glyph(
        &mut self,
        glyph: &PlacedGlyph,
        x0: i64,
        y0: i64,
        color: Rgba,
        layer: &mut Canvas,
    ) {
        let Rgba(r, g, b, a) = color;
        self.for_each_glyph_pixel(glyph, x0, y0, |x, y, value| {
            let alpha = (u32::from(a) * u32::from(value) + 127) / 255;
            layer.blend_rgba(x, y, r, g, b, alpha as u8);
        });
    }

    /// Calls `visit` with each covered pixel of a glyph, relative to (x0, y0).
    fn for_each_glyph_pixel(
        &mut self,
        glyph: &PlacedGlyph,
        x0: i64,
        y0: i64,
        mut visit: impl FnMut(i64, i64, u8),
    ) {
        let Some(image) = self.glyphs.get_image(&mut self.fonts, glyph.cache_key) else {
            return;
        };
        let left = i64::from(glyph.x + image.placement.left) - x0;
        let top = i64::from(glyph.y - image.placement.top) - y0;
        let (w, h) = (image.placement.width as i64, image.placement.height as i64);
        let channels = match image.content {
            cosmic_text::SwashContent::Mask => 1,
            cosmic_text::SwashContent::Color => 4,
            cosmic_text::SwashContent::SubpixelMask => return,
        };
        for row in 0..h {
            for column in 0..w {
                let index = ((row * w + column) as usize) * channels + (channels - 1);
                if let Some(&value) = image.data.get(index) {
                    if value > 0 {
                        visit(left + column, top + row, value);
                    }
                }
            }
        }
    }
}

impl Canvas {
    /// Source-over of `color` with the coverage of `mask`, shifted by
    /// (`dx`, `dy`).
    pub(crate) fn fill_mask(&mut self, mask: &Mask, dx: i64, dy: i64, color: Rgba) {
        let Rgba(r, g, b, a) = color;
        for y in 0..mask.height {
            for x in 0..mask.width {
                let coverage = mask.data[y * mask.width + x];
                if coverage == 0 {
                    continue;
                }
                let alpha = (u32::from(a) * u32::from(coverage) + 127) / 255;
                self.blend_rgba(x as i64 + dx, y as i64 + dy, r, g, b, alpha as u8);
            }
        }
    }

    /// Source-over of a whole layer at (`x0`, `y0`) with `opacity`.
    pub(crate) fn draw_layer(&mut self, layer: &Canvas, x0: i64, y0: i64, opacity: u8) {
        let width = layer.width() as usize;
        for (index, pixel) in layer.pixels().chunks_exact(4).enumerate() {
            if pixel[3] == 0 {
                continue;
            }
            let alpha = (u32::from(pixel[3]) * u32::from(opacity) + 127) / 255;
            let (x, y) = ((index % width) as i64, (index / width) as i64);
            self.blend_rgba(x0 + x, y0 + y, pixel[0], pixel[1], pixel[2], alpha as u8);
        }
    }
}

/// What a frame of a scene looks like: two instants with the same key draw
/// the same pixels, so a frame can be reused instead of drawn again.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameKey {
    caption: usize,
    state: FrameState,
}

impl Scene {
    /// The key of the frame at `at_us`; `None` when nothing is drawn.
    pub fn frame_key(&self, at_us: i64) -> Option<FrameKey> {
        let caption = self.index_at(at_us)?;
        let state = frame_state(&self.template.animation, &self.captions[caption], at_us)?;
        (state.opacity > 0).then_some(FrameKey { caption, state })
    }
}
