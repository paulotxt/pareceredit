//! Export presets (docs/ESPECIFICACAO.md section 9.7): the size of the
//! picture, its frame rate and how much it may weigh.

use ae_core::media::{MediaFlags, MediaInfo};
use ae_core::time::Rational;
use ae_frame::Aspect;
use ae_media::{plan_frame, Frame, TranscodePlan};
use serde::{Deserialize, Serialize};

/// Constant quality used unless another is chosen: about 9 Mbit/s at 1080p30
/// with the hardware encoders.
pub const DEFAULT_QUALITY: u8 = 20;

/// Highest frame rate that can be chosen.
pub const MAX_FRAME_RATE: i64 = 120;

/// The export presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ExportPreset {
    /// The size of the source, upright.
    #[default]
    #[serde(rename = "original")]
    Original,
    /// The shorter side at most 1080 pixels.
    #[serde(rename = "1080p")]
    Full1080,
    /// The shorter side at most 2160 pixels.
    #[serde(rename = "4k")]
    Uhd4k,
    /// 1080x1920 for short vertical video, the middle of the picture kept.
    #[serde(rename = "vertical")]
    Vertical,
    /// The shorter side at most 540 pixels, lower quality: to check an edit
    /// quickly.
    #[serde(rename = "quick_test")]
    QuickTest,
}

impl ExportPreset {
    pub const ALL: [Self; 5] = [
        Self::Original,
        Self::Full1080,
        Self::Uhd4k,
        Self::Vertical,
        Self::QuickTest,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Full1080 => "1080p",
            Self::Uhd4k => "4k",
            Self::Vertical => "vertical",
            Self::QuickTest => "quick_test",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|preset| preset.as_str() == text)
    }

    pub fn frame(self) -> Frame {
        match self {
            Self::Original => Frame::MaxHeight(u32::MAX),
            Self::Full1080 => Frame::MaxShortSide(1080),
            Self::Uhd4k => Frame::MaxShortSide(2160),
            Self::Vertical => Frame::Fill {
                width: 1080,
                height: 1920,
            },
            Self::QuickTest => Frame::MaxShortSide(540),
        }
    }

    /// The size of the output when the video is reframed to a window of
    /// `window` pixels (ADR 0020, items 6 and 10, and its note on item 10).
    ///
    /// Original keeps the window as it is. The other presets give their
    /// shorter side exactly, enlarging when the window is smaller, as the
    /// Vertical preset always did: platforms ask for exact sizes, and the
    /// format warning tells the user how much the picture is enlarged.
    /// The size comes from the proportions, not from the window, whose
    /// sides are rounded to even pixels (608×1080 is not quite 9:16).
    /// Vertical is always 1080×1920; the caller makes the window 9:16.
    pub fn reframed_size(self, aspect: Aspect, window: (u32, u32)) -> (u32, u32) {
        let short_side: u32 = match self {
            Self::Original => return (even(window.0), even(window.1)),
            Self::Vertical => return (1080, 1920),
            Self::Full1080 => 1080,
            Self::Uhd4k => 2160,
            Self::QuickTest => 540,
        };
        let (w, h) = aspect.ratio();
        let (w, h) = (u64::from(w), u64::from(h));
        let side = u64::from(short_side);
        let (out_w, out_h) = if w <= h {
            (side, side * h / w)
        } else {
            (side * w / h, side)
        };
        let fit = |v: u64| even(u32::try_from(v).unwrap_or(u32::MAX));
        (fit(out_w), fit(out_h))
    }

    /// Constant quality of the preset (lower is better).
    pub fn quality(self) -> u8 {
        match self {
            Self::QuickTest => 28,
            _ => DEFAULT_QUALITY,
        }
    }
}

/// The nearest even number, at least 2.
fn even(value: u32) -> u32 {
    (value.saturating_add(1) / 2 * 2).max(2)
}

/// How the picture is compressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "mode", content = "value")]
pub enum Quality {
    /// Constant quality, CQ or CRF (lower is better), from 0 to 51.
    Constant(u8),
    /// Average bitrate, in kbit/s.
    Bitrate(u32),
}

/// Everything about the export the user chooses, besides the destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ExportSettings {
    pub preset: ExportPreset,
    /// Frame rate of the output; `None` keeps the source's (made constant).
    #[serde(default)]
    pub frame_rate: Option<Rational>,
    /// `None` takes the preset's quality.
    #[serde(default)]
    pub quality: Option<Quality>,
}

impl ExportSettings {
    /// The picture this export produces from the source, or `None` when the
    /// source has no picture or the settings are out of range.
    pub fn plan(&self, info: &MediaInfo, flags: &MediaFlags) -> Option<TranscodePlan> {
        if let Some(rate) = self.frame_rate {
            if rate.num() <= 0 || rate.num() > MAX_FRAME_RATE * rate.den() {
                return None;
            }
        }
        plan_frame(info, flags, self.preset.frame(), self.frame_rate)
    }

    /// Constant quality for the encoder, and the fixed bitrate when one was
    /// chosen instead.
    pub fn encoder_quality(&self) -> (u8, Option<u32>) {
        match self.quality {
            Some(Quality::Constant(quality)) => (quality.min(51), None),
            Some(Quality::Bitrate(kbps)) => (self.preset.quality(), Some(kbps.clamp(100, 200_000))),
            None => (self.preset.quality(), None),
        }
    }
}

