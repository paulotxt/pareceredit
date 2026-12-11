//! H.264 encoders that can be distributed with a commercial product
//! (docs/ESPECIFICACAO.md section 9.7). libx264 is GPL and is not here.

use std::path::Path;

use ae_tasks::CancelToken;

use crate::ffmpeg::RunningFfmpeg;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum H264Encoder {
    Nvenc,
    Qsv,
    Amf,
    MediaFoundation,
    OpenH264,
}

impl H264Encoder {
    /// Hardware first, then the system encoder, then the software fallback.
    pub const PREFERENCE: [Self; 5] = [
        Self::Nvenc,
        Self::Qsv,
        Self::Amf,
        Self::MediaFoundation,
        Self::OpenH264,
    ];

    pub fn ffmpeg_name(self) -> &'static str {
        match self {
            Self::Nvenc => "h264_nvenc",
            Self::Qsv => "h264_qsv",
            Self::Amf => "h264_amf",
            Self::MediaFoundation => "h264_mf",
            Self::OpenH264 => "libopenh264",
        }
    }

    /// Encodes on a GPU. Media Foundation may or may not, depending on drivers.
    pub fn is_hardware(self) -> bool {
        matches!(self, Self::Nvenc | Self::Qsv | Self::Amf)
    }

    /// Rate control arguments: constant quality `quality` (like x264's CRF,
    /// lower is better), or `bitrate_kbps` for the encoders without such a mode.
    /// Average bitrate of `kbps`, with peaks up to half again as much.
    pub(crate) fn bitrate_args(self, kbps: u32) -> Vec<String> {
        let mut args: Vec<String> = match self {
            Self::Nvenc => vec!["-preset".into(), "p4".into(), "-rc".into(), "vbr".into()],
            Self::Amf => vec!["-rc".into(), "vbr_peak".into()],
            Self::Qsv | Self::MediaFoundation | Self::OpenH264 => Vec::new(),
        };
        args.extend([
            "-b:v".to_owned(),
            format!("{kbps}k"),
            "-maxrate".to_owned(),
            format!("{}k", kbps.saturating_add(kbps / 2)),
            "-bufsize".to_owned(),
            format!("{}k", kbps.saturating_mul(2)),
        ]);
        args
    }

    pub(crate) fn quality_args(self, quality: u8, bitrate_kbps: u32) -> Vec<String> {
        let quality = quality.to_string();
        let args: Vec<&str> = match self {
            Self::Nvenc => vec!["-preset", "p4", "-rc", "vbr", "-cq", &quality, "-b:v", "0"],
            Self::Qsv => vec!["-global_quality", &quality],
            Self::Amf => vec!["-rc", "cqp", "-qp_i", &quality, "-qp_p", &quality],
            Self::MediaFoundation | Self::OpenH264 => {
                return vec!["-b:v".to_owned(), format!("{bitrate_kbps}k")];
            }
        };
        args.into_iter().map(str::to_owned).collect()
    }
}
/// Encoders that actually work on this machine, in order of preference.
///
/// Being listed by `ffmpeg -encoders` is not enough: a hardware encoder is
/// compiled in whether or not the hardware exists. Each one is tried with a
/// one-frame 720p encode, which takes a few seconds in total; call this once
/// and keep the result.
pub fn available_h264_encoders(ffmpeg: &Path) -> Vec<H264Encoder> {
    H264Encoder::PREFERENCE
        .into_iter()
        .filter(|encoder| {
            let args = [
                "-f",
                "lavfi",
                "-i",
                "color=c=gray:size=1280x720:rate=30",
                "-frames:v",
                "1",
                "-c:v",
                encoder.ffmpeg_name(),
                "-f",
                "null",
                "-",
            ];
            RunningFfmpeg::spawn(ffmpeg, args)
                .and_then(|run| run.wait(&CancelToken::new(), |_| {}))
                .is_ok()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preference_puts_hardware_first() {
        let hardware: Vec<bool> = H264Encoder::PREFERENCE
            .iter()
            .map(|encoder| encoder.is_hardware())
            .collect();
        assert_eq!(hardware, [true, true, true, false, false]);
    }

    #[test]
    fn a_fixed_bitrate_caps_the_peaks() {
        assert_eq!(
            H264Encoder::Nvenc.bitrate_args(8000),
            [
                "-preset", "p4", "-rc", "vbr", "-b:v", "8000k", "-maxrate", "12000k", "-bufsize",
                "16000k"
            ]
        );
        assert_eq!(
            H264Encoder::MediaFoundation.bitrate_args(2000),
            ["-b:v", "2000k", "-maxrate", "3000k", "-bufsize", "4000k"]
        );
    }

    #[test]
    fn quality_args_use_the_bitrate_only_when_needed() {
        assert_eq!(
            H264Encoder::MediaFoundation.quality_args(28, 2500),
            ["-b:v", "2500k"]
        );
        assert_eq!(
            H264Encoder::Qsv.quality_args(20, 2500),
            ["-global_quality", "20"]
        );
    }
}
