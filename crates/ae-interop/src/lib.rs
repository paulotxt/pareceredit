//! Interchange files of an edited program (v2, ADR 0022, items 1 to 6):
//! FCPXML 1.10 for Final Cut Pro and DaVinci Resolve, CMX 3600 EDL for any
//! editor, and the xmeml 4 XML that Premiere imports.
//!
//! Every format reads the same list of kept frames the video export uses
//! (`TimeMap::kept_frames`), so a cut lands on the same frame in the file
//! as in the exported video. Only the edited source goes in: openers,
//! closers, overlays, music, effects, colour and reframing stay out.

mod edl;
mod fcpxml;
pub mod timecode;
pub mod url;
mod xmeml;

use std::path::Path;

use ae_core::time::FrameRate;
use ae_core::timemap::FrameSpan;

pub use timecode::{frames_to_timecode, timecode_base, timecode_to_frames};

/// The edited program to describe.
#[derive(Debug, Clone, Copy)]
pub struct Program<'a> {
    /// Name of the sequence, shown by the editor.
    pub name: &'a str,
    /// The original file; it is only named, never read.
    pub source: &'a Path,
    /// Frame rate of the export plan.
    pub rate: FrameRate,
    /// Length of the source, in frames at `rate`.
    pub source_frames: i64,
    pub width: u32,
    pub height: u32,
    /// Channels of the sound; zero without sound.
    pub audio_channels: u16,
    pub audio_rate: u32,
    /// Frame number of the first frame of the source, from its start
    /// timecode (zero without one).
    pub start_frame: i64,
    /// Frames of the source that are kept, sorted, without overlap.
    pub spans: &'a [FrameSpan],
}

/// The three interchange formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Format {
    Fcpxml,
    Edl,
    Premiere,
}

impl Format {
    pub const ALL: [Format; 3] = [Format::Fcpxml, Format::Edl, Format::Premiere];

    /// Extension of the file, without the dot.
    pub fn extension(self) -> &'static str {
        match self {
            Format::Fcpxml => "fcpxml",
            Format::Edl => "edl",
            Format::Premiere => "xml",
        }
    }
}

#[derive(Debug, Clone, thiserror::Error, PartialEq, Eq)]
pub enum InteropError {
    #[error("nothing is left of the video after the cuts")]
    Empty,
    #[error("the kept frames are out of order or outside the source")]
    BadSpans,
    #[error("the frame rate {0}/{1} has no timecode")]
    Rate(i64, i64),
    #[error("the start timecode `{0}` cannot be read")]
    Timecode(String),
    #[error("an EDL holds at most 999 events, and the edit has {0}")]
    TooManyEvents(usize),
}

impl Program<'_> {
    /// Checks what every writer supposes: kept frames in order, inside the
    /// source, and a rate with a timecode.
    fn check(&self) -> Result<(), InteropError> {
        let rate = self.rate.as_rational();
        if timecode_base(self.rate) < 1 {
            return Err(InteropError::Rate(rate.num(), rate.den()));
        }
        if self.spans.is_empty() {
            return Err(InteropError::Empty);
        }
        let mut previous_end = 0;
        for span in self.spans {
            let ordered = span.start >= previous_end && span.end > span.start;
            if !ordered || span.end > self.source_frames {
                return Err(InteropError::BadSpans);
            }
            previous_end = span.end;
        }
        if self.start_frame < 0 {
            return Err(InteropError::BadSpans);
        }
        Ok(())
    }

    /// Frames of the edited program.
    pub fn output_frames(&self) -> i64 {
        self.spans.iter().map(|span| span.end - span.start).sum()
    }

    /// Name of the source file, for the clip names.
    fn file_name(&self) -> String {
        self.source.file_name().map_or_else(
            || self.source.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        )
    }

    /// The kept spans with the output frame each one starts at.
    fn placed(&self) -> impl Iterator<Item = (FrameSpan, i64)> + '_ {
        self.spans.iter().scan(0i64, |record, span| {
            let at = *record;
            *record += span.end - span.start;
            Some((*span, at))
        })
    }
}

/// The interchange file of `program` in `format`.
pub fn write(format: Format, program: &Program<'_>) -> Result<String, InteropError> {
    program.check()?;
    match format {
        Format::Fcpxml => Ok(fcpxml::write(program)),
        Format::Edl => edl::write(program),
        Format::Premiere => Ok(xmeml::write(program)),
    }
}

/// `text` with the five characters XML reserves escaped, for attribute
/// values and element text alike.
pub(crate) fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            // A control character is not allowed in XML 1.0 at all.
            control if control.is_control() && !matches!(control, '\t' | '\n' | '\r') => {}
            other => escaped.push(other),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rate() -> FrameRate {
        FrameRate::new(30, 1).unwrap()
    }

    fn program(spans: &[FrameSpan]) -> Program<'_> {
        Program {
            name: "x",
            source: Path::new("C:/v/a.mp4"),
            rate: rate(),
            source_frames: 100,
            width: 1280,
            height: 720,
            audio_channels: 2,
            audio_rate: 48_000,
            start_frame: 0,
            spans,
        }
    }

    #[test]
    fn bad_programs_are_refused_by_every_format() {
        let span = |start, end| FrameSpan { start, end };
        let cases = [
            (vec![], InteropError::Empty),
            (vec![span(10, 20), span(5, 30)], InteropError::BadSpans),
            (vec![span(10, 10)], InteropError::BadSpans),
            (vec![span(90, 101)], InteropError::BadSpans),
        ];
        for (spans, error) in cases {
            for format in Format::ALL {
                assert_eq!(write(format, &program(&spans)), Err(error.clone()));
            }
        }
    }

    #[test]
    fn spans_are_placed_one_after_the_other() {
        let spans = [
            FrameSpan { start: 0, end: 10 },
            FrameSpan { start: 20, end: 25 },
        ];
        let program = program(&spans);
        let placed: Vec<_> = program
            .placed()
            .map(|(span, at)| (span.start, at))
            .collect();
        assert_eq!(placed, vec![(0, 0), (20, 10)]);
        assert_eq!(program.output_frames(), 15);
    }

    #[test]
    fn reserved_characters_are_escaped() {
        assert_eq!(escape("a&b<c>\"d'\u{1}"), "a&amp;b&lt;c&gt;&quot;d&apos;");
    }
}
