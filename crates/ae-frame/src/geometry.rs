//! Sizes and the reframing window (ADR 0020, item 6).

use serde::{Deserialize, Serialize};

/// A size in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

impl Size {
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }
}

/// The output proportions the reframing offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Aspect {
    #[serde(rename = "9:16")]
    Vertical,
    #[serde(rename = "1:1")]
    Square,
    #[serde(rename = "4:5")]
    Portrait,
}

impl Aspect {
    pub const ALL: [Self; 3] = [Self::Vertical, Self::Square, Self::Portrait];

    /// Width over height, as a fraction.
    pub const fn ratio(self) -> (u32, u32) {
        match self {
            Self::Vertical => (9, 16),
            Self::Square => (1, 1),
            Self::Portrait => (4, 5),
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Vertical => "9:16",
            Self::Square => "1:1",
            Self::Portrait => "4:5",
        }
    }
}

/// The largest window of `aspect` inside `source` (already rotated to how it
/// is shown), with even sides.
///
/// Each side is rounded to the nearest even number and never passes the
/// source: from 1920×1080, 9:16 gives 608×1080 (607.5 rounded), 1:1 gives
/// 1080×1080 and 4:5 gives 864×1080.
pub fn window_size(source: Size, aspect: Aspect) -> Size {
    let (num, den) = aspect.ratio();
    let (num, den) = (u64::from(num), u64::from(den));
    let (width, height) = (u64::from(source.width), u64::from(source.height));
    // Full height when the source is wider than the aspect, full width otherwise.
    let (w, h) = if width * den >= height * num {
        (even(height * num, den, width), even_side(height))
    } else {
        (even_side(width), even(width * den, num, height))
    };
    Size::new(w, h)
}

/// `value / divisor` rounded to the nearest even number, at most `limit`
/// rounded down to even, and at least 2.
fn even(value: u64, divisor: u64, limit: u64) -> u32 {
    // Nearest even: round value / (2 · divisor), then double.
    let halves = (value + divisor) / (2 * divisor);
    let rounded = (halves * 2).min(limit - limit % 2).max(2);
    u32::try_from(rounded).unwrap_or(u32::MAX - 1)
}

fn even_side(side: u64) -> u32 {
    u32::try_from((side - side % 2).max(2)).unwrap_or(u32::MAX - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_of_a_landscape_source() {
        let source = Size::new(1920, 1080);
        assert_eq!(window_size(source, Aspect::Vertical), Size::new(608, 1080));
        assert_eq!(window_size(source, Aspect::Square), Size::new(1080, 1080));
        assert_eq!(window_size(source, Aspect::Portrait), Size::new(864, 1080));
        assert_eq!(
            window_size(Size::new(3840, 2160), Aspect::Vertical),
            Size::new(1216, 2160)
        );
    }

    #[test]
    fn windows_of_a_portrait_source() {
        let source = Size::new(1080, 1920);
        assert_eq!(window_size(source, Aspect::Vertical), Size::new(1080, 1920));
        assert_eq!(window_size(source, Aspect::Square), Size::new(1080, 1080));
        assert_eq!(window_size(source, Aspect::Portrait), Size::new(1080, 1350));
    }

    #[test]
    fn odd_sources_give_even_windows_inside_them() {
        for (w, h) in [(1919, 1079), (641, 359), (3, 3), (1281, 721)] {
            for aspect in Aspect::ALL {
                let window = window_size(Size::new(w, h), aspect);
                assert_eq!(window.width % 2, 0, "{w}×{h} {aspect:?}");
                assert_eq!(window.height % 2, 0, "{w}×{h} {aspect:?}");
                assert!(
                    window.width <= w && window.height <= h,
                    "{w}×{h} {aspect:?}"
                );
            }
        }
    }
}
