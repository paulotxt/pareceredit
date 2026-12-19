//! The xmeml 4 XML ("Final Cut Pro 7 XML") that Premiere imports (ADR 0022,
//! items 1 and 4): one video track and one track per sound channel (two at
//! most), with a clip item per kept span on each.

use std::fmt::Write as _;

use ae_core::sequence::TransitionKind;
use ae_core::time::FrameRate;

use crate::timecode::{frames_to_timecode, is_ntsc, timecode_base};
use crate::url::file_url;
use crate::{escape, Edit, Source};

/// The `<rate>` element of `rate`.
fn rate_element(rate: FrameRate) -> String {
    let ntsc = if is_ntsc(rate) { "TRUE" } else { "FALSE" };
    format!(
        "<rate><timebase>{}</timebase><ntsc>{ntsc}</ntsc></rate>",
        timecode_base(rate)
    )
}

/// The `<timecode>` element of frame `frame`.
fn timecode(rate: FrameRate, frame: i64) -> String {
    format!(
        "<timecode>{}<string>{}</string><frame>{frame}</frame><displayformat>NDF</displayformat></timecode>",
        rate_element(rate),
        frames_to_timecode(frame, rate)
    )
}

/// The full `<file>` element of `source`, written in the first clip item
/// that uses it; the others point at it by its id. Its frames are at the
/// rate of the edit, as the `in` and `out` of the clip items.
fn file(source: &Source<'_>, id: &str, rate: FrameRate) -> String {
    let mut file = String::new();
    let _ = write!(
        file,
        "<file id=\"{id}\"><name>{}</name><pathurl>{}</pathurl>{}<duration>{}</duration>{}<media>",
        escape(&source.file_name()),
        escape(&file_url(source.path, true)),
        rate_element(rate),
        source.frames,
        timecode(rate, source.start_frame),
    );
    let _ = write!(
        file,
        "<video><samplecharacteristics>{}<width>{}</width><height>{}</height><pixelaspectratio>square</pixelaspectratio></samplecharacteristics></video>",
        rate_element(rate),
        source.width,
        source.height
    );
    if source.audio_channels > 0 {
        let _ = write!(
            file,
            "<audio><samplecharacteristics><depth>16</depth><samplerate>{}</samplerate></samplecharacteristics><channelcount>{}</channelcount></audio>",
            source.audio_rate, source.audio_channels
        );
    }
    file.push_str("</media></file>");
    file
}

/// A transition item of the picture track, centred on the cut at `cut`.
fn transition_item(rate: &str, kind: TransitionKind, cut: i64, before: i64, after: i64) -> String {
    let (name, category) = match kind {
        TransitionKind::Dissolve => ("Cross Dissolve", "Dissolve"),
        TransitionKind::Black => ("Dip to Black", "Dissolve"),
    };
    format!(
        "<transitionitem><start>{}</start><end>{}</end><alignment>center</alignment>{rate}<effect><name>{name}</name><effectid>{name}</effectid><effectcategory>{category}</effectcategory><effecttype>transition</effecttype><mediatype>video</mediatype></effect></transitionitem>",
        cut - before,
        cut + after,
    )
}

pub(crate) fn write(edit: &Edit<'_>) -> String {
    let transitions = edit.fitting_transitions();
    let name = escape(edit.name);
    let rate = rate_element(edit.rate);
    let mut xml = String::new();
    xml.push_str(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE xmeml>\n<xmeml version=\"4\">\n",
    );
    let _ = writeln!(
        xml,
        "  <sequence id=\"sequence-1\">\n    <name>{name}</name>"
    );
    let _ = writeln!(xml, "    <duration>{}</duration>", edit.output_frames());
    let _ = writeln!(xml, "    {rate}\n    {}", timecode(edit.rate, 0));
    xml.push_str("    <media>\n      <video>\n");
    let _ = writeln!(
        xml,
        "        <format><samplecharacteristics>{rate}<width>{}</width><height>{}</height><pixelaspectratio>square</pixelaspectratio></samplecharacteristics></format>",
        edit.width, edit.height
    );
    let mut written = vec![false; edit.sources.len()];
    let mut clip_item = |xml: &mut String,
                         id: String,
                         index: usize,
                         start: i64,
                         span: (i64, i64),
                         track: Option<u16>| {
        let Some(source) = edit.sources.get(index) else {
            return;
        };
        let file_id = format!("file-{}", index + 1);
        let file_element = if written[index] {
            format!("<file id=\"{file_id}\"/>")
        } else {
            written[index] = true;
            file(source, &file_id, edit.rate)
        };
        let source_track = track.map_or_else(String::new, |index| {
            format!("<sourcetrack><mediatype>audio</mediatype><trackindex>{index}</trackindex></sourcetrack>")
        });
        let _ = writeln!(
            xml,
            "          <clipitem id=\"{id}\"><name>{}</name><duration>{}</duration>{rate}<start>{start}</start><end>{}</end><in>{}</in><out>{}</out>{file_element}{source_track}</clipitem>",
            escape(&source.file_name()),
            source.frames,
            start + span.1 - span.0,
            span.0,
            span.1,
        );
    };
    let placed: Vec<_> = edit
        .events
        .iter()
        .zip(edit.placed())
        .map(|(event, (source, span, at))| (event.source, source.audio_channels, span, at))
        .collect();
    xml.push_str("        <track>\n");
    for (number, &(index, _, span, at)) in placed.iter().enumerate() {
        if let Some(transition) = transitions
            .iter()
            .find(|transition| transition.event == number)
        {
            let _ = writeln!(
                xml,
                "          {}",
                transition_item(
                    &rate,
                    transition.kind,
                    at,
                    transition.before,
                    transition.after
                )
            );
        }
        clip_item(
            &mut xml,
            format!("clipitem-v{}", number + 1),
            index,
            at,
            (span.start, span.end),
            None,
        );
    }
    xml.push_str("        </track>\n      </video>\n");
    let (audio_channels, _) = edit.audio();
    if audio_channels > 0 {
        xml.push_str("      <audio>\n");
        for channel in 1..=audio_channels.min(2) {
            xml.push_str("        <track>\n");
            // A source with fewer channels has no clip item on this track.
            for (number, &(index, channels, span, at)) in placed.iter().enumerate() {
                if channels >= channel {
                    clip_item(
                        &mut xml,
                        format!("clipitem-a{channel}-{}", number + 1),
                        index,
                        at,
                        (span.start, span.end),
                        Some(channel),
                    );
                }
            }
            xml.push_str("        </track>\n");
        }
        xml.push_str("      </audio>\n");
    }
    xml.push_str("    </media>\n  </sequence>\n</xmeml>\n");
    xml
}
