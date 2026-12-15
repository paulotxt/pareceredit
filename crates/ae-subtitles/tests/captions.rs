//! Rendering whole subtitle blocks with the built-in templates.
//!
//! With `AE_SUBTITLES_DUMP=<folder>`, the frames are also written there as raw
//! RGBA (`<name>-<width>x<height>.rgba`) for a visual check.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use ae_subtitles::template::{Effect, HighlightKind};
use ae_subtitles::{
    builtin_fonts, builtin_templates, Canvas, Caption, CaptionWord, Engine, Template,
};

fn word(text: &str, start_ms: i64, end_ms: i64) -> CaptionWord {
    CaptionWord {
        text: text.into(),
        start_us: start_ms * 1000,
        end_us: end_ms * 1000,
    }
}

/// Two lines with accents, a cedilla and a hyphen: 1 s to 4 s.
fn two_lines() -> Caption {
    Caption {
        start_us: 1_000_000,
        end_us: 4_000_000,
        lines: vec![
            vec![
                word("Olá,", 1000, 1300),
                word("pessoal,", 1300, 1800),
                word("sejam", 1900, 2200),
                word("bem-vindos", 2200, 2800),
            ],
            vec![
                word("à", 2800, 2900),
                word("edição", 2900, 3300),
                word("de", 3300, 3400),
                word("vídeo!", 3400, 3900),
            ],
        ],
        style: None,
    }
}

/// One short line for the dynamic templates: 1 s to 2.2 s.
fn short_line() -> Caption {
    Caption {
        start_us: 1_000_000,
        end_us: 2_200_000,
        lines: vec![vec![
            word("Isso", 1000, 1300),
            word("muda", 1300, 1700),
            word("tudo", 1700, 2200),
        ]],
        style: None,
    }
}

fn caption_for(template: &Template) -> Caption {
    match template.segmentation {
        ae_subtitles::template::Segmentation::Dynamic { .. } => short_line(),
        _ => two_lines(),
    }
}

fn render(
    engine: &mut Engine,
    template: &Template,
    caption: &Caption,
    at_ms: i64,
    width: u32,
    height: u32,
) -> Canvas {
    let mut canvas = Canvas::new(width, height);
    engine.render_caption(template, caption, at_ms * 1000, &mut canvas);
    if let Some(folder) = std::env::var_os("AE_SUBTITLES_DUMP") {
        let name = format!("{}-{at_ms}-{width}x{height}.rgba", template.id);
        std::fs::write(std::path::Path::new(&folder).join(name), canvas.pixels()).unwrap();
    }
    canvas
}

fn drawn(canvas: &Canvas) -> usize {
    canvas.pixels().chunks_exact(4).filter(|p| p[3] > 0).count()
}

fn bounds(canvas: &Canvas) -> Option<(usize, usize, usize, usize)> {
    let width = canvas.width() as usize;
    let mut found: Option<(usize, usize, usize, usize)> = None;
    for (index, pixel) in canvas.pixels().chunks_exact(4).enumerate() {
        if pixel[3] > 0 {
            let (x, y) = (index % width, index / width);
            found = Some(match found {
                None => (x, y, x, y),
                Some((l, t, r, b)) => (l.min(x), t.min(y), r.max(x), b.max(y)),
            });
        }
    }
    found
}

#[test]
fn every_template_draws_inside_the_safe_area_in_both_orientations() {
    let mut engine = Engine::new(builtin_fonts());
    for template in builtin_templates() {
        let caption = caption_for(&template);
        for (width, height) in [(1920, 1080), (1080, 1920)] {
            let canvas = render(&mut engine, &template, &caption, 2000, width, height);
            let (left, top, right, bottom) = bounds(&canvas)
                .unwrap_or_else(|| panic!("{} drew nothing at {width}x{height}", template.id));
            let (w, h) = (width as f32, height as f32);
            // The text sits in the safe area; outlines, shadows and boxes may
            // reach a little past it.
            let slack = 0.02;
            assert!(
                left as f32 >= w * (0.05 - slack),
                "{} left {left}",
                template.id
            );
            assert!(
                right as f32 <= w * (0.95 + slack),
                "{} right {right}",
                template.id
            );
            assert!(
                top as f32 >= h * (0.05 - slack),
                "{} top {top}",
                template.id
            );
            assert!(
                bottom as f32 <= h * (0.95 + slack),
                "{} bottom {bottom}",
                template.id
            );
        }
    }
}

#[test]
fn rendering_is_deterministic() {
    let mut engine = Engine::new(builtin_fonts());
    for template in builtin_templates() {
        let caption = caption_for(&template);
        let first = render(&mut engine, &template, &caption, 1100, 1280, 720);
        let again = render(&mut engine, &template, &caption, 1100, 1280, 720);
        assert_eq!(first, again, "{}", template.id);
    }
}

#[test]
fn nothing_is_drawn_outside_the_block_times() {
    let mut engine = Engine::new(builtin_fonts());
    for template in builtin_templates() {
        let caption = caption_for(&template);
        for at_ms in [999, i64::from(caption.end_us as i32 / 1000)] {
            let canvas = render(&mut engine, &template, &caption, at_ms, 640, 360);
            assert_eq!(drawn(&canvas), 0, "{} at {at_ms} ms", template.id);
        }
    }
}