#[cfg(test)]
mod tests {
    use ae_core::media::VideoStream;

    use super::*;

    fn source(width: u32, height: u32) -> MediaInfo {
        MediaInfo {
            container: "mp4".into(),
            duration: ae_core::time::Micros::from_millis(1000),
            start_time: ae_core::time::Micros::ZERO,
            size_bytes: 1,
            video: Some(VideoStream {
                index: 0,
                codec: "h264".into(),
                width,
                height,
                pix_fmt: None,
                frame_rate: Rational::new(30, 1).ok(),
                avg_frame_rate: Rational::new(30, 1).ok(),
                color_transfer: None,
                color_primaries: None,
                color_space: None,
                color_range: None,
                rotation: 0,
                dolby_vision: false,
                duration: None,
            }),
            audio: Vec::new(),
        }
    }

    fn size(preset: ExportPreset, width: u32, height: u32) -> (u32, u32) {
        let settings = ExportSettings {
            preset,
            ..ExportSettings::default()
        };
        let plan = settings
            .plan(&source(width, height), &MediaFlags::default())
            .unwrap();
        (plan.width, plan.height)
    }

    #[test]
    fn reframed_sizes() {
        // 9:16, 1:1 and 4:5 windows of a 1920×1080 source.
        let (vertical, square, portrait) = ((608, 1080), (1080, 1080), (864, 1080));
        let size = |preset: ExportPreset, aspect, window| preset.reframed_size(aspect, window);
        assert_eq!(
            size(ExportPreset::Full1080, Aspect::Vertical, vertical),
            (1080, 1920)
        );
        assert_eq!(
            size(ExportPreset::Full1080, Aspect::Square, square),
            (1080, 1080)
        );
        assert_eq!(
            size(ExportPreset::Full1080, Aspect::Portrait, portrait),
            (1080, 1350)
        );
        assert_eq!(
            size(ExportPreset::Original, Aspect::Vertical, vertical),
            (608, 1080)
        );
        assert_eq!(
            size(ExportPreset::QuickTest, Aspect::Portrait, portrait),
            (540, 676)
        );
        assert_eq!(
            size(ExportPreset::Uhd4k, Aspect::Square, square),
            (2160, 2160)
        );
        assert_eq!(
            size(ExportPreset::Vertical, Aspect::Square, square),
            (1080, 1920)
        );
    }

    #[test]
    fn presets_size_landscape_and_portrait_sources() {
        assert_eq!(size(ExportPreset::Original, 3840, 2160), (3840, 2160));
        assert_eq!(size(ExportPreset::Full1080, 3840, 2160), (1920, 1080));
        assert_eq!(size(ExportPreset::Full1080, 2160, 3840), (1080, 1920));
        assert_eq!(size(ExportPreset::Full1080, 1280, 720), (1280, 720));
        assert_eq!(size(ExportPreset::Uhd4k, 3840, 2160), (3840, 2160));
        assert_eq!(size(ExportPreset::QuickTest, 1920, 1080), (960, 540));
        assert_eq!(size(ExportPreset::Vertical, 1920, 1080), (1080, 1920));
        assert_eq!(size(ExportPreset::Vertical, 640, 360), (1080, 1920));
    }

    #[test]
    fn vertical_keeps_the_middle_of_the_picture() {
        let plan = ExportSettings {
            preset: ExportPreset::Vertical,
            ..ExportSettings::default()
        }
        .plan(&source(1920, 1080), &MediaFlags::default())
        .unwrap();
        assert!(plan.filter.starts_with(
            "scale=1080:1920:force_original_aspect_ratio=increase:flags=bicubic,crop=1080:1920"
        ));
    }

    #[test]
    fn a_chosen_frame_rate_replaces_the_source_rate() {
        let rate = Rational::new(25, 1).unwrap();
        let settings = ExportSettings {
            frame_rate: Some(rate),
            ..ExportSettings::default()
        };
        let plan = settings
            .plan(&source(1280, 720), &MediaFlags::default())
            .unwrap();
        assert_eq!(plan.frame_rate, rate);
        assert!(plan.filter.contains("fps=25/1"));
        let too_fast = ExportSettings {
            frame_rate: Some(Rational::new(240, 1).unwrap()),
            ..ExportSettings::default()
        };
        assert!(too_fast
            .plan(&source(1280, 720), &MediaFlags::default())
            .is_none());
    }

    #[test]
    fn settings_are_stored_as_plain_json() {
        let settings = ExportSettings {
            preset: ExportPreset::Vertical,
            frame_rate: Some(Rational::new(30_000, 1001).unwrap()),
            quality: Some(Quality::Bitrate(8000)),
        };
        let json = serde_json::to_value(settings).unwrap();
        assert_eq!(json["preset"], "vertical");
        assert_eq!(
            json["quality"],
            serde_json::json!({"mode": "bitrate", "value": 8000})
        );
        let back: ExportSettings = serde_json::from_value(json).unwrap();
        assert_eq!(back, settings);
        assert_eq!(back.encoder_quality(), (20, Some(8000)));
        for preset in ExportPreset::ALL {
            assert_eq!(ExportPreset::parse(preset.as_str()), Some(preset));
        }
    }
}
