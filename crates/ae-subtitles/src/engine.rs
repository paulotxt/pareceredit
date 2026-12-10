use cosmic_text::{
    fontdb, Align, Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache, Wrap,
};

/// Line height as a multiple of the font size.
const LINE_HEIGHT: f32 = 1.25;

/// Straight (not premultiplied) RGBA colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

/// One subtitle block as it appears on screen at one instant.
#[derive(Debug, Clone, PartialEq)]
pub struct Block<'a> {
    pub words: &'a [&'a str],
    /// Word being spoken, drawn with `active_color`.
    pub active_word: Option<usize>,
    pub font_family: &'a str,
    /// Font size in pixels.
    pub font_size: f32,
    pub color: Rgba,
    pub active_color: Rgba,
    /// Left edge of the text box, in canvas pixels.
    pub left: f32,
    /// Bottom edge of the text box: the last line sits just above it.
    pub bottom: f32,
    /// Width of the text box. Lines wrap at it and are centred in it.
    pub width: f32,
}

/// An RGBA image with straight alpha, rows from top to bottom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Canvas {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl Canvas {
    /// A fully transparent canvas.
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; width as usize * height as usize * 4],
        }
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Makes every pixel transparent again.
    pub fn clear(&mut self) {
        self.pixels.fill(0);
    }

    /// Source-over blend of a straight-alpha colour onto one pixel.
    fn blend(&mut self, x: i32, y: i32, color: Color) {
        self.blend_rgba(
            i64::from(x),
            i64::from(y),
            color.r(),
            color.g(),
            color.b(),
            color.a(),
        );
    }

    /// Source-over blend of a straight-alpha colour onto one pixel; pixels
    /// outside the canvas are ignored.
    pub(crate) fn blend_rgba(&mut self, x: i64, y: i64, r: u8, g: u8, b: u8, a: u8) {
        if x < 0 || y < 0 || x >= i64::from(self.width) || y >= i64::from(self.height) {
            return;
        }
        let source_alpha = u32::from(a);
        if source_alpha == 0 {
            return;
        }
        let index = (y as usize * self.width as usize + x as usize) * 4;
        let pixel = &mut self.pixels[index..index + 4];
        let target_alpha = u32::from(pixel[3]);
        // Integer arithmetic only: native and wasm must give the same bytes.
        let kept = target_alpha * (255 - source_alpha) / 255;
        let out_alpha = source_alpha + kept;
        let source = [r, g, b];
        for channel in 0..3 {
            let mixed =
                u32::from(source[channel]) * source_alpha + u32::from(pixel[channel]) * kept;
            pixel[channel] = (mixed / out_alpha) as u8;
        }
        pixel[3] = out_alpha as u8;
    }
}

/// Lays out and rasterizes subtitle blocks. Owns the fonts and a glyph cache,
/// so keep one engine alive while rendering consecutive frames.
pub struct Engine {
    pub(crate) fonts: FontSystem,
    pub(crate) glyphs: SwashCache,
}

impl Engine {
    /// Creates an engine that knows only the given font files (TTF or OTF
    /// bytes). System fonts are never used, so every machine and both targets
    /// render with exactly the same fonts.
    pub fn new(font_files: impl IntoIterator<Item = Vec<u8>>) -> Self {
        let mut database = fontdb::Database::new();
        for font in font_files {
            database.load_font_data(font);
        }
        Self {
            fonts: FontSystem::new_with_locale_and_db("pt-BR".to_owned(), database),
            glyphs: SwashCache::new(),
        }
    }

    /// Draws `block` over what is already on `canvas`.
    pub fn render(&mut self, block: &Block<'_>, canvas: &mut Canvas) {
        let metrics = Metrics::new(block.font_size, block.font_size * LINE_HEIGHT);
        let mut buffer = Buffer::new(&mut self.fonts, metrics);
        buffer.set_wrap(&mut self.fonts, Wrap::Word);
        buffer.set_size(&mut self.fonts, Some(block.width), None);

        let color = |Rgba(r, g, b, a)| Color::rgba(r, g, b, a);
        let base = Attrs::new()
            .family(Family::Name(block.font_family))
            .color(color(block.color));
        let active = base.clone().color(color(block.active_color));
        let last = block.words.len().saturating_sub(1);
        let spans = block.words.iter().enumerate().flat_map(|(index, word)| {
            let attrs = if block.active_word == Some(index) {
                active.clone()
            } else {
                base.clone()
            };
            let space = (index < last).then(|| (" ", base.clone()));
            std::iter::once((*word, attrs)).chain(space)
        });
        buffer.set_rich_text(
            &mut self.fonts,
            spans,
            &base,
            Shaping::Advanced,
            Some(Align::Center),
        );
        buffer.shape_until_scroll(&mut self.fonts, false);

        let text_height = buffer
            .layout_runs()
            .map(|run| run.line_top + run.line_height)
            .fold(0.0, f32::max);
        // Whole pixels keep glyph positions identical between frames.
        let origin_x = block.left.round() as i32;
        let origin_y = (block.bottom - text_height).round() as i32;

        buffer.draw(
            &mut self.fonts,
            &mut self.glyphs,
            color(block.color),
            |x, y, width, height, pixel| {
                for row in 0..height as i32 {
                    for column in 0..width as i32 {
                        canvas.blend(origin_x + x + column, origin_y + y + row, pixel);
                    }
                }
            },
        );
    }
}
