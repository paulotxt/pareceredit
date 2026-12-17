//! Music on the timeline (ADR 0019, items 3 to 6): its place stays when the
//! cuts change, pieces do not overlap, and the mix plays the file from its
//! trim with its volume and fades, decoded by FFmpeg from a path with
//! accents.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use ae_core::media::{MediaFlags, MediaInfo};
use ae_core::ops::{Anchor, OpId, OpKind, OpState, Operation, Origin, SourceRange};
use ae_core::project::MediaAsset;
use ae_core::time::Micros;
use ae_store::{Change, NewAsset, ProjectStore};
use ae_tracks::mix::MusicBed;
use ae_tracks::music::{
    add_music, clips, delete_music, set_music_span, set_music_volume, MusicClip, MusicParams,
};
use ae_tracks::{probe_file, FileRef, TracksError};

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("músicas ação")
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn ffmpeg(args: &[&str]) {
    let status = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(args)
        .status()
        .unwrap();
    assert!(status.success(), "ffmpeg {args:?}");
}

/// A stereo sine of `seconds` at 220 Hz, as 32-bit float WAV.
fn sine(dir: &Path, name: &str, seconds: u32) -> PathBuf {
    let path = dir.join(name);
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        &format!("sine=frequency=220:sample_rate=48000:duration={seconds}"),
        "-ac",
        "2",
        "-c:a",
        "pcm_f32le",
        path.to_str().unwrap(),
    ]);
    path
}

