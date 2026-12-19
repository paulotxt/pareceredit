//! S10-A1 (ADR 0022, item 25): each interchange file is read back by a
//! parser that shares no code with the writers, and the cuts it describes
//! must be identical, frame by frame, to `TimeMap::kept_frames`.
//!
//! FCPXML and xmeml are read with `quick-xml`; the EDL by the small parser
//! below. The comparison is also run against a list with one cut moved by
//! one frame, and must catch it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use ae_core::ops::{OpId, OpState, SourceRange};
use ae_core::project::AssetId;
use ae_core::sequence::{
    transition_windows, SequenceClip, SequenceMap, Transition as Entry, TransitionKind,
};
use ae_core::time::{FrameRate, Micros};
use ae_core::timemap::{FrameSpan, TimeMap};
use ae_cuts::{accepted_cuts, suggest, CutInput, CutParams, Intensity};
use ae_interop::{sequence_events, write, write_edit, Edit, Format, Program, Source, Transition};
use quick_xml::events::Event;
use quick_xml::{Reader, XmlVersion};

/// One event of the edit: source in and out, record in and out, in frames
/// (the outs exclusive).
type Event4 = (i64, i64, i64, i64);

/// An element of a document: its path from the root, its attributes and
/// its text.
type Element = (String, Vec<(String, String)>, String);

/// What a parser reads back from a file.
#[derive(Debug, Default)]
struct ReadBack {
    /// Events of the picture track.
    video: Vec<Event4>,
    /// Events of each sound track.
    audio: Vec<Vec<Event4>>,
    /// The URL the file names the media by.
    url: Option<String>,
    /// What names the source of each picture event: its URL (FCPXML and
    /// XML) or its clip name and, with several sources, its path (EDL).
    sources: Vec<String>,
    /// The transitions on the cuts, back to the cut each is centred on.
    transitions: Vec<ReadTransition>,
}

/// A transition read back: the picture event it enters, its kind, and its
/// frames before and after the cut.
type ReadTransition = (usize, TransitionKind, i64, i64);

/// The events the kept frames give, with `start_frame` added on the source
/// side.
fn expected(spans: &[FrameSpan], start_frame: i64) -> Vec<Event4> {
    let mut record = 0;
    spans
        .iter()
        .map(|span| {
            let length = span.end - span.start;
            let event = (
                start_frame + span.start,
                start_frame + span.end,
                record,
                record + length,
            );
            record += length;
            event
        })
        .collect()
}

// ---------------------------------------------------------------- XML

/// Attributes of an element as (name, value) pairs, unescaped.
fn attributes(element: &quick_xml::events::BytesStart<'_>) -> Vec<(String, String)> {
    element
        .attributes()
        .map(|attribute| {
            let attribute = attribute.expect("well-formed attribute");
            let key = AsRef::<str>::as_ref(&attribute.key).to_owned();
            let value = attribute
                .normalized_value(XmlVersion::Implicit1_0)
                .expect("escaped value")
                .into_owned();
            (key, value)
        })
        .collect()
}

fn attribute<'a>(attributes: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attributes
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

/// Every element of `xml` as (path, attributes, text), in document order.
/// Fails on XML that is not well formed.
fn elements(xml: &str) -> Vec<Element> {
    let mut reader = Reader::from_str(xml);
    let mut path: Vec<String> = Vec::new();
    let mut found: Vec<Element> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    loop {
        match reader.read_event().expect("well-formed XML") {
            Event::Start(element) => {
                path.push(AsRef::<str>::as_ref(&element.name()).to_owned());
                found.push((path.join("/"), attributes(&element), String::new()));
                open.push(found.len() - 1);
            }
            Event::Empty(element) => {
                let name = AsRef::<str>::as_ref(&element.name()).to_owned();
                found.push((
                    format!("{}/{name}", path.join("/")),
                    attributes(&element),
                    String::new(),
                ));
            }
            Event::Text(text) => {
                if let Some(&index) = open.last() {
                    found[index]
                        .2
                        .push_str(&text.xml_content(XmlVersion::Implicit1_0));
                }
            }
            Event::GeneralRef(reference) => {
                if let Some(&index) = open.last() {
                    let name: &str = &reference;
                    let character = match name {
                        "amp" => "&",
                        "lt" => "<",
                        "gt" => ">",
                        "quot" => "\"",
                        "apos" => "'",
                        other => panic!("unknown entity {other}"),
                    };
                    found[index].2.push_str(character);
                }
            }
            Event::End(_) => {
                path.pop();
                open.pop();
            }
            Event::Eof => break,
            _ => {}
        }
    }
    assert!(path.is_empty(), "unclosed elements: {path:?}");
    found
}

/// Exact rational seconds of an FCPXML time: `0s`, `3/2s`, `1001/30000s`.
fn fcpxml_seconds(text: &str) -> (i128, i128) {
    let value = text.strip_suffix('s').expect("time ends in s");
    match value.split_once('/') {
        Some((num, den)) => (num.parse().unwrap(), den.parse().unwrap()),
        None => (value.parse().unwrap(), 1),
    }
}

/// Whole frames in an FCPXML time, given the frame length; a time that is
/// not a whole number of frames fails.
fn fcpxml_frames(text: &str, frame: (i128, i128)) -> i64 {
    let (num, den) = fcpxml_seconds(text);
    // (num / den) / (frame.0 / frame.1)
    let (top, bottom) = (num * frame.1, den * frame.0);
    assert_eq!(top % bottom, 0, "{text} is not a whole number of frames");
    i64::try_from(top / bottom).unwrap()
}

