//! CMX 3600 EDL (ADR 0022, items 1 and 4): one event per kept span, picture
//! and sound together, non-drop-frame timecode, the record side from zero.

use std::fmt::Write as _;

use crate::timecode::frames_to_timecode;
use crate::{InteropError, Program};

/// The reel of every event: a file-based source has no tape name, and
/// editors match the clip by the `FROM CLIP NAME` comment.
const REEL: &str = "AX";
/// Most events a CMX 3600 list numbers.
const MAX_EVENTS: usize = 999;

/// One line of text: an EDL has no escaping, so line breaks go.
fn one_line(text: &str) -> String {
    text.chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect()
}

pub(crate) fn write(program: &Program<'_>) -> Result<String, InteropError> {
    if program.spans.len() > MAX_EVENTS {
        return Err(InteropError::TooManyEvents(program.spans.len()));
    }
    let rate = program.rate;
    let channel = if program.audio_channels > 0 { "B" } else { "V" };
    let clip = one_line(&program.file_name());
    let mut edl = String::new();
    let _ = writeln!(edl, "TITLE: {}", one_line(program.name));
    edl.push_str("FCM: NON-DROP FRAME\n\n");
    for (number, (span, at)) in program.placed().enumerate() {
        let length = span.end - span.start;
        let _ = writeln!(
            edl,
            "{:03}  {REEL:<8} {channel:<5} C        {} {} {} {}",
            number + 1,
            frames_to_timecode(program.start_frame + span.start, rate),
            frames_to_timecode(program.start_frame + span.end, rate),
            frames_to_timecode(at, rate),
            frames_to_timecode(at + length, rate),
        );
        let _ = writeln!(edl, "* FROM CLIP NAME: {clip}\n");
    }
    Ok(edl)
}
