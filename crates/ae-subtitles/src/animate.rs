//! What a block looks like at one instant: opacity, scale, offset and which
//! words or letters are already shown.
//!
//! Only additions, multiplications and divisions of `f32` are used: those are
//! exactly rounded by IEEE 754 on every target, so the native and WebAssembly
//! builds compute the same frame. Transcendental functions (`sin`, `powf`)
//! are not, and must not be used here.

use crate::caption::Caption;
use crate::template::{Animation, Effect};

/// How far the drawn block is from its resting state.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FrameState {
    /// 0 is invisible, 255 fully opaque.
    pub opacity: u8,
    /// Size multiplier of the whole block, around its centre.
    pub scale: f32,
    /// Vertical displacement as a fraction of the font size; positive is down.
    pub offset_y: f32,
    /// Visible characters of each word, in reading order. `usize::MAX`
    /// means the whole word.
    pub visible_chars: Vec<usize>,
    /// Index (reading order) of the word being spoken.
    pub active_word: Option<usize>,
    /// Size multiplier of each word, in reading order: 1 at rest, below or
    /// past it while the word pops in (`WordPop`).
    pub word_scales: Vec<f32>,
}

/// Starting size of a block that pops in.
const POP_FROM: f32 = 0.7;

fn ease_out_cubic(progress: f32) -> f32 {
    let rest = 1.0 - progress;
    1.0 - rest * rest * rest
}

/// Goes slightly past 1 before settling: the "pop".
fn ease_out_back(progress: f32) -> f32 {
    const C1: f32 = 1.701_58;
    const C3: f32 = C1 + 1.0;
    let rest = progress - 1.0;
    1.0 + C3 * rest * rest * rest + C1 * rest * rest
}

/// Fraction `0..=1` of `elapsed` over `length`; 1 when there is no length.
fn fraction(elapsed: i64, length: i64) -> f32 {
    if length <= 0 {
        return 1.0;
    }
    (elapsed.clamp(0, length) as f32) / (length as f32)
}

struct Applied {
    opacity: f32,
    scale: f32,
    offset_y: f32,
}

/// The visual effect of `effect` at `progress` (0 hidden, 1 at rest).
fn apply(effect: Effect, progress: f32, sign: f32) -> Applied {
    let rest = Applied {
        opacity: 1.0,
        scale: 1.0,
        offset_y: 0.0,
    };
    match effect {
        Effect::None | Effect::Typewriter | Effect::WordByWord | Effect::WordPop => rest,
        Effect::Fade => Applied {
            opacity: ease_out_cubic(progress),
            ..rest
        },
        Effect::Pop => Applied {
            opacity: ease_out_cubic(progress),
            scale: POP_FROM + (1.0 - POP_FROM) * ease_out_back(progress),
            ..rest
        },
        Effect::Slide => Applied {
            opacity: ease_out_cubic(progress),
            offset_y: sign * 0.6 * (1.0 - ease_out_cubic(progress)),
            ..rest
        },
    }
}