fn read_fcpxml(xml: &str) -> ReadBack {
    let elements = elements(xml);
    let find = |path: &str| {
        elements
            .iter()
            .find(|(found, _, _)| found == path)
            .unwrap_or_else(|| panic!("FCPXML without {path}"))
    };
    let root = find("fcpxml");
    assert_eq!(attribute(&root.1, "version"), Some("1.10"));
    find("fcpxml/library/event/project/sequence/spine");
    let sequence = find("fcpxml/library/event/project/sequence");
    // The times are in frames of the format of the sequence.
    let formats: Vec<&Element> = elements
        .iter()
        .filter(|(path, _, _)| path == "fcpxml/resources/format")
        .collect();
    let format_of = |id: Option<&str>| {
        formats
            .iter()
            .find(|(_, attributes, _)| attribute(attributes, "id") == id)
            .unwrap_or_else(|| panic!("no format {id:?}"))
    };
    let format = format_of(attribute(&sequence.1, "format"));
    let frame = fcpxml_seconds(attribute(&format.1, "frameDuration").unwrap());
    // Each asset: (id, has sound, URL), with its format declared.
    let mut assets: Vec<(String, bool, Option<String>)> = Vec::new();
    for (path, attributes, _) in &elements {
        if path == "fcpxml/resources/asset" {
            format_of(attribute(attributes, "format"));
            assets.push((
                attribute(attributes, "id").unwrap().to_owned(),
                attribute(attributes, "hasAudio") == Some("1"),
                None,
            ));
        } else if path == "fcpxml/resources/asset/media-rep" {
            assets.last_mut().expect("media-rep inside an asset").2 =
                attribute(attributes, "src").map(str::to_owned);
        }
    }
    assert!(!assets.is_empty(), "FCPXML without an asset");
    // With one source, the checks of S10-A1 as they were: its asset is in
    // the format of the sequence, and every clip of the spine refers to it.
    if let [(only, _, _)] = assets.as_slice() {
        let asset_format = elements
            .iter()
            .find(|(path, _, _)| path == "fcpxml/resources/asset")
            .map(|(_, attributes, _)| attribute(attributes, "format"));
        assert_eq!(asset_format, Some(attribute(&sequence.1, "format")));
        for (_, attributes, _) in elements
            .iter()
            .filter(|(path, _, _)| path == "fcpxml/library/event/project/sequence/spine/asset-clip")
        {
            assert_eq!(attribute(attributes, "ref"), Some(only.as_str()));
        }
    }
    let mut video: Vec<Event4> = Vec::new();
    let mut sound: Vec<Event4> = Vec::new();
    let mut sources = Vec::new();
    for (_, attributes, _) in elements
        .iter()
        .filter(|(path, _, _)| path == "fcpxml/library/event/project/sequence/spine/asset-clip")
    {
        let reference = attribute(attributes, "ref");
        let asset = assets
            .iter()
            .find(|(id, _, _)| Some(id.as_str()) == reference)
            .unwrap_or_else(|| panic!("asset-clip of no asset {reference:?}"));
        let offset = fcpxml_frames(attribute(attributes, "offset").unwrap(), frame);
        let start = fcpxml_frames(attribute(attributes, "start").unwrap(), frame);
        let duration = fcpxml_frames(attribute(attributes, "duration").unwrap(), frame);
        let event = (start, start + duration, offset, offset + duration);
        video.push(event);
        // The clips of the spine carry their sound with them.
        if asset.1 {
            sound.push(event);
        }
        sources.push(asset.2.clone().unwrap_or_default());
    }
    let total = fcpxml_frames(attribute(&sequence.1, "duration").unwrap(), frame);
    assert_eq!(total, video.last().map_or(0, |event| event.3));
    // Each transition of the spine enters the clip after it, and overlaps
    // the cut before that clip: its offset and length, back to its sides.
    let mut transitions = Vec::new();
    let mut clips_before = 0;
    for (path, attributes, _) in &elements {
        if path == "fcpxml/library/event/project/sequence/spine/asset-clip" {
            clips_before += 1;
        } else if path == "fcpxml/library/event/project/sequence/spine/transition" {
            let kind = match attribute(attributes, "name") {
                Some("Cross Dissolve") => TransitionKind::Dissolve,
                Some("Fade To Color") => TransitionKind::Black,
                other => panic!("transition {other:?}"),
            };
            let offset = fcpxml_frames(attribute(attributes, "offset").unwrap(), frame);
            let duration = fcpxml_frames(attribute(attributes, "duration").unwrap(), frame);
            let cut = video
                .get(clips_before)
                .unwrap_or_else(|| panic!("a transition after the last clip"))
                .2;
            transitions.push((clips_before, kind, cut - offset, offset + duration - cut));
        }
    }
    ReadBack {
        audio: if sound.is_empty() {
            Vec::new()
        } else {
            vec![sound]
        },
        video,
        url: assets[0].2.clone(),
        sources,
        transitions,
    }
}

/// One clip item of an xmeml track, as written.
#[derive(Debug, Default, Clone)]
struct ClipItem {
    start: i64,
    end: i64,
    input: i64,
    output: i64,
    file: String,
}

