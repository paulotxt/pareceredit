//! Native rendering of the demo block.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use ae_subtitles::{demo, Canvas, Engine};

const FONT: &[u8] = include_bytes!("../../../assets/fonts/Poppins-Bold.ttf");

fn render(width: u32, height: u32, active_word: Option<usize>) -> Canvas {
    let mut engine = Engine::new([FONT.to_vec()]);
    let mut canvas = Canvas::new(width, height);
    engine.render(&demo::block(&canvas, active_word), &mut canvas);
    canvas
}

fn count(canvas: &Canvas, matches: impl Fn(&[u8]) -> bool) -> usize {
    canvas
        .pixels()
        .chunks_exact(4)
        .filter(|pixel| matches(pixel))
        .count()
}

#[test]
fn draws_text_inside_the_text_box() {
    let canvas = render(1920, 1080, None);
    let opaque = count(&canvas, |pixel| pixel[3] == 255);
    assert!(opaque > 20_000, "only {opaque} opaque pixels");

    let width = canvas.width() as usize;
    for (index, pixel) in canvas.pixels().chunks_exact(4).enumerate() {
        if pixel[3] > 0 {
            let (x, y) = (index % width, index / width);
            assert!(
                (192..1728).contains(&x),
                "pixel at x={x} is outside the text box"
            );
            assert!(
                (700..951).contains(&y),
                "pixel at y={y} is outside the text box"
            );
        }
    }
}

#[test]
fn highlights_only_the_active_word() {
    let is_accent = |pixel: &[u8]| pixel == [0xAD, 0xAD, 0xFB, 255];
    assert_eq!(count(&render(1920, 1080, None), is_accent), 0);
    let highlighted = count(&render(1920, 1080, Some(3)), is_accent);
    assert!(highlighted > 2_000, "only {highlighted} highlighted pixels");
}

#[test]
fn rendering_is_deterministic_and_reuses_the_engine() {
    let mut engine = Engine::new([FONT.to_vec()]);
    let mut canvas = Canvas::new(1280, 720);
    engine.render(&demo::block(&canvas, Some(1)), &mut canvas);
    let first = canvas.clone();
    canvas.clear();
    engine.render(&demo::block(&canvas, Some(1)), &mut canvas);
    assert_eq!(first, canvas);
    assert_eq!(first, render(1280, 720, Some(1)));
}

#[test]
fn unknown_font_family_still_renders_with_a_loaded_font() {
    let mut engine = Engine::new([FONT.to_vec()]);
    let mut canvas = Canvas::new(640, 360);
    let mut block = demo::block(&canvas, None);
    block.font_family = "A Font That Is Not Loaded";
    engine.render(&block, &mut canvas);
    assert!(count(&canvas, |pixel| pixel[3] > 0) > 1_000);
}
