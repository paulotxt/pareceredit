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

use ae_core::sequence::TransitionKind;
use ae_core::time::FrameRate;
use ae_core::timemap::{FrameSpan, TimeMap};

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
    #[error("a transition is out of order or has no cut to sit on")]
    BadTransition,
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

    /// The kept spans with the output frame each one starts at.
    #[cfg(test)]
    fn placed(&self) -> impl Iterator<Item = (FrameSpan, i64)> + '_ {
        self.spans.iter().scan(0i64, |record, span| {
            let at = *record;
            *record += span.end - span.start;
            Some((*span, at))
        })
    }

    /// The program as an edit of its one source.
    fn source(&self) -> Source<'_> {
        Source {
            path: self.source,
            rate: self.rate,
            frames: self.source_frames,
            width: self.width,
            height: self.height,
            audio_channels: self.audio_channels,
            audio_rate: self.audio_rate,
            start_frame: self.start_frame,
        }
    }
}

/// One source of an edit (ADR 0025, item 21).
#[derive(Debug, Clone, Copy)]
pub struct Source<'a> {
    /// The original file; it is only named, never read.
    pub path: &'a Path,
    /// Its own frame rate: the rate of its export plan. Only the FCPXML
    /// format of the source says it; every frame number is at the rate of
    /// the edit.
    pub rate: FrameRate,
    /// Its length, in frames at the rate of the edit.
    pub frames: i64,
    pub width: u32,
    pub height: u32,
    /// Channels of the sound; zero without sound.
    pub audio_channels: u16,
    pub audio_rate: u32,
    /// Frame number of its first frame, at the rate of the edit, from its
    /// start timecode (zero without one).
    pub start_frame: i64,
}

impl Source<'_> {
    /// Name of the file, for the clip names.
    fn file_name(&self) -> String {
        self.path.file_name().map_or_else(
            || self.path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        )
    }
}

/// A kept span of one source, placed after the event before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Event {
    /// Index of the source in [`Edit::sources`].
    pub source: usize,
    /// Frames of the source, at the rate of the edit.
    pub span: FrameSpan,
}

/// An edit of one or more sources: a sequence, or the program of one
/// video.
#[derive(Debug, Clone, Copy)]
pub struct Edit<'a> {
    /// Name of the sequence, shown by the editor.
    pub name: &'a str,
    /// Frame rate of the edit: every frame number is at this rate.
    pub rate: FrameRate,
    pub width: u32,
    pub height: u32,
    pub sources: &'a [Source<'a>],
    /// In record order; the same source may come back, in any order.
    pub events: &'a [Event],
    /// The transitions on the cuts between events, in record order.
    pub transitions: &'a [Transition],
}

/// A transition on the cut before an event, centred on it as the export
/// makes it (ADR 0030, item 14).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Transition {
    /// Index of the event it enters, in [`Edit::events`]; never the first.
    pub event: usize,
    pub kind: TransitionKind,
    /// Frames before the cut and after it.
    pub before: i64,
    pub after: i64,
}

impl<'a> Edit<'a> {
    /// Checks what every writer supposes: events of known sources, inside
    /// them, and a rate with a timecode.
    fn check(&self) -> Result<(), InteropError> {
        let rate = self.rate.as_rational();
        if timecode_base(self.rate) < 1 {
            return Err(InteropError::Rate(rate.num(), rate.den()));
        }
        if self.events.is_empty() {
            return Err(InteropError::Empty);
        }
        if self.sources.iter().any(|source| source.start_frame < 0) {
            return Err(InteropError::BadSpans);
        }
        for event in self.events {
            let source = self
                .sources
                .get(event.source)
                .ok_or(InteropError::BadSpans)?;
            if event.span.start < 0
                || event.span.end <= event.span.start
                || event.span.end > source.frames
            {
                return Err(InteropError::BadSpans);
            }
        }
        let mut previous = 0;
        for transition in self.transitions {
            let ordered = transition.event > previous && transition.event < self.events.len();
            if !ordered || transition.before < 0 || transition.after < 0 {
                return Err(InteropError::BadTransition);
            }
            previous = transition.event;
        }
        Ok(())
    }