fn read_xmeml(xml: &str) -> ReadBack {
    let elements = elements(xml);
    let root = elements
        .iter()
        .find(|(path, _, _)| path == "xmeml")
        .expect("xmeml root");
    assert_eq!(attribute(&root.1, "version"), Some("4"));
    for required in [
        "xmeml/sequence/rate/timebase",
        "xmeml/sequence/media/video/track",
    ] {
        assert!(
            elements.iter().any(|(path, _, _)| path == required),
            "no {required}"
        );
    }
    let number = |text: &str| -> i64 { text.trim().parse().unwrap() };
    // The tracks of each kind, in order, with their clip items; and each
    // file by its id: its URL and the frame number of its first frame (its
    // timecode, as an editor reads it: `in` and `out` count from there).
    let mut video: Vec<Vec<ClipItem>> = Vec::new();
    let mut audio: Vec<Vec<ClipItem>> = Vec::new();
    let mut in_audio = false;
    let mut files: Vec<(String, Option<String>, i64)> = Vec::new();
    let mut file = String::new();
    // The transition items of the picture track: the clip items before
    // each, its start, end and effect.
    let mut items: Vec<(usize, i64, i64, String)> = Vec::new();
    // The clip item being read: the last one of the last track.
    fn current<'a>(
        video: &'a mut [Vec<ClipItem>],
        audio: &'a mut [Vec<ClipItem>],
        in_audio: bool,
    ) -> &'a mut ClipItem {
        let tracks = if in_audio { audio } else { video };
        tracks
            .last_mut()
            .and_then(|track| track.last_mut())
            .expect("inside a clip item")
    }
    for (path, attributes, text) in &elements {
        match path.as_str() {
            "xmeml/sequence/media/video/track" => {
                in_audio = false;
                video.push(Vec::new());
            }
            "xmeml/sequence/media/audio/track" => {
                in_audio = true;
                audio.push(Vec::new());
            }
            "xmeml/sequence/media/video/track/transitionitem" => {
                items.push((video.last().map_or(0, Vec::len), 0, 0, String::new()));
            }
            "xmeml/sequence/media/video/track/transitionitem/start" => {
                items.last_mut().expect("in a transition item").1 = number(text);
            }
            "xmeml/sequence/media/video/track/transitionitem/end" => {
                items.last_mut().expect("in a transition item").2 = number(text);
            }
            "xmeml/sequence/media/video/track/transitionitem/effect/effectid" => {
                items
                    .last_mut()
                    .expect("in a transition item")
                    .3
                    .clone_from(text);
            }
            _ if path.ends_with("/track/clipitem") => {
                let tracks = if in_audio { &mut audio } else { &mut video };
                tracks
                    .last_mut()
                    .expect("clip item in a track")
                    .push(ClipItem::default());
            }
            _ if path.ends_with("/track/clipitem/file") => {
                file = attribute(attributes, "id").expect("file id").to_owned();
                if !files.iter().any(|(id, _, _)| *id == file) {
                    files.push((file.clone(), None, 0));
                }
                current(&mut video, &mut audio, in_audio)
                    .file
                    .clone_from(&file);
            }
            _ if path.ends_with("/track/clipitem/file/pathurl") => {
                if let Some(entry) = files.iter_mut().find(|(id, _, _)| *id == file) {
                    entry.1 = Some(text.clone());
                }
            }
            _ if path.ends_with("/track/clipitem/file/timecode/frame") => {
                if let Some(entry) = files.iter_mut().find(|(id, _, _)| *id == file) {
                    entry.2 = number(text);
                }
            }
            _ => {
                let field = ["start", "end", "in", "out"]
                    .into_iter()
                    .find(|field| path.ends_with(&format!("/track/clipitem/{field}")));
                if let Some(field) = field {
                    let item = current(&mut video, &mut audio, in_audio);
                    let value = number(text);
                    match field {
                        "start" => item.start = value,
                        "end" => item.end = value,
                        "in" => item.input = value,
                        _ => item.output = value,
                    }
                }
            }
        }
    }
    let file_of = |item: &ClipItem| {
        files
            .iter()
            .find(|(id, _, _)| *id == item.file)
            .unwrap_or_else(|| panic!("clip item of no file {:?}", item.file))
    };
    let events = |track: &[ClipItem]| -> Vec<Event4> {
        track
            .iter()
            .map(|item| {
                let media_start = file_of(item).2;
                (
                    media_start + item.input,
                    media_start + item.output,
                    item.start,
                    item.end,
                )
            })
            .collect()
    };
    assert_eq!(video.len(), 1, "one picture track");
    let sources = video[0]
        .iter()
        .map(|item| file_of(item).1.clone().unwrap_or_default())
        .collect();
    let transitions = items
        .into_iter()
        .map(|(event, start, end, effect)| {
            let kind = match effect.as_str() {
                "Cross Dissolve" => TransitionKind::Dissolve,
                "Dip to Black" => TransitionKind::Black,
                other => panic!("transition {other:?}"),
            };
            let cut = video[0]
                .get(event)
                .unwrap_or_else(|| panic!("a transition after the last clip item"))
                .start;
            (event, kind, cut - start, end - cut)
        })
        .collect();
    ReadBack {
        video: events(&video[0]),
        audio: audio.iter().map(|track| events(track)).collect(),
        url: files.first().and_then(|(_, url, _)| url.clone()),
        sources,
        transitions,
    }
}

// ---------------------------------------------------------------- EDL

/// Frames of a non-drop-frame timecode at `base` frames a second.
fn edl_frames(timecode: &str, base: i64) -> i64 {
    let parts: Vec<i64> = timecode
        .split(':')
        .map(|part| part.parse().unwrap())
        .collect();
    assert_eq!(
        parts.len(),
        4,
        "{timecode} is not HH:MM:SS:FF (non drop frame)"
    );
    assert!(parts[3] < base, "{timecode} has more frames than {base}");
    ((parts[0] * 60 + parts[1]) * 60 + parts[2]) * base + parts[3]
}

/// One line of an EDL event: reel, channel, dissolve frames (none for a
/// cut) and its four frames.
type EdlLine = (String, String, Option<i64>, Event4);

/// One numbered event of an EDL: its lines and its comments.
#[derive(Debug, Default)]
struct EdlEvent {
    lines: Vec<EdlLine>,
    from: Vec<String>,
    to: Vec<String>,
    paths: Vec<String>,
}

