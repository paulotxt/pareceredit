//! CMX 3600 EDL (ADR 0022, items 1 and 4): one event per kept span, picture
//! and sound together, non-drop-frame timecode, the record side from zero.

use std::fmt::Write as _;

use ae_core::sequence::TransitionKind;

use crate::timecode::frames_to_timecode;
use crate::{Edit, InteropError};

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

/// One line of an event: its reel, its channel, `None` for a cut or the
/// frames of a dissolve, and its source and record frames.
struct Line<'a> {
    reel: &'a str,
    channel: &'a str,
    dissolve: Option<i64>,
    source: (i64, i64),
    record: (i64, i64),
}

fn line(edl: &mut String, number: usize, line: &Line<'_>, rate: ae_core::time::FrameRate) {
    let transition = match line.dissolve {
        None => "C        ".to_owned(),
        Some(frames) => format!("D    {frames:03} "),
    };
    let _ = writeln!(
        edl,
        "{number:03}  {:<8} {:<5} {transition}{} {} {} {}",
        line.reel,
        line.channel,
        frames_to_timecode(line.source.0, rate),
        frames_to_timecode(line.source.1, rate),
        frames_to_timecode(line.record.0, rate),
        frames_to_timecode(line.record.1, rate),
    );
}

/// The reel of black: a dissolve through black is two dissolves with it.
const BLACK: &str = "BL";

/// The events, with the transitions as CMX writes them (ADR 0030, item 14).
/// A CMX dissolve starts at the record in of the event coming in, so the
/// window centred on the cut becomes: the event leaving ends `before`
/// frames early, on both sides, and the event coming in starts `before`
/// frames early, after a cut of no length to the source leaving, with a
/// dissolve of `before + after` frames. A dissolve through black is a
/// dissolve of `before` frames to black and one of `after` frames from it.
pub(crate) fn write(edit: &Edit<'_>) -> Result<String, InteropError> {
    let transitions = edit.fitting_transitions();
    let blacks = transitions
        .iter()
        .filter(|transition| transition.kind == TransitionKind::Black)
        .count();
    if edit.events.len() + blacks > MAX_EVENTS {
        return Err(InteropError::TooManyEvents(edit.events.len() + blacks));
    }
    let into = |index: usize| {
        transitions
            .iter()
            .find(|transition| transition.event == index)
    };
    let rate = edit.rate;
    // One source is named by its clip name alone, as before; with more,
    // the path tells apart two files of the same name (ADR 0025, item 21).
    let with_path = edit.sources.len() > 1;
    let mut edl = String::new();
    let _ = writeln!(edl, "TITLE: {}", one_line(edit.name));
    edl.push_str("FCM: NON-DROP FRAME\n\n");
    let placed: Vec<_> = edit.placed().collect();
    let mut number = 0;
    // The event before: its source, channel and where it stops on the source.
    let mut leaving: Option<(&crate::Source<'_>, &str, i64)> = None;
    for (index, &(source, span, at)) in placed.iter().enumerate() {
        let channel = if source.audio_channels > 0 { "B" } else { "V" };
        let length = span.end - span.start;
        // It ends early when the next event comes in by a transition.
        let early = into(index + 1).map_or(0, |transition| transition.before);
        let (mut source_in, source_out) = (
            source.start_frame + span.start,
            source.start_frame + span.end - early,
        );
        let (mut record_in, record_out) = (at, at + length - early);
        let name = one_line(&source.file_name());
        let path = one_line(&source.path.display().to_string());
        match (into(index), leaving) {
            (Some(transition), Some((before, before_channel, stop))) => {
                let from = one_line(&before.file_name());
                let cut = at;
                let to_cut = Line {
                    reel: REEL,
                    channel: before_channel,
                    dissolve: None,
                    source: (stop, stop),
                    record: (cut - transition.before, cut - transition.before),
                };
                number += 1;
                if transition.kind == TransitionKind::Dissolve {
                    source_in -= transition.before;
                    record_in -= transition.before;
                    line(&mut edl, number, &to_cut, rate);
                    line(
                        &mut edl,
                        number,
                        &Line {
                            reel: REEL,
                            channel,
                            dissolve: Some(transition.before + transition.after),
                            source: (source_in, source_out),
                            record: (record_in, record_out),
                        },
                        rate,
                    );
                } else {
                    line(&mut edl, number, &to_cut, rate);
                    line(
                        &mut edl,
                        number,
                        &Line {
                            reel: BLACK,
                            channel: before_channel,
                            dissolve: Some(transition.before),
                            source: (0, transition.before),
                            record: (cut - transition.before, cut),
                        },
                        rate,
                    );
                    let _ = writeln!(edl, "* FROM CLIP NAME: {from}");
                    edl.push('\n');
                    number += 1;
                    line(
                        &mut edl,
                        number,
                        &Line {
                            reel: BLACK,
                            channel,
                            dissolve: None,
                            source: (0, 0),
                            record: (cut, cut),
                        },
                        rate,
                    );
                    line(
                        &mut edl,
                        number,
                        &Line {
                            reel: REEL,
                            channel,
                            dissolve: Some(transition.after),
                            source: (source_in, source_out),
                            record: (record_in, record_out),
                        },
                        rate,
                    );
                }
                if transition.kind == TransitionKind::Dissolve {
                    let _ = writeln!(edl, "* FROM CLIP NAME: {from}");
                }
                let _ = writeln!(edl, "* TO CLIP NAME: {name}");
            }
            _ => {
                number += 1;
                line(
                    &mut edl,
                    number,
                    &Line {
                        reel: REEL,
                        channel,
                        dissolve: None,
                        source: (source_in, source_out),
                        record: (record_in, record_out),
                    },
                    rate,
                );
                let _ = writeln!(edl, "* FROM CLIP NAME: {name}");
            }
        }
        if with_path {
            let _ = writeln!(edl, "* SOURCE FILE: {path}");
        }
        edl.push('\n');
        leaving = Some((source, channel, source_out));
    }
    Ok(edl)
}