/// Every sample of `path` (interleaved stereo at 48 kHz).
fn samples(path: &Path) -> Vec<f32> {
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(path)
        .args(["-f", "f32le", "-ar", "48000", "-ac", "2", "-"])
        .output()
        .unwrap();
    output
        .stdout
        .chunks_exact(4)
        .map(|bytes| f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
        .collect()
}

fn project(dir: &Path) -> (ProjectStore, MediaAsset) {
    let store = ProjectStore::create(&dir.join("ação.autoedit"), "Música", "test").unwrap();
    let info = MediaInfo {
        container: "mp4".into(),
        duration: Micros(60_000_000),
        start_time: Micros::ZERO,
        size_bytes: 1,
        video: None,
        audio: Vec::new(),
    };
    let asset = store
        .add_asset(NewAsset {
            original_path: "C:\\vídeos\\fala.mp4",
            fast_hash: "hash",
            probe: &info,
            flags: MediaFlags::default(),
        })
        .unwrap();
    (store, asset)
}

fn song(seconds: i64) -> FileRef {
    FileRef {
        path: "C:\\músicas\\trilha.mp3".into(),
        fast_hash: "hash".into(),
        duration_us: seconds * 1_000_000,
        has_audio: true,
        image: false,
        width: 0,
        height: 0,
    }
}

fn music_of(store: &ProjectStore, asset: &MediaAsset) -> Vec<MusicClip> {
    clips(&store.operations(Some(asset.id)).unwrap()).unwrap()
}

#[test]
fn music_stays_on_the_timeline_when_the_cuts_change() {
    let dir = scratch("cortes");
    let (mut store, asset) = project(&dir);
    add_music(&mut store, &asset, song(20), None, 2_000_000).unwrap();
    let cut = Operation {
        id: OpId(0),
        kind: OpKind::Cut,
        anchor: Anchor::Source {
            asset_id: asset.id,
            at: Micros::ZERO,
        },
        range: SourceRange::new(Micros::ZERO, Micros(1_000_000)),
        params: serde_json::Value::Null,
        origin: Origin::Manual,
        state: OpState::Accepted,
        pinned: true,
        confidence: None,
        revision: 0,
    };
    store
        .apply("cuts.range", vec![Change::Insert { op: cut }])
        .unwrap();
    let music = music_of(&store, &asset);
    assert_eq!(music.len(), 1);
    assert_eq!(
        (music[0].start_us, music[0].end_us),
        (2_000_000, 22_000_000)
    );
    // The cuts read only the cut: the music is not a cut of the source.
    let (map, gains) = ae_cuts::edits(&store, &asset).unwrap();
    assert_eq!(map.cuts().len(), 1);
    assert!(gains.is_empty());
}

#[test]
fn pieces_of_music_do_not_overlap_and_stay_inside_their_file() {
    let dir = scratch("sobreposicao");
    let (mut store, asset) = project(&dir);
    add_music(&mut store, &asset, song(20), None, 0).unwrap();
    assert!(matches!(
        add_music(&mut store, &asset, song(20), None, 10_000_000),
        Err(TracksError::Overlap)
    ));
    add_music(&mut store, &asset, song(20), None, 20_000_000).unwrap();
    let [first, second] = music_of(&store, &asset).try_into().unwrap();
    assert!(matches!(
        set_music_span(&mut store, &asset, first.op, 0, 25_000_000, 0),
        Err(TracksError::Invalid(_))
    ));
    // Trimming 5 s off the start of the first piece.
    set_music_span(
        &mut store, &asset, first.op, 5_000_000, 20_000_000, 5_000_000,
    )
    .unwrap();
    assert!(matches!(
        set_music_span(&mut store, &asset, second.op, 19_000_000, 30_000_000, 0),
        Err(TracksError::Overlap)
    ));
    set_music_volume(&mut store, &asset, second.op, 50.0).unwrap();
    let [first, second] = music_of(&store, &asset).try_into().unwrap();
    assert_eq!(
        (first.start_us, first.params.trim_us),
        (5_000_000, 5_000_000)
    );
    assert_eq!(second.params.volume_db, 6.0);
    let undone = store.undo().unwrap();
    assert!(undone.is_some());
}

#[test]
fn the_mix_plays_the_file_from_its_trim_with_its_volume_and_fades() {
    let dir = scratch("mistura");
    let path = sine(&dir, "trilha de ação.wav", 8);
    let added = probe_file(Path::new("ffprobe"), &path).unwrap();
    assert!(added.file.has_audio && !added.file.image);
    assert_eq!(added.file.duration_us, 8_000_000);
    let clip = MusicClip {
        op: OpId(1),
        start_us: 1_000_000,
        end_us: 4_000_000,
        params: MusicParams {
            file: added.file,
            trim_us: 2_000_000,
            volume_db: -6.0,
            fade_in_ms: 200,
            fade_out_ms: 0,
            ducked: true,
            beats: None,
        },
    };
    let clips = [clip.clone()];
    let total = 5 * 48_000;
    let render = |chunk: usize| {
        let mut bed = MusicBed::new(Path::new("ffmpeg"), &clips, &[]).unwrap();
        let mut out = vec![0.0f32; total * 2];
        let mut first = 0;
        while first < total {
            let length = chunk.min(total - first);
            bed.add(first as i64, &mut out[first * 2..(first + length) * 2])
                .unwrap();
            first += length;
        }
        out
    };
    let whole = render(total);
    // Blocks that do not fall on any edge give the same samples.
    assert_eq!(render(4801), whole);
    let file = samples(&path);
    let gain = 10f32.powf(-6.0 / 20.0);
    for frame in 0..total {
        let value = whole[frame * 2];
        let t = frame as f64 / 48_000.0;
        if !(1.0..4.0).contains(&t) {
            assert_eq!(value, 0.0, "frame {frame} is outside the piece");
        } else if (1.2..3.99).contains(&t) {
            let expected = file[(frame - 48_000 + 96_000) * 2] * gain;
            assert!(
                (value - expected).abs() < 1e-5,
                "frame {frame}: {value} instead of {expected}"
            );
        }
    }
    // The fade in starts from silence; the edge fade ends in silence.
    assert!(whole[48_000 * 2].abs() < 1e-6);
    assert!(whole[(4 * 48_000 - 1) * 2].abs() < 1e-3);
}

#[test]
fn a_missing_or_changed_file_is_an_error_that_names_it() {
    let dir = scratch("ausente");
    let path = sine(&dir, "trilha.wav", 2);
    let file = probe_file(Path::new("ffprobe"), &path).unwrap().file;
    let clip = |file: FileRef| MusicClip {
        op: OpId(1),
        start_us: 0,
        end_us: 1_000_000,
        params: MusicParams {
            file,
            trim_us: 0,
            volume_db: 0.0,
            fade_in_ms: 0,
            fade_out_ms: 0,
            ducked: false,
            beats: None,
        },
    };
    let changed = [clip(FileRef {
        fast_hash: "other".into(),
        ..file.clone()
    })];
    match MusicBed::new(Path::new("ffmpeg"), &changed, &[]) {
        Err(error @ TracksError::ChangedFile(_)) => {
            assert!(error.to_string().contains("trilha.wav"))
        }
        other => panic!("{:?}", other.err()),
    }
    std::fs::remove_file(&path).unwrap();
    let missing = [clip(file)];
    match MusicBed::new(Path::new("ffmpeg"), &missing, &[]) {
        Err(error @ TracksError::MissingFile(_)) => {
            assert!(error.to_string().contains("trilha.wav"))
        }
        other => panic!("{:?}", other.err()),
    }
}

#[test]
fn a_picture_is_an_image_and_a_song_is_not() {
    let dir = scratch("imagem");
    let logo = dir.join("logo ação.png");
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "color=c=red:s=64x32",
        "-frames:v",
        "1",
        logo.to_str().unwrap(),
    ]);
    let file = probe_file(Path::new("ffprobe"), &logo).unwrap().file;
    assert!(file.image && !file.has_audio);
    assert_eq!((file.width, file.height, file.duration_us), (64, 32, 0));
}