/// Reads an EDL back to the cuts it stands for: a dissolve of `D` frames
/// is put back on its cut, `⌊D/2⌋` frames after its start, and a dissolve
/// to black followed by one from it is a transition through black.
fn read_edl(edl: &str, base: i64) -> (ReadBack, Vec<String>) {
    let mut lines = edl.lines();
    assert!(lines.next().unwrap().starts_with("TITLE: "));
    assert_eq!(lines.next(), Some("FCM: NON-DROP FRAME"));
    let mut groups: Vec<EdlEvent> = Vec::new();
    for line in lines {
        let comment = |prefix: &str| line.strip_prefix(prefix).map(str::to_owned);
        if let Some(name) = comment("* FROM CLIP NAME: ") {
            groups
                .last_mut()
                .expect("a comment after an event")
                .from
                .push(name);
            continue;
        }
        if let Some(name) = comment("* TO CLIP NAME: ") {
            groups
                .last_mut()
                .expect("a comment after an event")
                .to
                .push(name);
            continue;
        }
        if let Some(path) = comment("* SOURCE FILE: ") {
            groups
                .last_mut()
                .expect("a comment after an event")
                .paths
                .push(path);
            continue;
        }
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.is_empty() {
            continue;
        }
        let (dissolve, times) = match fields[3] {
            "C" => {
                assert_eq!(fields.len(), 8, "cut line: {line}");
                (None, &fields[4..])
            }
            "D" => {
                assert_eq!(fields.len(), 9, "dissolve line: {line}");
                (Some(fields[4].parse::<i64>().unwrap()), &fields[5..])
            }
            other => panic!("transition {other} in {line}"),
        };
        let number = fields[0].parse::<usize>().unwrap();
        if number == groups.len() + 1 {
            groups.push(EdlEvent::default());
        } else {
            assert_eq!(number, groups.len(), "events in order");
        }
        let at = |index: usize| edl_frames(times[index], base);
        groups.last_mut().unwrap().lines.push((
            fields[1].to_owned(),
            fields[2].to_owned(),
            dissolve,
            (at(0), at(1), at(2), at(3)),
        ));
    }
    let mut events: Vec<Event4> = Vec::new();
    let mut channels: Vec<String> = Vec::new();
    let mut clips: Vec<String> = Vec::new();
    let mut paths: Vec<String> = Vec::new();
    let mut transitions = Vec::new();
    let mut to_black: Option<i64> = None;
    for group in &groups {
        match group.lines.as_slice() {
            [(reel, channel, None, event)] => {
                assert_ne!(reel, "BL", "black alone");
                assert!(to_black.is_none(), "a dissolve to black and no way out");
                events.push(*event);
                channels.push(channel.clone());
                clips.push(group.from.first().expect("a clip name").clone());
                paths.extend(group.paths.iter().cloned());
            }
            [(from_reel, _, None, cut), (reel, channel, Some(frames), event)] => {
                // The cut of no length to the source leaving, where the
                // dissolve starts.
                assert_eq!((cut.0, cut.2), (cut.1, cut.3), "a cut of no length");
                assert_eq!(cut.2, event.2, "the dissolve starts at the cut");
                assert!(
                    event.3 - event.2 >= *frames,
                    "a dissolve longer than its event"
                );
                if reel == "BL" {
                    // To black: the event leaving goes on under it.
                    let last = events.last_mut().expect("an event before black");
                    assert_eq!(
                        (cut.0, cut.2),
                        (last.1, last.3),
                        "black after the event leaving"
                    );
                    last.1 += frames;
                    last.3 += frames;
                    to_black = Some(*frames);
                    continue;
                }
                let (event, transition) = if from_reel == "BL" {
                    let before = to_black
                        .take()
                        .expect("a dissolve from black after one to it");
                    (
                        *event,
                        (events.len(), TransitionKind::Black, before, *frames),
                    )
                } else {
                    let before = frames / 2;
                    let last = events.last_mut().expect("an event before a dissolve");
                    assert_eq!(
                        (cut.0, cut.2),
                        (last.1, last.3),
                        "the dissolve from the event leaving"
                    );
                    last.1 += before;
                    last.3 += before;
                    (
                        (event.0 + before, event.1, event.2 + before, event.3),
                        (
                            events.len(),
                            TransitionKind::Dissolve,
                            before,
                            frames - before,
                        ),
                    )
                };
                transitions.push(transition);
                events.push(event);
                channels.push(channel.clone());
                clips.push(group.to.first().expect("the clip coming in").clone());
                paths.extend(group.paths.iter().cloned());
            }
            other => panic!("an event of lines {other:?}"),
        }
    }
    assert!(to_black.is_none(), "a dissolve to black and no way out");
    assert!(
        paths.is_empty() || paths.len() == events.len(),
        "a source file per event, or none"
    );
    let sound: Vec<Event4> = events
        .iter()
        .zip(&channels)
        .filter(|(_, channel)| *channel == "B")
        .map(|(event, _)| *event)
        .collect();
    let sources = if paths.is_empty() {
        clips.clone()
    } else {
        clips
            .iter()
            .zip(&paths)
            .map(|(clip, path)| format!("{clip}|{path}"))
            .collect()
    };
    (
        ReadBack {
            audio: if sound.is_empty() {
                Vec::new()
            } else {
                vec![sound]
            },
            video: events,
            url: None,
            sources,
            transitions,
        },
        clips,
    )
}

// ---------------------------------------------------------------- checks

/// Decodes the percent escapes and the scheme of a `file:` URL back to a
/// Windows path.
fn path_of_url(url: &str) -> PathBuf {
    let rest = url.strip_prefix("file://").expect("file URL");
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let rest = rest.strip_prefix('/').expect("absolute");
    let mut bytes = Vec::new();
    let mut iter = rest.bytes();
    while let Some(byte) = iter.next() {
        if byte == b'%' {
            let high = char::from(iter.next().unwrap()).to_digit(16).unwrap();
            let low = char::from(iter.next().unwrap()).to_digit(16).unwrap();
            bytes.push(u8::try_from(high * 16 + low).unwrap());
        } else {
            bytes.push(byte);
        }
    }
    PathBuf::from(String::from_utf8(bytes).unwrap().replace('/', "\\"))
}

