//! What is known about an imported media file (docs/ESPECIFICACAO.md section 4).

use serde::{Deserialize, Serialize};

use crate::time::{Micros, Rational};

/// Streams and container facts reported by ffprobe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaInfo {
    /// ffprobe's `format_name`, for example `mov,mp4,m4a,3gp,3g2,mj2`.
    pub container: String,
    pub duration: Micros,
    /// Presentation time of the first sample; not always zero.
    pub start_time: Micros,
    pub size_bytes: u64,
    pub video: Option<VideoStream>,
    pub audio: Vec<AudioStream>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VideoStream {
    /// Stream index inside the container.
    pub index: u32,
    pub codec: String,
    /// Coded size, before the rotation is applied.
    pub width: u32,
    pub height: u32,
    pub pix_fmt: Option<String>,
    /// Lowest frame rate that represents every timestamp (`r_frame_rate`).
    pub frame_rate: Option<Rational>,
    /// Frames divided by duration (`avg_frame_rate`).
    pub avg_frame_rate: Option<Rational>,
    pub color_transfer: Option<String>,
    pub color_primaries: Option<String>,
    /// The YUV matrix (`color_space`, as FFprobe names it), when tagged.
    #[serde(default)]
    pub color_space: Option<String>,
    /// `tv` (limited) or `pc` (full), when tagged.
    #[serde(default)]
    pub color_range: Option<String>,
    /// Clockwise rotation needed to display the picture upright: 0, 90, 180 or 270.
    pub rotation: u16,
    pub dolby_vision: bool,
    /// Length of the video stream alone, when the container records it. The
    /// container duration is that of its longest stream, often the audio.
    #[serde(default)]
    pub duration: Option<Micros>,
}

