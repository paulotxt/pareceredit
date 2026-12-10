//! Subtitle files: SRT, WebVTT and ASS, in output time, with the same lines
//! as the burnt-in subtitles (the template's upper case included).

use std::fmt::Write;

use crate::caption::{Caption, Scene};
use crate::template::{Align, Style};
use crate::Rgba;

/// The lines of `caption` as they are shown with `style`.
pub fn shown_lines(caption: &Caption, style: &Style) -> Vec<String> {
    caption
        .lines
        .iter()
        .map(|line| {
            let words: Vec<String> = line
                .iter()
                .map(|word| {
                    if style.uppercase {
                        word.text.to_uppercase()
                    } else {
                        word.text.clone()
                    }
                })
                .collect();
            words.join(" ")
        })
        .filter(|line| !line.trim().is_empty())
        .collect()
}

/// The blocks to write, with times rounded to `unit_us`. Rounding never
/// makes a block empty nor makes two blocks overlap: a start is rounded
/// up to the end of the block before when needed.
fn timed(scene: &Scene, unit_us: i64) -> Vec<(i64, i64, Vec<String>)> {
    let round = |time: i64| (time.max(0) + unit_us / 2) / unit_us * unit_us;
    let mut previous_end = 0;
    let mut blocks = Vec::new();
    for caption in &scene.captions {
        let style = caption.style.as_ref().unwrap_or(&scene.template.style);
        let lines = shown_lines(caption, style);
        if lines.is_empty() {
            continue;
        }
        let start = round(caption.start_us).max(previous_end);
        let end = round(caption.end_us).max(start + unit_us);
        previous_end = end;
        blocks.push((start, end, lines));
    }
    blocks
}

fn clock(time_us: i64, fraction_sep: char, fraction_digits: u32) -> String {
    let unit = 10_i64.pow(6 - fraction_digits);
    let total = time_us / unit;
    let per_second = 10_i64.pow(fraction_digits);
    let fraction = total % per_second;
    let seconds = total / per_second;
    format!(
        "{:02}:{:02}:{:02}{fraction_sep}{:0width$}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60,
        fraction,
        width = fraction_digits as usize
    )
}

/// ASS time: hours without padding, centiseconds.
fn ass_clock(time_us: i64) -> String {
    let centis = time_us / 10_000;
    let seconds = centis / 100;
    format!(
        "{}:{:02}:{:02}.{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60,
        centis % 100
    )
}

/// SubRip: numbered blocks, times in milliseconds.
pub fn to_srt(scene: &Scene) -> String {
    let mut out = String::new();
    for (index, (start, end, lines)) in timed(scene, 1000).into_iter().enumerate() {
        let _ = write!(
            out,
            "{}\r\n{} --> {}\r\n{}\r\n\r\n",
            index + 1,
            clock(start, ',', 3),
            clock(end, ',', 3),
            lines.join("\r\n")
        );
    }
    out
}

/// WebVTT, times in milliseconds. `<`, `>` and `&` are escaped.
pub fn to_vtt(scene: &Scene) -> String {
    let mut out = String::from("WEBVTT\n\n");
    for (start, end, lines) in timed(scene, 1000) {
        let text: Vec<String> = lines
            .iter()
            .map(|line| {
                line.replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;")
            })
            .collect();
        let _ = write!(
            out,
            "{} --> {}\n{}\n\n",
            clock(start, '.', 3),
            clock(end, '.', 3),
            text.join("\n")
        );
    }
    out
}

/// An ASS colour: `&HAABBGGRR`, where 00 is opaque.
fn ass_colour(colour: Rgba) -> String {
    let Rgba(red, green, blue, alpha) = colour;
    format!("&H{:02X}{blue:02X}{green:02X}{red:02X}", 255 - alpha)
}

fn ass_text(line: &str) -> String {
    // Braces open override blocks and a backslash starts a command: keep
    // them out of the text.
    line.replace('\\', "\u{2216}")
        .replace('{', "(")
        .replace('}', ")")
}