/// Reads every format of `program` back and compares it with `events`.
/// Returns the first difference, if any.
fn compare(program: &Program<'_>, events: &[Event4]) -> Result<(), String> {
    let base = ae_interop::timecode_base(program.rate);
    let sound_tracks = usize::from(program.audio_channels.min(2));
    for format in Format::ALL {
        let text = write(format, program).map_err(|error| error.to_string())?;
        let read = match format {
            Format::Fcpxml => read_fcpxml(&text),
            Format::Premiere => read_xmeml(&text),
            Format::Edl => read_edl(&text, base).0,
        };
        if read.video != events {
            return Err(format!(
                "{format:?}: picture {:?} instead of {events:?}",
                read.video
            ));
        }
        let expected_tracks = match format {
            Format::Premiere => sound_tracks,
            _ => usize::from(sound_tracks > 0),
        };
        if read.audio.len() != expected_tracks {
            return Err(format!("{format:?}: {} sound tracks", read.audio.len()));
        }
        if let Some(track) = read.audio.iter().find(|track| track.as_slice() != events) {
            return Err(format!("{format:?}: sound {track:?} instead of {events:?}"));
        }
        if let Some(url) = read.url {
            let path = path_of_url(&url);
            if path != program.source {
                return Err(format!(
                    "{format:?}: {} instead of {}",
                    path.display(),
                    program.source.display()
                ));
            }
        }
    }
    Ok(())
}

/// The comparison of S10-A1 and its control: the files must match the kept
/// frames, and must not match the same list with one cut moved by a frame.
fn check(program: &Program<'_>, label: &str) {
    let events = expected(program.spans, program.start_frame);
    if let Err(difference) = compare(program, &events) {
        panic!("{label}: {difference}");
    }
    let mut moved = events.clone();
    let last = moved.len() - 1;
    moved[last].1 += 1;
    moved[last].3 += 1;
    assert!(
        compare(program, &moved).is_err(),
        "{label}: a cut moved by one frame went unseen"
    );
    let mut moved = events;
    moved[0].0 += 1;
    assert!(
        compare(program, &moved).is_err(),
        "{label}: a source in moved by one frame went unseen"
    );
    println!(
        "METRIC s10a1 {label} events={} identical=1 control=1",
        program.spans.len()
    );
}

fn millis(start: i64, end: i64) -> SourceRange {
    SourceRange::new(Micros::from_millis(start), Micros::from_millis(end))
}

#[test]
fn synthetic_maps_at_every_rate() {
    let duration = Micros::from_millis(20_000);
    // A cut at the start, two in the middle (one of them one frame long at
    // 30 fps), and one at the end.
    let cuts = [
        millis(0, 400),
        millis(5_000, 5_034),
        millis(9_100, 12_345),
        millis(18_765, 20_000),
    ];
    let map = TimeMap::from_cuts(duration, &cuts);
    for (num, den) in [
        (24, 1),
        (25, 1),
        (30, 1),
        (60, 1),
        (24000, 1001),
        (30000, 1001),
    ] {
        let rate = FrameRate::new(num, den).unwrap();
        let spans = map.kept_frames(rate);
        assert!(spans.len() >= 3, "{num}/{den}: {spans:?}");
        for (start_frame, channels) in
            [(0, 2), (ae_interop::timecode_base(rate) * 3600, 1), (17, 0)]
        {
            let program = Program {
                name: "Entrevista <bruta> & \"final\"",
                source: Path::new(r"C:\Vídeos\ação e vídeos\fala base.mp4"),
                rate,
                source_frames: rate.round_to_frame(duration),
                width: 1920,
                height: 1080,
                audio_channels: channels,
                audio_rate: 48_000,
                start_frame,
                spans: &spans,
            };
            check(
                &program,
                &format!("rate_{num}_{den}_start_{start_frame}_ch_{channels}"),
            );
        }
    }
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
}

/// The speech of the fixture from the answer key, and its duration.
fn fixture_speech() -> Option<(Vec<SourceRange>, Micros)> {
    let text = std::fs::read_to_string(fixtures().join("manifest.json")).ok()?;
    let manifest: serde_json::Value = serde_json::from_str(&text).unwrap();
    let duration = Micros(manifest["files"][0]["duration_us"].as_i64()?);
    let silences = manifest.pointer("/transcript/silences")?.as_array()?;
    let mut speech = Vec::new();
    let mut cursor = Micros::ZERO;
    for silence in silences {
        let start = Micros(silence["start_us"].as_i64()?);
        let end = Micros(silence["end_us"].as_i64()?);
        if start > cursor {
            speech.push(SourceRange::new(cursor, start));
        }
        cursor = end;
    }
    if duration > cursor {
        speech.push(SourceRange::new(cursor, duration));
    }
    Some((speech, duration))
}

