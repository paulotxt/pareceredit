//! FCPXML 1.10 (ADR 0022, items 1 and 4): one format, one asset and a
//! spine of asset clips, every time an exact multiple of the frame length.

use std::fmt::Write as _;

use crate::url::file_url;
use crate::{escape, Program};

/// Rational seconds of `frames` frames at the rate of `program`, reduced:
/// `0s`, `3/2s`, `1001/30000s`.
fn seconds(frames: i64, program: &Program<'_>) -> String {
    if frames == 0 {
        return "0s".to_owned();
    }
    let rate = program.rate.as_rational();
    let (num, den) = (
        i128::from(frames) * i128::from(rate.den()),
        i128::from(rate.num()),
    );
    let divisor = gcd(num, den).max(1);
    let (num, den) = (num / divisor, den / divisor);
    if den == 1 {
        format!("{num}s")
    } else {
        format!("{num}/{den}s")
    }
}

fn gcd(a: i128, b: i128) -> i128 {
    let (mut a, mut b) = (a.abs(), b.abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// The `audioRate` of a sequence: FCPXML names the common rates in kHz.
fn sequence_audio_rate(rate: u32) -> &'static str {
    match rate {
        32_000 => "32k",
        44_100 => "44.1k",
        88_200 => "88.2k",
        96_000 => "96k",
        _ => "48k",
    }
}

pub(crate) fn write(program: &Program<'_>) -> String {
    let rate = program.rate.as_rational();
    let frame_duration = if rate.den() == 1 {
        format!("1/{}s", rate.num())
    } else {
        format!("{}/{}s", rate.den(), rate.num())
    };
    let name = escape(program.name);
    let clip_name = escape(&program.file_name());
    let has_audio = program.audio_channels > 0;
    let mut xml = String::new();
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE fcpxml>\n");
    xml.push_str("<fcpxml version=\"1.10\">\n  <resources>\n");
    let _ = writeln!(
        xml,
        "    <format id=\"r1\" frameDuration=\"{frame_duration}\" width=\"{}\" height=\"{}\"/>",
        program.width, program.height
    );
    let audio = if has_audio {
        format!(
            " hasAudio=\"1\" audioSources=\"1\" audioChannels=\"{}\" audioRate=\"{}\"",
            program.audio_channels, program.audio_rate
        )
    } else {
        " hasAudio=\"0\"".to_owned()
    };
    let _ = writeln!(
        xml,
        "    <asset id=\"r2\" name=\"{clip_name}\" start=\"{}\" duration=\"{}\" hasVideo=\"1\" format=\"r1\"{audio}>",
        seconds(program.start_frame, program),
        seconds(program.source_frames, program),
    );
    let _ = writeln!(
        xml,
        "      <media-rep kind=\"original-media\" src=\"{}\"/>",
        escape(&file_url(program.source, false))
    );
    xml.push_str("    </asset>\n  </resources>\n  <library>\n");
    let _ = writeln!(xml, "    <event name=\"{name}\">");
    let _ = writeln!(xml, "      <project name=\"{name}\">");
    let layout = if program.audio_channels >= 2 {
        "stereo"
    } else {
        "mono"
    };
    let _ = writeln!(
        xml,
        "        <sequence format=\"r1\" duration=\"{}\" tcStart=\"0s\" tcFormat=\"NDF\" audioLayout=\"{layout}\" audioRate=\"{}\">",
        seconds(program.output_frames(), program),
        sequence_audio_rate(program.audio_rate),
    );
    xml.push_str("          <spine>\n");
    for (span, at) in program.placed() {
        let _ = writeln!(
            xml,
            "            <asset-clip ref=\"r2\" name=\"{clip_name}\" offset=\"{}\" start=\"{}\" duration=\"{}\" format=\"r1\" tcFormat=\"NDF\"/>",
            seconds(at, program),
            seconds(program.start_frame + span.start, program),
            seconds(span.end - span.start, program),
        );
    }
    xml.push_str("          </spine>\n        </sequence>\n      </project>\n    </event>\n  </library>\n</fcpxml>\n");
    xml
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use ae_core::time::FrameRate;
    use ae_core::timemap::FrameSpan;

    use super::*;

    #[test]
    fn times_are_exact_and_reduced() {
        let spans = [FrameSpan { start: 0, end: 1 }];
        let mut program = Program {
            name: "x",
            source: Path::new("C:/a.mp4"),
            rate: FrameRate::new(30000, 1001).unwrap(),
            source_frames: 10,
            width: 2,
            height: 2,
            audio_channels: 0,
            audio_rate: 48_000,
            start_frame: 0,
            spans: &spans,
        };
        assert_eq!(seconds(0, &program), "0s");
        assert_eq!(seconds(1, &program), "1001/30000s");
        assert_eq!(seconds(30, &program), "1001/1000s");
        program.rate = FrameRate::new(30, 1).unwrap();
        assert_eq!(seconds(45, &program), "3/2s");
        assert_eq!(seconds(60, &program), "2s");
    }
}