/// The state of `caption` at `at_us`, or `None` when it is not on screen.
pub(crate) fn frame_state(
    animation: &Animation,
    caption: &Caption,
    at_us: i64,
) -> Option<FrameState> {
    if !caption.shows_at(at_us) {
        return None;
    }
    let length = caption.end_us - caption.start_us;
    // Entry and exit share the block: neither takes more than half of it.
    let effect_length = (i64::from(animation.duration_ms) * 1000).min(length / 2);
    let entering = fraction(at_us - caption.start_us, effect_length);
    let leaving = fraction(caption.end_us - at_us, effect_length);

    let enter = apply(animation.enter, entering, 1.0);
    let exit = apply(animation.exit, leaving, 1.0);
    let opacity = enter.opacity * exit.opacity;

    let words: Vec<_> = caption.words().collect();
    let visible_chars = words
        .iter()
        .enumerate()
        .map(|(index, word)| match animation.enter {
            // The first word is there from the start of the block, so the
            // block never shows empty.
            Effect::WordByWord | Effect::WordPop if index > 0 && at_us < word.start_us => 0,
            Effect::Typewriter => {
                let letters = word.text.chars().count();
                let spoken = fraction(at_us - word.start_us, word.end_us - word.start_us);
                let shown = (spoken * letters as f32).ceil() as usize;
                if index == 0 { shown.max(1) } else { shown }.min(letters)
            }
            _ => usize::MAX,
        })
        .collect();
    let active_word = words
        .iter()
        .position(|word| word.start_us <= at_us && at_us < word.end_us);
    // Each word pops from its own start, for the length of the effect; the
    // first one from the start of the block, when it shows.
    let pop_length = i64::from(animation.duration_ms) * 1000;
    let word_scales = words
        .iter()
        .enumerate()
        .map(|(index, word)| match animation.enter {
            Effect::WordPop => {
                let from = if index == 0 {
                    caption.start_us.min(word.start_us)
                } else {
                    word.start_us
                };
                let progress = fraction(at_us - from, pop_length);
                POP_FROM + (1.0 - POP_FROM) * ease_out_back(progress)
            }
            _ => 1.0,
        })
        .collect();

    Some(FrameState {
        opacity: (opacity * 255.0 + 0.5) as u8,
        scale: enter.scale * exit.scale,
        offset_y: enter.offset_y + exit.offset_y,
        visible_chars,
        active_word,
        word_scales,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::caption::CaptionWord;

    fn caption() -> Caption {
        let word = |text: &str, start_us: i64, end_us: i64| CaptionWord {
            text: text.into(),
            start_us,
            end_us,
        };
        Caption {
            start_us: 1_000_000,
            end_us: 3_000_000,
            lines: vec![vec![
                word("olá", 1_000_000, 1_400_000),
                word("pessoal", 1_500_000, 2_400_000),
            ]],
            style: None,
        }
    }

    fn animation(enter: Effect, exit: Effect) -> Animation {
        Animation {
            enter,
            exit,
            duration_ms: 200,
        }
    }

    #[test]
    fn nothing_outside_the_block() {
        let fade = animation(Effect::Fade, Effect::Fade);
        assert!(frame_state(&fade, &caption(), 999_999).is_none());
        assert!(frame_state(&fade, &caption(), 3_000_000).is_none());
    }

    #[test]
    fn fade_goes_in_and_out() {
        let fade = animation(Effect::Fade, Effect::Fade);
        let at = |t| frame_state(&fade, &caption(), t).unwrap().opacity;
        assert_eq!(at(1_000_000), 0);
        assert!(at(1_100_000) > 0 && at(1_100_000) < 255);
        assert_eq!(at(1_200_000), 255);
        assert_eq!(at(2_500_000), 255);
        assert!(at(2_900_000) < 255);
    }

    #[test]
    fn pop_overshoots_and_settles() {
        let pop = animation(Effect::Pop, Effect::None);
        let scale = |t| frame_state(&pop, &caption(), t).unwrap().scale;
        assert!((scale(1_000_000) - POP_FROM).abs() < 1e-6);
        assert!((1_000_000..1_200_000)
            .step_by(10_000)
            .any(|t| scale(t) > 1.0));
        assert_eq!(scale(1_200_000), 1.0);
    }

    #[test]
    fn slide_starts_below_and_leaves_downwards() {
        let slide = animation(Effect::Slide, Effect::Slide);
        let offset = |t| frame_state(&slide, &caption(), t).unwrap().offset_y;
        assert!(offset(1_000_000) > 0.5);
        assert_eq!(offset(2_000_000), 0.0);
        assert!(offset(2_999_000) > 0.5);
    }

    #[test]
    fn words_appear_when_spoken() {
        let words = animation(Effect::WordByWord, Effect::None);
        let shown = |t| frame_state(&words, &caption(), t).unwrap().visible_chars;
        assert_eq!(shown(1_000_000), vec![usize::MAX, 0]);
        assert_eq!(shown(1_500_000), vec![usize::MAX, usize::MAX]);
    }

    #[test]
    fn each_word_pops_in_when_it_is_spoken() {
        let pop = animation(Effect::WordPop, Effect::None);
        let state = |t| frame_state(&pop, &caption(), t).unwrap();
        // The block is there at once, with its first word popping in.
        let start = state(1_000_000);
        assert_eq!(start.opacity, 255);
        assert_eq!(start.scale, 1.0);
        assert_eq!(start.visible_chars, vec![usize::MAX, 0]);
        assert!((start.word_scales[0] - POP_FROM).abs() < 1e-6);
        // The second word pops from its own start, past its size, then
        // settles; the first is at rest by then.
        let second = state(1_500_000);
        assert_eq!(second.visible_chars, vec![usize::MAX, usize::MAX]);
        assert_eq!(second.word_scales[0], 1.0);
        assert!((second.word_scales[1] - POP_FROM).abs() < 1e-6);
        assert!((1_500_000..1_700_000)
            .step_by(10_000)
            .any(|t| state(t).word_scales[1] > 1.0));
        assert_eq!(state(1_700_000).word_scales, vec![1.0, 1.0]);
        // Other effects leave every word at its size.
        let fade = animation(Effect::Fade, Effect::None);
        let rest = frame_state(&fade, &caption(), 1_000_000).unwrap();
        assert_eq!(rest.word_scales, vec![1.0, 1.0]);
    }

    #[test]
    fn typewriter_reveals_letters_as_the_word_is_spoken() {
        let typing = animation(Effect::Typewriter, Effect::None);
        let shown = |t| frame_state(&typing, &caption(), t).unwrap().visible_chars;
        assert_eq!(shown(1_000_000), vec![1, 0]);
        assert_eq!(shown(1_950_000), vec![3, 4]);
        assert_eq!(shown(2_500_000), vec![3, 7]);
    }

    #[test]
    fn the_active_word_follows_the_speech() {
        let none = animation(Effect::None, Effect::None);
        let active = |t| frame_state(&none, &caption(), t).unwrap().active_word;
        assert_eq!(active(1_100_000), Some(0));
        assert_eq!(active(1_450_000), None);
        assert_eq!(active(2_000_000), Some(1));
    }

    #[test]
    fn short_blocks_split_their_length_between_entry_and_exit() {
        let fade = animation(Effect::Fade, Effect::Fade);
        let mut short = caption();
        short.end_us = 1_100_000;
        let state = frame_state(&fade, &short, 1_050_000).unwrap();
        assert_eq!(state.opacity, 255);
    }
}