#[test]
fn the_cuts_of_the_engine_on_the_fixture() {
    let Some((speech, duration)) = fixture_speech() else {
        eprintln!("skipped: tests/fixtures is missing (run `cargo xtask fixtures`)");
        return;
    };
    let mut operations = suggest(
        &CutInput {
            asset_id: AssetId(1),
            duration,
            speech: &speech,
            breaths: &[],
        },
        &CutParams::preset(Intensity::Balanced),
        1,
    );
    for operation in &mut operations {
        operation.state = OpState::Accepted;
    }
    let map = accepted_cuts(&operations, duration);
    // The fixture is 720p at 30 fps (manifest).
    let rate = FrameRate::new(30, 1).unwrap();
    let spans = map.kept_frames(rate);
    assert!(spans.len() >= 5, "the engine cuts the pauses: {spans:?}");
    for (label, file) in [
        ("base", "fala-base.mp4"),
        ("accented", "ação e vídeos/fala base.mp4"),
    ] {
        let source = std::fs::canonicalize(fixtures().join(file)).unwrap();
        // The long-path prefix of canonicalize is not part of the name.
        let source = PathBuf::from(source.to_string_lossy().trim_start_matches(r"\\?\"));
        let program = Program {
            name: "fala base (editado)",
            source: &source,
            rate,
            source_frames: rate.round_to_frame(duration),
            width: 1280,
            height: 720,
            audio_channels: 1,
            audio_rate: 48_000,
            start_frame: 0,
            spans: &spans,
        };
        check(&program, &format!("fixture_{label}"));
        let edl = write(Format::Edl, &program).unwrap();
        let (_, clips) = read_edl(&edl, 30);
        assert!(clips
            .iter()
            .all(|clip| clip == file.rsplit('/').next().unwrap()));
    }
}

// ------------------------------------------------------- S13-A3: sequence

/// An expected event of a sequence: the clip it comes from, the index of
/// its source, and its frames.
type SequenceEvent = (usize, usize, Event4);

/// The events of a sequence from its `SequenceMap` alone (ADR 0025, item
/// 21): the stretches each clip keeps, in source time, turned into frames
/// at `rate` as the export turns them (the start rounded, the end where the
/// rounded output of the clip reaches), the record side accumulated.
fn sequence_expected(
    map: &SequenceMap,
    maps: &[TimeMap],
    sources: &[Source<'_>],
    rate: FrameRate,
) -> Vec<SequenceEvent> {
    let mut events = Vec::new();
    let mut record = 0;
    for (index, placed) in map.clips().iter().enumerate() {
        let source = usize::try_from(placed.clip.asset_id.0).unwrap();
        let time_map = &maps[source];
        let last_frame = rate.round_to_frame(time_map.source_duration());
        let mut spans: Vec<(i64, i64)> = Vec::new();
        let (mut output, mut frames_out) = (Micros::ZERO, 0);
        for kept in map.kept(index, time_map) {
            let previous_end = spans.last().map_or(0, |span| span.1);
            let start = rate.round_to_frame(kept.start).max(previous_end);
            output += kept.duration();
            let end = (start + rate.round_to_frame(output) - frames_out).min(last_frame);
            if end <= start {
                continue;
            }
            frames_out += end - start;
            match spans.last_mut() {
                Some(last) if last.1 == start => last.1 = end,
                _ => spans.push((start, end)),
            }
        }
        let first = sources[source].start_frame;
        for (start, end) in spans {
            let length = end - start;
            events.push((
                index,
                source,
                (first + start, first + end, record, record + length),
            ));
            record += length;
        }
    }
    events
}

/// Reads every format of `edit` back and compares it with `expected`:
/// the source of each event, its frames, and the sound of the sources
/// that have it. Returns the first difference, if any.
fn compare_sequence(
    edit: &Edit<'_>,
    expected: &[SequenceEvent],
    transitions: &[ReadTransition],
) -> Result<(), String> {
    let base = ae_interop::timecode_base(edit.rate);
    let events: Vec<Event4> = expected.iter().map(|event| event.2).collect();
    let channels = |source: usize| edit.sources[source].audio_channels;
    let most = edit
        .sources
        .iter()
        .map(|source| source.audio_channels)
        .max()
        .unwrap_or(0);
    for format in Format::ALL {
        let text = write_edit(format, edit).map_err(|error| error.to_string())?;
        let read = match format {
            Format::Fcpxml => read_fcpxml(&text),
            Format::Premiere => read_xmeml(&text),
            Format::Edl => read_edl(&text, base).0,
        };
        if read.video != events {
            return Err(format!(
                "{format:?}: picture {:?} instead of {events:?}",
                read.video
            ));
        }
        for (read_source, &(clip, source, _)) in read.sources.iter().zip(expected) {
            let path = edit.sources[source].path;
            let same = match format {
                Format::Edl => {
                    let name = path.file_name().unwrap().to_string_lossy();
                    *read_source == format!("{name}|{}", path.display())
                }
                _ => path_of_url(read_source) == path,
            };
            if !same {
                return Err(format!(
                    "{format:?}: clip {clip} names {read_source}, not {}",
                    path.display()
                ));
            }
        }
        if read.sources.len() != expected.len() {
            return Err(format!("{format:?}: {} sources named", read.sources.len()));
        }
        let tracks: Vec<Vec<Event4>> = match format {
            Format::Premiere => (1..=most.min(2))
                .map(|channel| {
                    expected
                        .iter()
                        .filter(|event| channels(event.1) >= channel)
                        .map(|event| event.2)
                        .collect()
                })
                .collect(),
            _ => {
                let sound: Vec<Event4> = expected
                    .iter()
                    .filter(|event| channels(event.1) > 0)
                    .map(|event| event.2)
                    .collect();
                if sound.is_empty() {
                    Vec::new()
                } else {
                    vec![sound]
                }
            }
        };
        if read.audio != tracks {
            return Err(format!(
                "{format:?}: sound {:?} instead of {tracks:?}",
                read.audio
            ));
        }
        if read.transitions != transitions {
            return Err(format!(
                "{format:?}: transitions {:?} instead of {transitions:?}",
                read.transitions
            ));
        }
    }
    Ok(())
}

#[test]
fn a_sequence_of_three_sources() {
    let ms = |millis: i64| Micros::from_millis(millis);
    // Two files of the same name in different folders, one source with a
    // start timecode, one without sound; different sizes and rates.
    let paths = [
        PathBuf::from(r"C:\Vídeos\ação e vídeos\fala base.mp4"),
        PathBuf::from(r"D:\gravações\entrevista 9x16.mov"),
        PathBuf::from(r"E:\outra pasta\fala base.mp4"),
    ];
    let durations = [ms(20_000), ms(12_345), ms(8_000)];
    let maps = [
        TimeMap::from_cuts(durations[0], &[millis(1_000, 1_500), millis(6_000, 6_200)]),
        TimeMap::from_cuts(durations[1], &[millis(3_000, 3_400)]),
        TimeMap::identity(durations[2]),
    ];
    let natives = [
        FrameRate::new(30, 1).unwrap(),
        FrameRate::new(30000, 1001).unwrap(),
        FrameRate::new(25, 1).unwrap(),
    ];
    let sizes = [(1280, 720), (1080, 1920), (1920, 1080)];
    let channels = [1u16, 2, 0];
    // (source, entry, exit): a source twice, clips off the frame grid, and
    // a clip all inside a cut, which the sequence keeps with no length.
    let windows = [
        (0, 0, 4_010),
        (1, 2_000, 7_500),
        (0, 10_000, 12_033),
        (2, 0, 3_000),
        (0, 1_100, 1_400),
        (1, 0, 12_345),
        (2, 5_500, 8_000),
    ];
    let clips: Vec<SequenceClip> = windows
        .iter()
        .enumerate()
        .map(|(index, &(source, entry, exit))| SequenceClip {
            id: OpId(i64::try_from(index).unwrap() + 1),
            asset_id: AssetId(source),
            source: millis(entry, exit),
            rank: i64::try_from(index).unwrap(),
            entry: None,
        })
        .collect();
    let map = SequenceMap::new(&clips, |asset| maps.get(usize::try_from(asset.0).ok()?));
    assert_eq!(map.clips().len(), windows.len());
    for (num, den) in [(30, 1), (25, 1), (30000, 1001)] {
        let rate = FrameRate::new(num, den).unwrap();
        let sources: Vec<Source<'_>> = (0..3)
            .map(|index| {
                // 01:00:00:00 at the rate of the source, as frames of the edit.
                let start = if index == 1 {
                    let native = natives[index];
                    let frame = ae_interop::timecode_base(native) * 3600;
                    rate.round_to_frame(native.frame_start(frame).unwrap())
                } else {
                    0
                };
                Source {
                    path: &paths[index],
                    rate: natives[index],
                    frames: rate.round_to_frame(durations[index]),
                    width: sizes[index].0,
                    height: sizes[index].1,
                    audio_channels: channels[index],
                    audio_rate: 48_000,
                    start_frame: start,
                }
            })
            .collect();
        // The events as the app writes them: each clip by the map of its
        // video within it.
        let within: Vec<(usize, TimeMap)> = clips
            .iter()
            .map(|clip| {
                let source = usize::try_from(clip.asset_id.0).unwrap();
                (source, maps[source].within(clip.source))
            })
            .collect();
        let clip_maps: Vec<(usize, &TimeMap)> =
            within.iter().map(|(source, map)| (*source, map)).collect();
        let events = sequence_events(&clip_maps, rate);
        let edit = Edit {
            name: "Sequência <final> & \"cortes\"",
            rate,
            width: 1920,
            height: 1080,
            sources: &sources,
            events: &events,
            transitions: &[],
        };
        let expected = sequence_expected(&map, &maps, &sources, rate);
        let label = format!("sequence_rate_{num}_{den}");
        if let Err(difference) = compare_sequence(&edit, &expected, &[]) {
            panic!("{label}: {difference}");
        }
        let used: std::collections::BTreeSet<usize> =
            expected.iter().map(|event| event.1).collect();
        assert_eq!(used.len(), 3, "{label}: every source is used");
        // Controls: a clip moved by one frame, a source in moved by one
        // frame, and an event given to another source must all be seen.
        let mut moved = expected.clone();
        let second = moved.iter().find(|event| event.0 > 0).unwrap().0;
        for event in moved.iter_mut().filter(|event| event.0 == second) {
            event.2 .2 += 1;
            event.2 .3 += 1;
        }
        assert!(
            compare_sequence(&edit, &moved, &[]).is_err(),
            "{label}: a clip moved by one frame went unseen"
        );
        let mut moved = expected.clone();
        moved[0].2 .0 += 1;
        assert!(
            compare_sequence(&edit, &moved, &[]).is_err(),
            "{label}: a source in moved by one frame went unseen"
        );
        let mut swapped = expected.clone();
        // The other file named `fala base.mp4`.
        swapped[0].1 = 2;
        assert!(
            compare_sequence(&edit, &swapped, &[]).is_err(),
            "{label}: an event of the other `fala base.mp4` went unseen"
        );
        println!(
            "METRIC s13a3 {label} events={} sources={} identical=1 control=1",
            events.len(),
            used.len()
        );
    }
}

/// The transitions the files must carry (S16-A6, ADR 0030, item 14): the
/// windows of the export, on the first event of the clip each enters, kept
/// only when both sides fit inside the events around the cut with a frame
/// to spare and, for a dissolve, the files have its handles.
fn expected_transitions(
    entries: &[Option<Entry>],
    expected: &[SequenceEvent],
    sources: &[Source<'_>],
    clips: usize,
    rate: FrameRate,
) -> (Vec<ReadTransition>, usize) {
    let frames: Vec<i64> = (0..clips)
        .map(|clip| {
            expected
                .iter()
                .filter(|event| event.0 == clip)
                .map(|event| event.2 .3 - event.2 .2)
                .sum()
        })
        .collect();
    let length = |index: usize| expected[index].2 .3 - expected[index].2 .2;
    let mut kept = Vec::new();
    let mut dropped = 0;
    for (clip, window) in transition_windows(entries, &frames, rate)
        .into_iter()
        .enumerate()
    {
        let Some(window) = window else { continue };
        let first = expected.iter().position(|event| event.0 == clip).unwrap();
        let (leaving, coming) = (expected[first - 1], expected[first]);
        // Source frames from the start of each file.
        let coming_in = coming.2 .0 - sources[coming.1].start_frame;
        let leaving_out = leaving.2 .1 - sources[leaving.1].start_frame;
        let handles = window.kind == TransitionKind::Black
            || (coming_in >= window.before
                && leaving_out + window.after <= sources[leaving.1].frames);
        if window.before < length(first - 1) && window.after < length(first) && handles {
            kept.push((first, window.kind, window.before, window.after));
        } else {
            dropped += 1;
        }
    }
    (kept, dropped)
}

#[test]
fn a_sequence_with_transitions() {
    let ms = |millis: i64| Micros::from_millis(millis);
    let paths = [
        PathBuf::from(r"C:\Vídeos\ação e vídeos\fala base.mp4"),
        PathBuf::from(r"D:\gravações\entrevista 9x16.mov"),
        PathBuf::from(r"E:\outra pasta\fala base.mp4"),
    ];
    let durations = [ms(20_000), ms(12_345), ms(8_000)];
    let maps = [
        TimeMap::from_cuts(durations[0], &[millis(1_000, 1_500), millis(6_000, 6_200)]),
        TimeMap::from_cuts(durations[1], &[millis(3_000, 3_400)]),
        TimeMap::identity(durations[2]),
    ];
    let natives = [
        FrameRate::new(30, 1).unwrap(),
        FrameRate::new(30000, 1001).unwrap(),
        FrameRate::new(25, 1).unwrap(),
    ];
    let sizes = [(1280, 720), (1080, 1920), (1920, 1080)];
    let channels = [1u16, 2, 0];
    let transition = |kind, millis| {
        Some(Entry {
            kind,
            duration: ms(millis),
        })
    };
    use TransitionKind::{Black, Dissolve};
    // (source, entry, exit, transition in): a dissolve and a black with
    // room; one longer than the clips allow, shortened; one into a clip with
    // no frame, which goes; a black across that clip; one whose clip before
    // ends on a piece of 1 or 2 frames after a closed cut, which stays a
    // cut; and one of 2 frames. The long dissolve enters a clip at the
    // start of its video, with no handle before it: a cut in the files.
    let windows = [
        (0, 0, 4_010, None),
        (1, 2_000, 7_500, transition(Dissolve, 500)),
        (0, 10_000, 12_033, transition(Black, 1_000)),
        (2, 0, 3_000, transition(Dissolve, 3_000)),
        (0, 1_100, 1_400, transition(Dissolve, 500)),
        (0, 5_800, 6_250, transition(Black, 500)),
        (1, 500, 12_000, transition(Dissolve, 500)),
        (2, 5_500, 8_000, transition(Dissolve, 40)),
    ];
    let clips: Vec<SequenceClip> = windows
        .iter()
        .enumerate()
        .map(|(index, &(source, entry, exit, transition))| SequenceClip {
            id: OpId(i64::try_from(index).unwrap() + 1),
            asset_id: AssetId(source),
            source: millis(entry, exit),
            rank: i64::try_from(index).unwrap(),
            entry: transition,
        })
        .collect();
    let entries: Vec<Option<Entry>> = clips.iter().map(|clip| clip.entry).collect();
    let map = SequenceMap::new(&clips, |asset| maps.get(usize::try_from(asset.0).ok()?));
    for (num, den) in [(30, 1), (25, 1), (30000, 1001)] {
        let rate = FrameRate::new(num, den).unwrap();
        let sources: Vec<Source<'_>> = (0..3)
            .map(|index| Source {
                path: &paths[index],
                rate: natives[index],
                frames: rate.round_to_frame(durations[index]),
                width: sizes[index].0,
                height: sizes[index].1,
                audio_channels: channels[index],
                audio_rate: 48_000,
                start_frame: if index == 1 {
                    3600 * ae_interop::timecode_base(rate)
                } else {
                    0
                },
            })
            .collect();
        // The events and the transitions as the app writes them.
        let within: Vec<(usize, TimeMap)> = clips
            .iter()
            .map(|clip| {
                let source = usize::try_from(clip.asset_id.0).unwrap();
                (source, maps[source].within(clip.source))
            })
            .collect();
        let clip_maps: Vec<(usize, &TimeMap)> =
            within.iter().map(|(source, map)| (*source, map)).collect();
        let events = sequence_events(&clip_maps, rate);
        let kept: Vec<Vec<FrameSpan>> = within
            .iter()
            .map(|(_, map)| map.kept_frames(rate))
            .collect();
        let frames: Vec<i64> = kept
            .iter()
            .map(|spans| spans.iter().map(|span| span.end - span.start).sum())
            .collect();
        let mut first_event = 0;
        let mut written = Vec::new();
        for (window, spans) in transition_windows(&entries, &frames, rate)
            .into_iter()
            .zip(&kept)
        {
            if let Some(window) = window {
                written.push(Transition {
                    event: first_event,
                    kind: window.kind,
                    before: window.before,
                    after: window.after,
                });
            }
            first_event += spans.len();
        }
        let edit = Edit {
            name: "Sequência com transições",
            rate,
            width: 1920,
            height: 1080,
            sources: &sources,
            events: &events,
            transitions: &written,
        };
        let expected = sequence_expected(&map, &maps, &sources, rate);
        let (transitions, dropped) =
            expected_transitions(&entries, &expected, &sources, clips.len(), rate);
        let label = format!("transitions_rate_{num}_{den}");
        assert!(transitions.len() >= 4, "{label}: {transitions:?}");
        assert!(
            transitions.iter().any(|t| t.1 == Black) && transitions.iter().any(|t| t.1 == Dissolve),
            "{label}: both kinds"
        );
        assert!(dropped >= 2, "{label}: the transitions that do not fit");
        if let Err(difference) = compare_sequence(&edit, &expected, &transitions) {
            panic!("{label}: {difference}");
        }
        // Controls: a side moved by one frame, a kind swapped, a transition
        // left out and the one that does not fit put back must all be seen.
        let mut moved = transitions.clone();
        moved[0].2 += 1;
        moved[0].3 -= 1;
        assert!(
            compare_sequence(&edit, &expected, &moved).is_err(),
            "{label}: a side moved"
        );
        let mut swapped = transitions.clone();
        swapped[1].1 = if swapped[1].1 == Black {
            Dissolve
        } else {
            Black
        };
        assert!(
            compare_sequence(&edit, &expected, &swapped).is_err(),
            "{label}: a kind swapped"
        );
        assert!(
            compare_sequence(&edit, &expected, &transitions[1..]).is_err(),
            "{label}: a transition left out"
        );
        assert!(
            compare_sequence(&edit, &expected, &[]).is_err(),
            "{label}: no transition read"
        );
        println!(
            "METRIC s16a6 {label} events={} transitions={} as_cuts={dropped} identical=1 control=1",
            events.len(),
            transitions.len()
        );
    }
}