impl VideoStream {
    /// Size of the picture as displayed, with the rotation applied.
    pub fn display_size(&self) -> (u32, u32) {
        if self.rotation % 180 == 90 {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioStream {
    /// Stream index inside the container.
    pub index: u32,
    pub codec: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub language: Option<String>,
}

/// Kind of high dynamic range signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hdr {
    Hlg,
    Pq,
    DolbyVision,
}

/// Properties that change how a media file must be handled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MediaFlags {
    /// Variable frame rate: the proxy is made constant, cuts stay in source time.
    pub vfr: bool,
    /// Needs tone mapping to be shown on an SDR screen.
    pub hdr: Option<Hdr>,
    pub rotation: u16,
    /// More than one audio track: the user may have to pick the voice track.
    pub multi_audio: bool,
    /// Audio tracks do not all share one sample rate.
    pub mixed_sample_rates: bool,
    /// Stored in a OneDrive folder.
    pub in_onedrive: bool,
    /// Placeholder whose content is only in the cloud: reading it downloads it.
    pub cloud_only: bool,
}

/// Relative difference between the two frame rates above which a file is
/// treated as variable frame rate. Constant-rate files differ by rounding
/// only (for example 30000/1001 against 2997/100).
const VFR_TOLERANCE_PERCENT: i128 = 1;

impl MediaInfo {
    /// Flags that can be derived from the streams alone. The storage flags
    /// (`in_onedrive`, `cloud_only`) depend on the file system and are left unset.
    pub fn stream_flags(&self) -> MediaFlags {
        let video = self.video.as_ref();
        let hdr = video.and_then(|video| {
            if video.dolby_vision {
                Some(Hdr::DolbyVision)
            } else {
                match video.color_transfer.as_deref() {
                    Some("arib-std-b67") => Some(Hdr::Hlg),
                    Some("smpte2084") => Some(Hdr::Pq),
                    _ => None,
                }
            }
        });
        let vfr = video
            .and_then(|video| Some((video.frame_rate?, video.avg_frame_rate?)))
            .is_some_and(|(nominal, average)| rates_differ(nominal, average));
        let first_rate = self.audio.first().map(|audio| audio.sample_rate);
        MediaFlags {
            vfr,
            hdr,
            rotation: video.map_or(0, |video| video.rotation),
            multi_audio: self.audio.len() > 1,
            mixed_sample_rates: self
                .audio
                .iter()
                .any(|audio| Some(audio.sample_rate) != first_rate),
            in_onedrive: false,
            cloud_only: false,
        }
    }
}

fn rates_differ(a: Rational, b: Rational) -> bool {
    // a/b compared by cross-multiplication, without floating point.
    let left = i128::from(a.num()) * i128::from(b.den());
    let right = i128::from(b.num()) * i128::from(a.den());
    (left - right).abs() * 100 > left.abs().max(right.abs()) * VFR_TOLERANCE_PERCENT
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rational(num: i64, den: i64) -> Option<Rational> {
        Some(Rational::new(num, den).unwrap())
    }

    fn video() -> VideoStream {
        VideoStream {
            index: 0,
            codec: "h264".into(),
            width: 1920,
            height: 1080,
            pix_fmt: Some("yuv420p".into()),
            frame_rate: rational(30, 1),
            avg_frame_rate: rational(30, 1),
            color_transfer: Some("bt709".into()),
            color_primaries: Some("bt709".into()),
            color_space: None,
            color_range: None,
            rotation: 0,
            dolby_vision: false,
            duration: None,
        }
    }

    fn audio(sample_rate: u32) -> AudioStream {
        AudioStream {
            index: 1,
            codec: "aac".into(),
            sample_rate,
            channels: 2,
            language: None,
        }
    }

    fn info(video: VideoStream, audio: Vec<AudioStream>) -> MediaInfo {
        MediaInfo {
            container: "mov,mp4".into(),
            duration: Micros::from_secs(10),
            start_time: Micros::ZERO,
            size_bytes: 1,
            video: Some(video),
            audio,
        }
    }

    #[test]
    fn plain_file_has_no_flags() {
        assert_eq!(
            info(video(), vec![audio(48_000)]).stream_flags(),
            MediaFlags::default()
        );
    }

    #[test]
    fn detects_variable_frame_rate_but_tolerates_rounding() {
        let vfr = VideoStream {
            avg_frame_rate: rational(10_640, 443),
            ..video()
        };
        assert!(info(vfr, vec![]).stream_flags().vfr);
        let ntsc = VideoStream {
            frame_rate: rational(30_000, 1_001),
            avg_frame_rate: rational(2_997, 100),
            ..video()
        };
        assert!(!info(ntsc, vec![]).stream_flags().vfr);
        let unknown = VideoStream {
            avg_frame_rate: None,
            ..video()
        };
        assert!(!info(unknown, vec![]).stream_flags().vfr);
    }

    #[test]
    fn detects_hdr_kinds() {
        let with = |transfer: &str, dolby_vision| VideoStream {
            color_transfer: Some(transfer.into()),
            dolby_vision,
            duration: None,
            ..video()
        };
        let hdr = |video| info(video, vec![]).stream_flags().hdr;
        assert_eq!(hdr(with("arib-std-b67", false)), Some(Hdr::Hlg));
        assert_eq!(hdr(with("smpte2084", false)), Some(Hdr::Pq));
        assert_eq!(hdr(with("arib-std-b67", true)), Some(Hdr::DolbyVision));
        assert_eq!(hdr(with("bt709", false)), None);
    }

    #[test]
    fn detects_rotation_and_audio_layout() {
        let rotated = VideoStream {
            rotation: 90,
            ..video()
        };
        assert_eq!(rotated.display_size(), (1080, 1920));
        let flags = info(rotated, vec![audio(48_000), audio(44_100)]).stream_flags();
        assert_eq!(flags.rotation, 90);
        assert!(flags.multi_audio);
        assert!(flags.mixed_sample_rates);
        let same = info(video(), vec![audio(48_000), audio(48_000)]).stream_flags();
        assert!(same.multi_audio && !same.mixed_sample_rates);
    }
}