#[test]
fn ducking_settings_and_region_adjustments_are_commands_that_follow_the_speech() {
    use ae_core::timemap::TimeMap;
    use ae_tracks::ducking::{
        adjust_region, adjustments, regions, set_ducking, settings, DuckingParams, RegionChoice,
    };

    let dir = scratch("ajustes");
    let (mut store, asset) = project(&dir);
    assert_eq!(settings(&[]).unwrap(), DuckingParams::default());
    let deeper = DuckingParams {
        depth_db: 20.0,
        ..DuckingParams::default()
    };
    set_ducking(&mut store, &asset, deeper).unwrap();
    // A second change updates the same operation.
    set_ducking(
        &mut store,
        &asset,
        DuckingParams {
            attack_ms: 400,
            ..deeper
        },
    )
    .unwrap();
    assert!(matches!(
        set_ducking(
            &mut store,
            &asset,
            DuckingParams {
                depth_db: 3.0,
                ..deeper
            }
        ),
        Err(TracksError::Invalid(_))
    ));
    adjust_region(&mut store, &asset, 20_000_000, Some(RegionChoice::Off)).unwrap();
    let operations = store.operations(Some(asset.id)).unwrap();
    let ducking: Vec<_> = operations
        .iter()
        .filter(|op| op.kind == OpKind::Ducking)
        .collect();
    assert_eq!(ducking.len(), 2);
    let params = settings(&operations).unwrap();
    assert_eq!((params.depth_db, params.attack_ms), (20.0, 400));
    let adjusted = adjustments(&operations).unwrap();
    assert_eq!(adjusted, [(20_000_000, RegionChoice::Off)]);

    // The adjustment follows its speech when a cut moves it.
    let ms = |a: i64, b: i64| SourceRange::new(Micros(a * 1000), Micros(b * 1000));
    let speech = [ms(10_000, 12_000), ms(20_000, 22_000)];
    let map = TimeMap::from_cuts(Micros(60_000_000), &[ms(0, 4000)]);
    let found = regions(&map, &speech, &params, &adjusted);
    assert_eq!((found[0].depth_db, found[1].depth_db), (20.0, 0.0));
    assert_eq!(found[1].speech_start, 16_000_000);

    // Taking the adjustment away is a command too, and undoing brings it back.
    adjust_region(&mut store, &asset, 20_000_000, None).unwrap();
    assert!(adjustments(&store.operations(Some(asset.id)).unwrap())
        .unwrap()
        .is_empty());
    store.undo().unwrap();
    assert_eq!(
        adjustments(&store.operations(Some(asset.id)).unwrap())
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn the_music_of_the_sequence_is_a_track_of_its_own() {
    use ae_tracks::ducking::{set_ducking, settings, DuckingParams};
    use ae_tracks::{sequence_operations, Track};

    let dir = scratch("sequência");
    let (mut store, asset) = project(&dir);
    add_music(&mut store, &asset, song(10), None, 0).unwrap();
    // The music of a video does not take the place of the sequence's.
    add_music(&mut store, Track::Sequence, song(10), None, 0).unwrap();
    assert!(matches!(
        add_music(&mut store, Track::Sequence, song(10), None, 5_000_000),
        Err(TracksError::Overlap)
    ));

    let of_sequence = sequence_operations(&store).unwrap();
    assert_eq!(of_sequence.len(), 1);
    let piece = &of_sequence[0];
    assert!(matches!(piece.anchor, Anchor::Sequence { at } if at == Micros::ZERO));
    assert_eq!(piece.anchor.asset_id(), None);
    // A video reads only its own music, and its commands miss the other.
    assert_eq!(
        clips(&store.operations(Some(asset.id)).unwrap())
            .unwrap()
            .len(),
        1
    );
    assert!(matches!(
        set_music_volume(&mut store, &asset, piece.id, -6.0),
        Err(TracksError::NotThisKind(_))
    ));

    set_music_volume(&mut store, Track::Sequence, piece.id, -6.0).unwrap();
    set_music_span(
        &mut store,
        Track::Sequence,
        piece.id,
        2_000_000,
        8_000_000,
        0,
    )
    .unwrap();
    let moved = clips(&sequence_operations(&store).unwrap()).unwrap();
    assert_eq!((moved[0].start_us, moved[0].end_us), (2_000_000, 8_000_000));
    assert_eq!(moved[0].params.volume_db, -6.0);
    assert!(matches!(
        sequence_operations(&store).unwrap()[0].anchor,
        Anchor::Sequence { at } if at == Micros(2_000_000)
    ));

    // Its ducking settings are its own too.
    let off = DuckingParams {
        enabled: false,
        ..DuckingParams::default()
    };
    set_ducking(&mut store, Track::Sequence, off).unwrap();
    assert_eq!(
        settings(&sequence_operations(&store).unwrap()).unwrap(),
        off
    );
    assert_eq!(
        settings(&store.operations(Some(asset.id)).unwrap()).unwrap(),
        DuckingParams::default()
    );

    delete_music(&mut store, Track::Sequence, piece.id).unwrap();
    assert!(clips(&sequence_operations(&store).unwrap())
        .unwrap()
        .is_empty());
}
