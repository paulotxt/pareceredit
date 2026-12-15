//! S10-A1 (ADR 0022, item 25): each interchange file is read back by a
//! parser that shares no code with the writers, and the cuts it describes
//! must be identical, frame by frame, to `TimeMap::kept_frames`.
//!
//! FCPXML and xmeml are read with `quick-xml`; the EDL by the small parser
//! below. The comparison is also run against a list with one cut moved by
//! one frame, and must catch it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use ae_core::ops::{OpState, SourceRange};
use ae_core::project::AssetId;
use ae_core::time::{FrameRate, Micros};
use ae_core::timemap::{FrameSpan, TimeMap};
use ae_cuts::{accepted_cuts, suggest, CutInput, CutParams, Intensity};
use ae_interop::{write, Format, Program};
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
}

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
    let format = find("fcpxml/resources/format");
    let frame = fcpxml_seconds(attribute(&format.1, "frameDuration").unwrap());
    let asset = find("fcpxml/resources/asset");
    let media = find("fcpxml/resources/asset/media-rep");
    find("fcpxml/library/event/project/sequence/spine");
    assert_eq!(attribute(&asset.1, "format"), attribute(&format.1, "id"));
    let video: Vec<Event4> = elements
        .iter()
        .filter(|(path, _, _)| path == "fcpxml/library/event/project/sequence/spine/asset-clip")
        .map(|(_, attributes, _)| {
            assert_eq!(attribute(attributes, "ref"), attribute(&asset.1, "id"));
            let offset = fcpxml_frames(attribute(attributes, "offset").unwrap(), frame);
            let start = fcpxml_frames(attribute(attributes, "start").unwrap(), frame);
            let duration = fcpxml_frames(attribute(attributes, "duration").unwrap(), frame);
            (start, start + duration, offset, offset + duration)
        })
        .collect();
    let sequence = find("fcpxml/library/event/project/sequence");
    let total = fcpxml_frames(attribute(&sequence.1, "duration").unwrap(), frame);
    assert_eq!(total, video.last().map_or(0, |event| event.3));
    // The clips of the spine carry their sound with them.
    let audio = match attribute(&asset.1, "hasAudio") {
        Some("1") => vec![video.clone()],
        _ => Vec::new(),
    };
    ReadBack {
        audio,
        video,
        url: attribute(&media.1, "src").map(str::to_owned),
    }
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
    let text = |path: &str| -> Vec<i64> {
        elements
            .iter()
            .filter(|(found, _, _)| found == path)
            .map(|(_, _, text)| text.trim().parse().unwrap())
            .collect()
    };
    // `in` and `out` count from the first frame of the media; its timecode
    // says which frame number that is, as an editor reads it.
    let media_start: i64 = elements
        .iter()
        .find(|(path, _, _)| path.ends_with("/clipitem/file/timecode/frame"))
        .map_or(0, |(_, _, text)| text.trim().parse().unwrap());
    let events = |track: &str| -> Vec<Event4> {
        let at = |field: &str| text(&format!("{track}/clipitem/{field}"));
        let (starts, ends, ins, outs) = (at("start"), at("end"), at("in"), at("out"));
        assert!(starts.len() == ends.len() && ins.len() == outs.len() && ins.len() == starts.len());
        (0..starts.len())
            .map(|index| {
                (
                    media_start + ins[index],
                    media_start + outs[index],
                    starts[index],
                    ends[index],
                )
            })
            .collect()
    };
    // Every track's clip items, in order: split by counting the tracks.
    let tracks = |kind: &str| -> Vec<Vec<Event4>> {
        let path = format!("xmeml/sequence/media/{kind}/track");
        let count = elements
            .iter()
            .filter(|(found, _, _)| *found == path)
            .count();
        let all = events(&path);
        if count == 0 {
            return Vec::new();
        }
        let per_track = all.len() / count;
        all.chunks(per_track.max(1))
            .map(<[Event4]>::to_vec)
            .collect()
    };
    let video = tracks("video");
    assert_eq!(video.len(), 1, "one picture track");
    let url = elements
        .iter()
        .find(|(path, _, _)| path.ends_with("/file/pathurl"))
        .map(|(_, _, text)| text.clone());
    ReadBack {
        video: video.into_iter().next().unwrap_or_default(),
        audio: tracks("audio"),
        url,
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

fn read_edl(edl: &str, base: i64) -> (ReadBack, Vec<String>) {
    let mut lines = edl.lines();
    assert!(lines.next().unwrap().starts_with("TITLE: "));
    assert_eq!(lines.next(), Some("FCM: NON-DROP FRAME"));
    let mut events = Vec::new();
    let mut clips = Vec::new();
    let mut channels = Vec::new();
    for line in lines {
        if let Some(name) = line.strip_prefix("* FROM CLIP NAME: ") {
            clips.push(name.to_owned());
            continue;
        }
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.is_empty() {
            continue;
        }
        assert_eq!(fields.len(), 8, "event line: {line}");
        assert_eq!(
            fields[0].parse::<usize>().unwrap(),
            events.len() + 1,
            "events in order"
        );
        assert_eq!(fields[3], "C", "cuts only");
        channels.push(fields[2].to_owned());
        let at = |index: usize| edl_frames(fields[index], base);
        events.push((at(4), at(5), at(6), at(7)));
    }
    assert_eq!(clips.len(), events.len(), "a clip name per event");
    let sound = channels.iter().all(|channel| channel == "B");
    (
        ReadBack {
            audio: if sound {
                vec![events.clone()]
            } else {
                Vec::new()
            },
            video: events,
            url: None,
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