    /// The transitions the files carry (ADR 0030, item 14). Another editor
    /// takes the frames of a transition from the file around the events, so
    /// a transition stays a plain cut in every format when:
    /// - a side does not fit inside the event around the cut with a frame
    ///   to spare (an event is a clip, or the piece of a clip after or
    ///   before a closed cut): a longer side would reach across a cut of the
    ///   video;
    /// - it is a dissolve and the file lacks its handles: `before` frames
    ///   before the in of the event coming in, `after` frames after the out
    ///   of the event leaving. The export holds the frame there, which the
    ///   files cannot say. A dip through black needs no handle.
    pub fn fitting_transitions(&self) -> Vec<Transition> {
        let length = |index: usize| {
            self.events
                .get(index)
                .map_or(0, |event| event.span.end - event.span.start)
        };
        let handles = |transition: &Transition| {
            if transition.kind == TransitionKind::Black {
                return true;
            }
            let (Some(leaving), Some(coming)) = (
                self.events.get(transition.event - 1),
                self.events.get(transition.event),
            ) else {
                return false;
            };
            let frames = self
                .sources
                .get(leaving.source)
                .map_or(0, |source| source.frames);
            coming.span.start >= transition.before && leaving.span.end + transition.after <= frames
        };
        self.transitions
            .iter()
            .filter(|transition| {
                transition.before + transition.after > 0
                    && transition.before < length(transition.event - 1)
                    && transition.after < length(transition.event)
                    && handles(transition)
            })
            .copied()
            .collect()
    }

    /// Frames of the edited program.
    pub fn output_frames(&self) -> i64 {
        self.events
            .iter()
            .map(|event| event.span.end - event.span.start)
            .sum()
    }

    /// Channels and sample rate of the sound of the edit: the most
    /// channels of a source, at the rate of the first source with sound
    /// (of the first source when none has sound, as one source always did).
    fn audio(&self) -> (u16, u32) {
        let channels = self
            .sources
            .iter()
            .map(|source| source.audio_channels)
            .max()
            .unwrap_or(0);
        let rate = self
            .sources
            .iter()
            .find(|source| source.audio_channels > 0)
            .or_else(|| self.sources.first())
            .map_or(48_000, |source| source.audio_rate);
        (channels, rate)
    }

    /// The events with their source and the output frame each one starts
    /// at. Only after [`Edit::check`]: every source index is valid.
    fn placed(&self) -> impl Iterator<Item = (&'a Source<'a>, FrameSpan, i64)> + '_ {
        let sources = self.sources;
        self.events
            .iter()
            .filter_map(move |event| sources.get(event.source).map(|source| (source, event.span)))
            .scan(0i64, |record, (source, span)| {
                let at = *record;
                *record += span.end - span.start;
                Some((source, span, at))
            })
    }
}

/// The events of a sequence: each clip gives the frames its own time map
/// keeps (the map of the video `within` the clip), at `rate`, as the
/// export of the sequence keeps them (ADR 0025, items 14 and 21). A clip
/// with no frame gives no event.
pub fn sequence_events(clips: &[(usize, &TimeMap)], rate: FrameRate) -> Vec<Event> {
    clips
        .iter()
        .flat_map(|&(source, map)| {
            map.kept_frames(rate)
                .into_iter()
                .map(move |span| Event { source, span })
        })
        .collect()
}

/// The interchange file of `program` in `format`.
pub fn write(format: Format, program: &Program<'_>) -> Result<String, InteropError> {
    program.check()?;
    let sources = [program.source()];
    let events: Vec<Event> = program
        .spans
        .iter()
        .map(|&span| Event { source: 0, span })
        .collect();
    write_edit(
        format,
        &Edit {
            name: program.name,
            rate: program.rate,
            width: program.width,
            height: program.height,
            sources: &sources,
            events: &events,
            transitions: &[],
        },
    )
}

/// The interchange file of `edit` in `format`.
pub fn write_edit(format: Format, edit: &Edit<'_>) -> Result<String, InteropError> {
    edit.check()?;
    match format {
        Format::Fcpxml => Ok(fcpxml::write(edit)),
        Format::Edl => edl::write(edit),
        Format::Premiere => Ok(xmeml::write(edit)),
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