#[test]
fn fading_blocks_are_fainter_during_the_entry() {
    let mut engine = Engine::new(builtin_fonts());
    let template = ae_subtitles::builtin_template("minimalista").unwrap();
    assert_eq!(template.animation.enter, Effect::Fade);
    let caption = two_lines();
    let alpha = |canvas: &Canvas| {
        canvas
            .pixels()
            .chunks_exact(4)
            .map(|p| u64::from(p[3]))
            .sum::<u64>()
    };
    let early = render(&mut engine, &template, &caption, 1010, 1280, 720);
    let settled = render(&mut engine, &template, &caption, 2000, 1280, 720);
    assert!(alpha(&early) * 2 < alpha(&settled));
}

#[test]
fn the_spoken_word_is_highlighted() {
    let mut engine = Engine::new(builtin_fonts());
    let accent = |p: &[u8]| p == [0xAD, 0xAD, 0xFB, 255];
    let count = |canvas: &Canvas| {
        canvas
            .pixels()
            .chunks_exact(4)
            .filter(|p| accent(p))
            .count()
    };

    let podcast = ae_subtitles::builtin_template("podcast").unwrap();
    assert_eq!(podcast.style.highlight.unwrap().kind, HighlightKind::Color);
    // 1.85 s falls between two words: nothing is highlighted.
    assert_eq!(
        count(&render(
            &mut engine,
            &podcast,
            &two_lines(),
            1850,
            1280,
            720
        )),
        0
    );
    assert!(
        count(&render(
            &mut engine,
            &podcast,
            &two_lines(),
            2500,
            1280,
            720
        )) > 300
    );

    let highlight = ae_subtitles::builtin_template("highlight").unwrap();
    assert_eq!(
        highlight.style.highlight.unwrap().kind,
        HighlightKind::Background
    );
    let pill = count(&render(
        &mut engine,
        &highlight,
        &short_line(),
        1500,
        1280,
        720,
    ));
    assert!(pill > 2000, "only {pill} pixels of the pill");
}

#[test]
fn word_by_word_shows_the_words_as_they_are_spoken() {
    let mut engine = Engine::new(builtin_fonts());
    let template = ae_subtitles::builtin_template("highlight").unwrap();
    assert_eq!(template.animation.enter, Effect::WordByWord);
    let first = drawn(&render(
        &mut engine,
        &template,
        &short_line(),
        1100,
        1280,
        720,
    ));
    let all = drawn(&render(
        &mut engine,
        &template,
        &short_line(),
        2100,
        1280,
        720,
    ));
    assert!(first > 0 && first * 2 < all, "{first} then {all}");
}

#[test]
fn kinetic_pops_each_word_in_as_it_is_spoken() {
    let mut engine = Engine::new(builtin_fonts());
    let template = ae_subtitles::builtin_template("kinetic").unwrap();
    assert_eq!(template.animation.enter, Effect::WordPop);
    let at =
        |engine: &mut Engine, ms| drawn(&render(engine, &template, &short_line(), ms, 1280, 720));
    // "muda" starts at 1300 ms: small when it starts, at its size once the
    // pop is over (160 ms), and nothing of it before.
    let before = at(&mut engine, 1299);
    let starting = at(&mut engine, 1300);
    let settled = at(&mut engine, 1500);
    assert!(before < starting, "{before} then {starting}");
    assert!(starting < settled, "{starting} then {settled}");
    // A pop on the way out is refused: it is an entry effect only.
    let mut leaving = template.clone();
    leaving.animation.exit = Effect::WordPop;
    assert!(leaving.validate().is_err());
}

#[test]
fn the_new_templates_draw_their_fonts_and_styles() {
    let mut engine = Engine::new(builtin_fonts());
    for id in ["documentario", "kinetic", "dinamico"] {
        let template = ae_subtitles::builtin_template(id).unwrap();
        let pixels = drawn(&render(
            &mut engine,
            &template,
            &short_line(),
            2000,
            1280,
            720,
        ));
        assert!(pixels > 1000, "{id}: {pixels} pixels");
    }
    let dinamico = ae_subtitles::builtin_template("dinamico").unwrap();
    assert_eq!(
        dinamico.style.highlight.unwrap().kind,
        HighlightKind::Background
    );
    assert_eq!(dinamico.animation.enter, Effect::Slide);
}

#[test]
fn a_block_style_replaces_the_template_style() {
    let mut engine = Engine::new(builtin_fonts());
    let template = ae_subtitles::builtin_template("minimalista").unwrap();
    let mut caption = two_lines();
    let mut style = template.style.clone();
    style.color = ae_subtitles::Rgba(255, 0, 0, 255);
    style.shadow = None;
    caption.style = Some(style);
    let canvas = render(&mut engine, &template, &caption, 2000, 1280, 720);
    let red = canvas
        .pixels()
        .chunks_exact(4)
        .filter(|p| *p == [255, 0, 0, 255])
        .count();
    assert!(red > 1000);
}
