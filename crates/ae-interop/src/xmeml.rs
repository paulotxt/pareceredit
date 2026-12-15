//! The xmeml 4 XML ("Final Cut Pro 7 XML") that Premiere imports (ADR 0022,
//! items 1 and 4): one video track and one track per sound channel (two at
//! most), with a clip item per kept span on each.

use std::fmt::Write as _;

use crate::timecode::{frames_to_timecode, is_ntsc, timecode_base};
use crate::url::file_url;
use crate::{escape, Program};

/// The `<rate>` element of `program`.
fn rate(program: &Program<'_>) -> String {
    let ntsc = if is_ntsc(program.rate) {
        "TRUE"
    } else {
        "FALSE"
    };
    format!(
        "<rate><timebase>{}</timebase><ntsc>{ntsc}</ntsc></rate>",
        timecode_base(program.rate)
    )
}

/// The `<timecode>` element of frame `frame`.
fn timecode(program: &Program<'_>, frame: i64) -> String {
    format!(
        "<timecode>{}<string>{}</string><frame>{frame}</frame><displayformat>NDF</displayformat></timecode>",
        rate(program),
        frames_to_timecode(frame, program.rate)
    )
}

/// The full `<file>` element, written in the first clip item; the others
/// point at it by its id.
fn file(program: &Program<'_>, name: &str) -> String {
    let mut file = String::new();
    let _ = write!(
        file,
        "<file id=\"file-1\"><name>{name}</name><pathurl>{}</pathurl>{}<duration>{}</duration>{}<media>",
        escape(&file_url(program.source, true)),
        rate(program),
        program.source_frames,
        timecode(program, program.start_frame),
    );
    let _ = write!(
        file,
        "<video><samplecharacteristics>{}<width>{}</width><height>{}</height><pixelaspectratio>square</pixelaspectratio></samplecharacteristics></video>",
        rate(program),
        program.width,
        program.height
    );
    if program.audio_channels > 0 {
        let _ = write!(
            file,
            "<audio><samplecharacteristics><depth>16</depth><samplerate>{}</samplerate></samplecharacteristics><channelcount>{}</channelcount></audio>",
            program.audio_rate, program.audio_channels
        );
    }
    file.push_str("</media></file>");
    file
}

pub(crate) fn write(program: &Program<'_>) -> String {
    let name = escape(program.name);
    let clip_name = escape(&program.file_name());
    let rate_element = rate(program);
    let mut xml = String::new();
    xml.push_str(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE xmeml>\n<xmeml version=\"4\">\n",
    );
    let _ = writeln!(
        xml,
        "  <sequence id=\"sequence-1\">\n    <name>{name}</name>"
    );
    let _ = writeln!(xml, "    <duration>{}</duration>", program.output_frames());
    let _ = writeln!(xml, "    {rate_element}\n    {}", timecode(program, 0));
    xml.push_str("    <media>\n      <video>\n");
    let _ = writeln!(
        xml,
        "        <format><samplecharacteristics>{rate_element}<width>{}</width><height>{}</height><pixelaspectratio>square</pixelaspectratio></samplecharacteristics></format>",
        program.width, program.height
    );
    let mut file_written = false;
    let mut clip_item = |xml: &mut String,
                         id: String,
                         start: i64,
                         span: (i64, i64),
                         track: Option<u16>| {
        let file_element = if file_written {
            "<file id=\"file-1\"/>".to_owned()
        } else {
            file_written = true;
            file(program, &clip_name)
        };
        let source_track = track.map_or_else(String::new, |index| {
            format!("<sourcetrack><mediatype>audio</mediatype><trackindex>{index}</trackindex></sourcetrack>")
        });
        let _ = writeln!(
            xml,
            "          <clipitem id=\"{id}\"><name>{clip_name}</name><duration>{}</duration>{rate_element}<start>{start}</start><end>{}</end><in>{}</in><out>{}</out>{file_element}{source_track}</clipitem>",
            program.source_frames,
            start + span.1 - span.0,
            span.0,
            span.1,
        );
    };
    xml.push_str("        <track>\n");
    for (index, (span, at)) in program.placed().enumerate() {
        clip_item(
            &mut xml,
            format!("clipitem-v{}", index + 1),
            at,
            (span.start, span.end),
            None,
        );
    }
    xml.push_str("        </track>\n      </video>\n");
    if program.audio_channels > 0 {
        xml.push_str("      <audio>\n");
        for channel in 1..=program.audio_channels.min(2) {
            xml.push_str("        <track>\n");
            for (index, (span, at)) in program.placed().enumerate() {
                clip_item(
                    &mut xml,
                    format!("clipitem-a{channel}-{}", index + 1),
                    at,
                    (span.start, span.end),
                    Some(channel),
                );
            }
            xml.push_str("        </track>\n");
        }
        xml.push_str("      </audio>\n");
    }
    xml.push_str("    </media>\n  </sequence>\n</xmeml>\n");
    xml
}
