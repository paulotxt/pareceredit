//! FCPXML 1.10 (ADR 0022, items 1 and 4): one format, one asset and a
//! spine of asset clips, every time an exact multiple of the frame length.

use std::fmt::Write as _;

use ae_core::sequence::TransitionKind;
use ae_core::time::FrameRate;

use crate::url::file_url;
use crate::{escape, Edit};

/// Rational seconds of `frames` frames at `rate`, reduced: `0s`, `3/2s`,
/// `1001/30000s`.
fn seconds(frames: i64, rate: FrameRate) -> String {
    if frames == 0 {
        return "0s".to_owned();
    }
    let rate = rate.as_rational();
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

/// The `frameDuration` of `rate`.
fn frame_duration(rate: FrameRate) -> String {
    let rate = rate.as_rational();
    if rate.den() == 1 {
        format!("1/{}s", rate.num())
    } else {
        format!("{}/{}s", rate.den(), rate.num())
    }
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

/// The name of a transition, as Final Cut Pro and DaVinci Resolve know it.
/// No effect resource goes with it: Apple does not publish the identifiers
/// of its built-in effects, and an identifier made up here could name
/// another one (ADR 0030, item 14).
fn transition_name(kind: TransitionKind) -> &'static str {
    match kind {
        TransitionKind::Dissolve => "Cross Dissolve",
        TransitionKind::Black => "Fade To Color",
    }
}

pub(crate) fn write(edit: &Edit<'_>) -> String {
    let transitions = edit.fitting_transitions();
    let rate = edit.rate;
    let name = escape(edit.name);
    let (audio_channels, audio_rate) = edit.audio();
    let mut xml = String::new();
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE fcpxml>\n");
    xml.push_str("<fcpxml version=\"1.10\">\n  <resources>\n");
    let _ = writeln!(
        xml,
        "    <format id=\"r1\" frameDuration=\"{}\" width=\"{}\" height=\"{}\"/>",
        frame_duration(rate),
        edit.width,
        edit.height
    );
    // Each source: its format (the one of the sequence when they agree) and
    // its asset, as (format id, asset id).
    let mut next = 2;
    let mut ids = Vec::with_capacity(edit.sources.len());
    for source in edit.sources {
        let same =
            source.rate == rate && (source.width, source.height) == (edit.width, edit.height);
        let format = if same {
            "r1".to_owned()
        } else {
            let id = format!("r{next}");
            next += 1;
            let _ = writeln!(
                xml,
                "    <format id=\"{id}\" frameDuration=\"{}\" width=\"{}\" height=\"{}\"/>",
                frame_duration(source.rate),
                source.width,
                source.height
            );
            id
        };
        let asset = format!("r{next}");
        next += 1;
        let audio = if source.audio_channels > 0 {
            format!(
                " hasAudio=\"1\" audioSources=\"1\" audioChannels=\"{}\" audioRate=\"{}\"",
                source.audio_channels, source.audio_rate
            )
        } else {
            " hasAudio=\"0\"".to_owned()
        };
        let _ = writeln!(
            xml,
            "    <asset id=\"{asset}\" name=\"{}\" start=\"{}\" duration=\"{}\" hasVideo=\"1\" format=\"{format}\"{audio}>",
            escape(&source.file_name()),
            seconds(source.start_frame, rate),
            seconds(source.frames, rate),
        );
        let _ = writeln!(
            xml,
            "      <media-rep kind=\"original-media\" src=\"{}\"/>",
            escape(&file_url(source.path, false))
        );
        xml.push_str("    </asset>\n");
        ids.push((format, asset));
    }
    xml.push_str("  </resources>\n  <library>\n");
    let _ = writeln!(xml, "    <event name=\"{name}\">");
    let _ = writeln!(xml, "      <project name=\"{name}\">");
    let layout = if audio_channels >= 2 {
        "stereo"
    } else {
        "mono"
    };
    let _ = writeln!(
        xml,
        "        <sequence format=\"r1\" duration=\"{}\" tcStart=\"0s\" tcFormat=\"NDF\" audioLayout=\"{layout}\" audioRate=\"{}\">",
        seconds(edit.output_frames(), rate),
        sequence_audio_rate(audio_rate),
    );
    xml.push_str("          <spine>\n");
    for (index, (event, (source, span, at))) in edit.events.iter().zip(edit.placed()).enumerate() {
        // A transition overlaps the clips around its cut, centred on it.
        if let Some(transition) = transitions
            .iter()
            .find(|transition| transition.event == index)
        {
            let _ = writeln!(
                xml,
                "            <transition name=\"{}\" offset=\"{}\" duration=\"{}\"/>",
                transition_name(transition.kind),
                seconds(at - transition.before, rate),
                seconds(transition.before + transition.after, rate),
            );
        }
        let Some((format, asset)) = ids.get(event.source) else {
            continue;
        };
        let _ = writeln!(
            xml,
            "            <asset-clip ref=\"{asset}\" name=\"{}\" offset=\"{}\" start=\"{}\" duration=\"{}\" format=\"{format}\" tcFormat=\"NDF\"/>",
            escape(&source.file_name()),
            seconds(at, rate),
            seconds(source.start_frame + span.start, rate),
            seconds(span.end - span.start, rate),
        );
    }
    xml.push_str("          </spine>\n        </sequence>\n      </project>\n    </event>\n  </library>\n</fcpxml>\n");
    xml
}

#[cfg(test)]
mod tests {
    use ae_core::time::FrameRate;

    use super::*;

    #[test]
    fn times_are_exact_and_reduced() {
        let ntsc = FrameRate::new(30000, 1001).unwrap();
        assert_eq!(seconds(0, ntsc), "0s");
        assert_eq!(seconds(1, ntsc), "1001/30000s");
        assert_eq!(seconds(30, ntsc), "1001/1000s");
        let thirty = FrameRate::new(30, 1).unwrap();
        assert_eq!(seconds(45, thirty), "3/2s");
        assert_eq!(seconds(60, thirty), "2s");
    }
}