/// Advanced SubStation Alpha with one style from the template: font, size,
/// colours, outline, shadow or box, alignment and margin. Animations and
/// the spoken-word highlight are not carried; times have centiseconds.
pub fn to_ass(scene: &Scene, width: u32, height: u32) -> String {
    let style = &scene.template.style;
    let size = style.font_size * height as f32;
    let pixels = |fraction: f32| fraction * size;
    let outline = style.outline.map_or(0.0, |outline| pixels(outline.width));
    let shadow = style.shadow.map_or(0.0, |shadow| {
        pixels(shadow.offset_x.abs().max(shadow.offset_y.abs()))
    });
    // With a box, ASS draws an opaque box of the outline colour (style 3).
    let (border_style, outline_colour, outline_size) = match (&style.background, &style.outline) {
        (Some(background), _) => (3, background.color, pixels(background.padding)),
        (None, Some(line)) => (1, line.color, outline),
        (None, None) => (1, Rgba(0, 0, 0, 255), 0.0),
    };
    let back = style.shadow.map_or(Rgba(0, 0, 0, 0), |shadow| shadow.color);
    let alignment = match style.position.align {
        Align::Left => 1,
        Align::Center => 2,
        Align::Right => 3,
    };
    let margin_v = ((1.0 - style.position.bottom).max(0.05) * height as f32).round() as u32;
    let margin_h = (0.05 * width as f32).round() as u32;
    let bold = if style.font_weight >= 600 { -1 } else { 0 };

    let mut out = String::new();
    let _ = write!(
        out,
        "[Script Info]\nScriptType: v4.00+\nPlayResX: {width}\nPlayResY: {height}\nWrapStyle: 2\nScaledBorderAndShadow: yes\n\n"
    );
    out.push_str("[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n");
    let _ = write!(
        out,
        "Style: Default,{},{:.0},{},{},{},{},{bold},0,0,0,100,100,0,0,{border_style},{:.1},{:.1},{alignment},{margin_h},{margin_h},{margin_v},1\n\n",
        style.font_family.replace(',', " "),
        size,
        ass_colour(style.color),
        ass_colour(style.color),
        ass_colour(outline_colour),
        ass_colour(back),
        outline_size.max(outline),
        shadow,
    );
    out.push_str("[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n");
    for (start, end, lines) in timed(scene, 10_000) {
        let text: Vec<String> = lines.iter().map(|line| ass_text(line)).collect();
        let _ = writeln!(
            out,
            "Dialogue: 0,{},{},Default,,0,0,0,,{}",
            ass_clock(start),
            ass_clock(end),
            text.join("\\N")
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{builtin_template, CaptionWord};

    fn scene() -> Scene {
        let word = |text: &str, start: i64, end: i64| CaptionWord {
            text: text.into(),
            start_us: start,
            end_us: end,
        };
        Scene {
            template: builtin_template("social-media").unwrap_or_else(|| unreachable!()),
            captions: vec![
                Caption {
                    start_us: 1_234_567,
                    end_us: 2_000_004,
                    lines: vec![
                        vec![word("olá", 1_234_567, 1_500_000)],
                        vec![word("<mundo>", 1_500_000, 2_000_004)],
                    ],
                    style: None,
                },
                Caption {
                    start_us: 3_661_005_000,
                    end_us: 3_662_000_000,
                    lines: vec![vec![word("{fim}", 3_661_005_000, 3_662_000_000)]],
                    style: None,
                },
            ],
        }
    }

    #[test]
    fn srt_and_vtt_carry_the_shown_lines_in_milliseconds() {
        assert_eq!(
            to_srt(&scene()),
            "1\r\n00:00:01,235 --> 00:00:02,000\r\nOLÁ\r\n<MUNDO>\r\n\r\n2\r\n01:01:01,005 --> 01:01:02,000\r\n{FIM}\r\n\r\n"
        );
        assert_eq!(
            to_vtt(&scene()),
            "WEBVTT\n\n00:00:01.235 --> 00:00:02.000\nOLÁ\n&lt;MUNDO&gt;\n\n01:01:01.005 --> 01:01:02.000\n{FIM}\n\n"
        );
    }

    #[test]
    fn ass_has_one_style_and_centiseconds() {
        let ass = to_ass(&scene(), 1080, 1920);
        assert!(ass.contains("PlayResX: 1080\nPlayResY: 1920"));
        assert!(ass.contains("Style: Default,Poppins,134,&H00FFFFFF,"));
        assert!(ass.contains("Dialogue: 0,0:00:01.23,0:00:02.00,Default,,0,0,0,,OLÁ\\N<MUNDO>"));
        assert!(ass.contains("Dialogue: 0,1:01:01.01,1:01:02.00,Default,,0,0,0,,(FIM)"));
    }

    #[test]
    fn rounding_never_overlaps_nor_empties_a_block() {
        let mut close = scene();
        close.captions[1].start_us = 2_000_001;
        close.captions[1].end_us = 2_000_002;
        let srt = to_srt(&close);
        assert!(srt.contains("00:00:02,000 --> 00:00:02,001"), "{srt}");
    }
}
