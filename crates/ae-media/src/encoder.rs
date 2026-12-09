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

    /// Rate control arguments for a quality around CRF 28, or a bitrate of
    /// `bitrate_kbps` for the encoders without a constant-quality mode.
    pub(crate) fn quality_args(self, bitrate_kbps: u32) -> Vec<String> {
        let args: &[&str] = match self {
            Self::Nvenc => &["-preset", "p4", "-rc", "vbr", "-cq", "28", "-b:v", "0"],
            Self::Qsv => &["-global_quality", "28"],
            Self::Amf => &["-rc", "cqp", "-qp_i", "28", "-qp_p", "28"],
            Self::MediaFoundation | Self::OpenH264 => {
                return vec!["-b:v".to_owned(), format!("{bitrate_kbps}k")];
            }
        };
        args.iter().map(|&arg| arg.to_owned()).collect()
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
    fn quality_args_use_the_bitrate_only_when_needed() {
        assert_eq!(
            H264Encoder::MediaFoundation.quality_args(2500),
            ["-b:v", "2500k"]
        );
        assert!(!H264Encoder::Qsv
            .quality_args(2500)
            .contains(&"2500k".to_owned()));
    }
}
