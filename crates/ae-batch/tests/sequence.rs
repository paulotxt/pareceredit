//! The export of the sequence (ADR 0025, item 14): one segment per clip,
//! brought to the format of the sequence, joined by copy; the work folder
//! leaves no trace, whatever the end; a source is never overwritten.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use ae_batch::{export_sequence, set_sequence_format, Environment, SequenceFormat};
use ae_core::project::MediaAsset;
use ae_core::time::Micros;
use ae_effects::Catalog;
use ae_export::{ExportPreset, ExportSettings};
use ae_media::{available_h264_encoders, classify, probe};
use ae_store::{fast_hash, NewAsset, ProjectStore};
use ae_tasks::CancelToken;
use ae_transcribe::ModelStore;

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("sequência exportada")
        .join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn require_h264() -> bool {
    if available_h264_encoders(Path::new("ffmpeg")).is_empty() {
        // The acceptance run sets it: there a skip would count as a pass.
        assert!(
            std::env::var_os("AE_REQUIRE_H264").is_none(),
            "no H.264 encoder available, and AE_REQUIRE_H264 asks for a real export"
        );
        eprintln!("skipped: no H.264 encoder available");
        return false;
    }
    true
}

/// A video of `seconds` with sound, imported into `store`.
fn import(
    store: &mut ProjectStore,
    path: &Path,
    size: &str,
    rate: u32,
    seconds: u32,
) -> MediaAsset {
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args(["-f", "lavfi", "-i"])
        .arg(format!("testsrc2=size={size}:rate={rate}"))
        .args(["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"])
        .args(["-t", &seconds.to_string()])
        .args(["-c:v", "mpeg4", "-q:v", "4", "-c:a", "aac"])
        .arg(path)
        .status()
        .unwrap();
    assert!(status.success());
    let info = probe(Path::new("ffprobe"), path).unwrap();
    let flags = classify(&info, path);
    store
        .add_asset(NewAsset {
            original_path: &path.to_string_lossy(),
            fast_hash: &fast_hash(path).unwrap(),
            probe: &info,
            flags,
        })
        .unwrap()
}

/// A 16:9 video at 25 fps, then a 9:16 one at 30 fps, both whole.
fn project(dir: &Path) -> (ProjectStore, Vec<PathBuf>) {
    let mut store =
        ProjectStore::create(&dir.join("projeto.autoedit"), "Sequência", "test").unwrap();
    let wide = dir.join("aula ação 16x9.mp4");
    let tall = dir.join("aula 9x16.mp4");
    import(&mut store, &wide, "640x360", 25, 3);
    import(&mut store, &tall, "360x640", 30, 2);
    ae_sequence::assemble(&mut store).unwrap();
    (store, vec![wide, tall])
}

fn run(
    dir: &Path,
    store: &ProjectStore,
    output: &Path,
    cancel: &CancelToken,
) -> Result<ae_batch::SequenceExported, ae_batch::BatchError> {
    let encoders = available_h264_encoders(Path::new("ffmpeg"));
    let models = ModelStore::new(dir.join("modelos"));
    let sounds = Catalog::load(&dir.join("biblioteca"), &dir.join("importados")).unwrap();
    let env = Environment {
        ffmpeg: Path::new("ffmpeg"),
        ffprobe: Path::new("ffprobe"),
        cache: &dir.join("cache"),
        models: &models,
        fonts: &[],
        encoders: &encoders,
        use_gpu: false,
        sounds: &sounds,
        luts: &dir.join("luts"),
    };
    export_sequence(
        store,
        output,
        ExportSettings {
            preset: ExportPreset::Original,
            ..ExportSettings::default()
        },
        &env,
        cancel,
        |_| {},
    )
}

/// The sound library of a test, empty.
fn sounds(dir: &Path) -> Catalog {
    Catalog::load(&dir.join("biblioteca"), &dir.join("importados")).unwrap()
}

#[test]
fn the_preview_of_the_sequence_reads_each_clip_as_the_export_does() {
    let dir = scratch("prévia da sequência");
    let (store, _) = project(&dir);
    let cache = dir.join("cache");

    let preview =
        ae_batch::sequence_preview(&store, &sounds(&dir), &cache, ExportPreset::Original).unwrap();
    let export = ae_batch::read_sequence_edits(&store, &sounds(&dir), &cache).unwrap();
    assert_eq!(preview.size, (640, 360));
    let ids: Vec<_> = ae_sequence::Sequence::read(&store)
        .unwrap()
        .clips
        .iter()
        .map(|clip| clip.id)
        .collect();
    assert_eq!(
        preview
            .clips
            .iter()
            .map(|clip| clip.clip_id)
            .collect::<Vec<_>>(),
        ids
    );
    // The Vertical preset makes the sequence 9:16, as its export.
    let vertical =
        ae_batch::sequence_preview(&store, &sounds(&dir), &cache, ExportPreset::Vertical).unwrap();
    assert_eq!(vertical.size, (1080, 1920));

    // The format of the first clip: 640 x 360 at 25 fps, the grid of every
    // clip.
    assert_eq!(preview.rate, ae_core::time::FrameRate::new(25, 1).unwrap());
    assert_eq!(preview.clips.len(), 2);
    let starts: Vec<i64> = preview.clips.iter().map(|clip| clip.start_us).collect();
    assert_eq!(starts, [0, 3_000_000]);
    // On the grid: the export starts each clip there too.
    let export_at: Vec<i64> = preview.clips.iter().map(|clip| clip.export_at_us).collect();
    assert_eq!(export_at, [0, 3_000_000]);
    for (clip, (asset, edits)) in preview.clips.iter().zip(&export.clips) {
        assert_eq!(clip.asset.id, asset.id);
        assert_eq!(format!("{:?}", clip.edits), format!("{edits:?}"));
    }
    // 3 s and 2 s at 25 fps, the 30 fps video included.
    let frames: Vec<i64> = preview
        .clips
        .iter()
        .map(|clip| {
            clip.kept_frames
                .iter()
                .map(|span| span.end - span.start)
                .sum()
        })
        .collect();
    assert_eq!(frames, [75, 50]);
    assert!(preview.music.is_empty() && preview.regions.is_empty());
}

#[test]
fn the_preview_plays_music_over_a_video_not_analysed_and_names_it() {
    let dir = scratch("prévia sem análise");
    let (mut store, _) = project(&dir);
    let tone = dir.join("tom.wav");
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args([
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=2",
        ])
        .arg(&tone)
        .status()
        .unwrap();
    assert!(status.success());
    let added = ae_tracks::probe_file(Path::new("ffprobe"), &tone).unwrap();
    ae_tracks::music::add_music(&mut store, ae_tracks::Track::Sequence, added.file, None, 0)
        .unwrap();

    let preview = ae_batch::sequence_preview(
        &store,
        &sounds(&dir),
        &dir.join("cache"),
        ExportPreset::Original,
    )
    .unwrap();

    assert_eq!(preview.music.len(), 1);
    assert_eq!(
        preview.not_analysed,
        ["aula ação 16x9.mp4", "aula 9x16.mp4"]
    );
    assert!(preview.regions.is_empty());
}

#[test]
fn the_preview_puts_the_music_on_the_clock_of_the_export() {
    let dir = scratch("prévia no relógio da exportação");
    let (mut store, _) = project(&dir);
    // The first clip off the grid of 25 fps: 1.01 s, while the export gives
    // it whole frames (ADR 0027, item 9a).
    let first = ae_sequence::Sequence::read(&store).unwrap().clips[0].id;
    ae_sequence::trim(
        &mut store,
        first,
        ae_core::ops::SourceRange::new(Micros(0), Micros(1_010_000)),
    )
    .unwrap();
    let tone = dir.join("tom.wav");
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("sine=frequency=440:sample_rate=48000:duration=1")
        .arg(&tone)
        .status()
        .unwrap();
    assert!(status.success());
    let added = ae_tracks::probe_file(Path::new("ffprobe"), &tone).unwrap();
    // On the second clip, half a second after its start on the timeline.
    ae_tracks::music::add_music(
        &mut store,
        ae_tracks::Track::Sequence,
        added.file,
        None,
        1_510_000,
    )
    .unwrap();

    let preview = ae_batch::sequence_preview(
        &store,
        &sounds(&dir),
        &dir.join("cache"),
        ExportPreset::Original,
    )
    .unwrap();
    let kept: i64 = preview.clips[0]
        .kept_frames
        .iter()
        .map(|span| span.end - span.start)
        .sum();
    assert_eq!(preview.clips[0].export_at_us, 0);
    assert_eq!(preview.clips[1].start_us, 1_010_000);
    // The second clip starts after the whole frames of the first.
    assert_eq!(preview.clips[1].export_at_us, kept * 40_000);
    assert_ne!(preview.clips[1].export_at_us, preview.clips[1].start_us);
    // The music moves with the clip it falls in.
    let shift = preview.clips[1].export_at_us - preview.clips[1].start_us;
    assert_eq!(preview.music.len(), 1);
    assert_eq!(preview.music[0].start_us, 1_510_000 + shift);
}

/// Frames of the video of `path`, counted by decoding.
fn frames(path: &Path) -> u64 {
    let output = Command::new("ffprobe")
        .args(["-v", "error", "-count_frames", "-select_streams", "v:0"])
        .args(["-show_entries", "stream=nb_read_frames", "-of", "csv=p=0"])
        .arg(path)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .unwrap()
}

/// The work folders the export left in the cache.
fn work_left(dir: &Path) -> usize {
    std::fs::read_dir(dir.join("cache").join("sequence-export"))
        .map(|entries| entries.count())
        .unwrap_or(0)
}

#[test]
fn the_sequence_takes_the_format_of_its_first_clip_and_leaves_no_work_behind() {
    if !require_h264() {
        return;
    }
    let dir = scratch("formato do primeiro clipe");
    let (store, sources) = project(&dir);
    let hashes: Vec<String> = sources
        .iter()
        .map(|path| fast_hash(path).unwrap())
        .collect();
    let output = dir.join("sequência.mp4");

    let exported = run(&dir, &store, &output, &CancelToken::new()).unwrap();

    assert_eq!(exported.segments, 2);
    let video = probe(Path::new("ffprobe"), &output).unwrap().video.unwrap();
    assert_eq!((video.width, video.height), (640, 360));
    // 3 s and 2 s at the 25 fps of the first clip.
    assert_eq!(frames(&output), 125);
    assert_eq!(work_left(&dir), 0);
    let after: Vec<String> = sources
        .iter()
        .map(|path| fast_hash(path).unwrap())
        .collect();
    assert_eq!(after, hashes);
}

#[test]
fn a_format_chosen_for_the_sequence_is_the_one_of_the_file() {
    if !require_h264() {
        return;
    }
    let dir = scratch("formato escolhido");
    let (store, _) = project(&dir);
    set_sequence_format(
        &store,
        Some(SequenceFormat {
            width: 360,
            height: 640,
            frame_rate: (30, 1),
        }),
    )
    .unwrap();
    let output = dir.join("vertical.mp4");

    run(&dir, &store, &output, &CancelToken::new()).unwrap();

    let video = probe(Path::new("ffprobe"), &output).unwrap().video.unwrap();
    assert_eq!((video.width, video.height), (360, 640));
    assert_eq!(frames(&output), 150);
}

#[test]
fn a_cancelled_export_writes_nothing_and_leaves_no_work_behind() {
    if !require_h264() {
        return;
    }
    let dir = scratch("cancelada");
    let (store, _) = project(&dir);
    let output = dir.join("cancelada.mp4");
    let cancel = CancelToken::new();
    cancel.cancel();

    assert!(run(&dir, &store, &output, &cancel).is_err());
    assert!(!output.exists());
    assert_eq!(work_left(&dir), 0);
}

#[test]
fn the_sequence_never_overwrites_one_of_its_sources() {
    let dir = scratch("sobre a fonte");
    let (store, sources) = project(&dir);
    let hash = fast_hash(&sources[1]).unwrap();

    let refused = run(&dir, &store, &sources[1], &CancelToken::new());

    assert!(matches!(
        refused,
        Err(ae_batch::BatchError::Export(
            ae_export::ExportError::WouldOverwriteSource
        ))
    ));
    assert_eq!(fast_hash(&sources[1]).unwrap(), hash);
}

/// The export of the sequence over `target` is refused and leaves it as it
/// was.
fn refused_over(dir: &Path, store: &ProjectStore, target: &Path) {
    let hash = fast_hash(target).unwrap();
    let refused = run(dir, store, target, &CancelToken::new());
    assert!(
        matches!(
            refused,
            Err(ae_batch::BatchError::Export(
                ae_export::ExportError::WouldOverwriteSource
            ))
        ),
        "{refused:?}"
    );
    assert_eq!(fast_hash(target).unwrap(), hash);
    assert_eq!(work_left(dir), 0);
}

/// A sound file of `seconds`, for the tests that only need it to exist.
fn tone(path: &Path, seconds: u32) {
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!(
            "sine=frequency=440:sample_rate=48000:duration={seconds}"
        ))
        .arg(path)
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn the_sequence_never_overwrites_its_music_its_bumpers_or_an_external_sound() {
    // The music of the sequence.
    let dir = scratch("sobre a música");
    let (mut store, _) = project(&dir);
    let song = dir.join("trilha ação.wav");
    tone(&song, 2);
    let added = ae_tracks::probe_file(Path::new("ffprobe"), &song).unwrap();
    let applied =
        ae_tracks::music::add_music(&mut store, ae_tracks::Track::Sequence, added.file, None, 0)
            .unwrap();
    let Some(ae_store::Change::Insert { op }) = applied.changes.first() else {
        panic!("{:?}", applied.changes);
    };
    // Not ducked: the videos of this project are not analysed.
    ae_tracks::music::set_music_ducked(&mut store, ae_tracks::Track::Sequence, op.id, false)
        .unwrap();
    refused_over(&dir, &store, &song);

    // The opener of the brand kit of the first clip.
    let dir = scratch("sobre a vinheta");
    let (mut store, _) = project(&dir);
    let bumper = dir.join("vinheta.mp4");
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args(["-f", "lavfi", "-i", "testsrc2=s=320x240:r=30:d=1"])
        .args(["-f", "lavfi", "-i", "sine=frequency=880:duration=1"])
        .args(["-shortest", "-pix_fmt", "yuv420p"])
        .arg(&bumper)
        .status()
        .unwrap();
    assert!(status.success());
    let kits = ae_brand::Kits::new(dir.join("marcas"));
    let kit = kits.create("Marca").unwrap();
    let ffprobe = Path::new("ffprobe");
    kits.import(ffprobe, &kit.id, ae_brand::KitFile::Intro, &bumper)
        .unwrap();
    let first = store.assets().unwrap().remove(0);
    ae_brand::apply_kit(&mut store, &first, &kits, ffprobe, &kit.id).unwrap();
    let brand = ae_brand::brand_of(&store.operations(Some(first.id)).unwrap())
        .unwrap()
        .unwrap();
    let opener = PathBuf::from(&brand.intro.as_ref().unwrap().path);
    refused_over(&dir, &store, &opener);

    // The sound of an external recorder of the second clip.
    let dir = scratch("sobre o gravador");
    let (mut store, _) = project(&dir);
    let lapel = dir.join("lapela ação.wav");
    tone(&lapel, 2);
    let second = store.assets().unwrap().remove(1);
    ae_audio::set_external(
        &mut store,
        &second,
        &ae_audio::ExternalSound {
            path: lapel.clone(),
            stream: 0,
            offset_us: 0,
            peak: 0.5,
            ratio: 10.0,
        },
    )
    .unwrap();
    refused_over(&dir, &store, &lapel);

    // The music and an overlay of the video of the second clip (ADR 0029,
    // item 8).
    let dir = scratch("sobre a música do vídeo");
    let (mut store, _) = project(&dir);
    let song = dir.join("trilha do vídeo.wav");
    tone(&song, 2);
    let second = store.assets().unwrap().remove(1);
    let added = ae_tracks::probe_file(Path::new("ffprobe"), &song).unwrap();
    let applied = ae_tracks::music::add_music(&mut store, &second, added.file, None, 0).unwrap();
    let Some(ae_store::Change::Insert { op }) = applied.changes.first() else {
        panic!("{:?}", applied.changes);
    };
    ae_tracks::music::set_music_ducked(&mut store, &second, op.id, false).unwrap();
    refused_over(&dir, &store, &song);

    let dir = scratch("sobre a sobreposição do vídeo");
    let (mut store, _) = project(&dir);
    let logo = dir.join("logo ação.png");
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args(["-f", "lavfi", "-i", "color=c=red:s=64x64", "-frames:v", "1"])
        .arg(&logo)
        .status()
        .unwrap();
    assert!(status.success());
    let second = store.assets().unwrap().remove(1);
    let added = ae_tracks::probe_file(Path::new("ffprobe"), &logo).unwrap();
    ae_tracks::overlay::add_overlay(&mut store, &second, added.file, 0).unwrap();
    refused_over(&dir, &store, &logo);
}

#[test]
fn a_clip_with_colour_joins_one_without_and_keeps_the_marks_of_its_source() {
    if !require_h264() {
        return;
    }
    let dir = scratch("cor num clipe");
    let (mut store, _) = project(&dir);
    // The colour chain marked its pixels BT.709, and the sources say
    // nothing: every segment must carry the same description, or the join
    // by copy refuses them (S14-A3).
    let tall = store.assets().unwrap().pop().unwrap();
    ae_frame::colour::set_colour(
        &mut store,
        &tall,
        Some(ae_frame::ColourParams {
            exposure: 0.5,
            ..Default::default()
        }),
    )
    .unwrap();
    let output = dir.join("sequência com cor.mp4");

    let exported = run(&dir, &store, &output, &CancelToken::new()).unwrap();

    assert_eq!(exported.segments, 2);
    assert_eq!(frames(&output), 125);
    let video = probe(Path::new("ffprobe"), &output).unwrap().video.unwrap();
    assert_eq!(video.color_space, None);
    assert_eq!(video.color_range, None);
    assert_eq!(work_left(&dir), 0);
}

#[test]
fn the_opener_and_the_closer_of_the_first_clip_go_in_once_each() {
    if !require_h264() {
        return;
    }
    let dir = scratch("vinhetas");
    let (mut store, _) = project(&dir);
    // A 2 s opener at another size and rate: it is brought to the sequence too.
    let bumper = dir.join("vinheta ação.mp4");
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args(["-f", "lavfi", "-i", "testsrc2=s=320x240:r=30:d=2"])
        .args(["-f", "lavfi", "-i", "sine=frequency=880:duration=2"])
        .args(["-shortest", "-pix_fmt", "yuv420p"])
        .arg(&bumper)
        .status()
        .unwrap();
    assert!(status.success());
    let kits = ae_brand::Kits::new(dir.join("marcas"));
    let kit = kits.create("Marca").unwrap();
    let ffprobe = Path::new("ffprobe");
    kits.import(ffprobe, &kit.id, ae_brand::KitFile::Intro, &bumper)
        .unwrap();
    kits.import(ffprobe, &kit.id, ae_brand::KitFile::Outro, &bumper)
        .unwrap();
    let first = store.assets().unwrap().remove(0);
    ae_brand::apply_kit(&mut store, &first, &kits, ffprobe, &kit.id).unwrap();
    let output = dir.join("com vinhetas.mp4");

    let exported = run(&dir, &store, &output, &CancelToken::new()).unwrap();

    assert_eq!(exported.segments, 4);
    let video = probe(Path::new("ffprobe"), &output).unwrap().video.unwrap();
    assert_eq!((video.width, video.height), (640, 360));
    // 2 s + 3 s + 2 s + 2 s at 25 fps.
    assert_eq!(frames(&output), 225);
    assert_eq!(work_left(&dir), 0);
}

/// Runs the voice activity of `asset` into the cache of `dir`, as the
/// analysis of the app does.
fn analyse(dir: &Path, asset: &MediaAsset) {
    let subject = ae_cuts::subject(asset);
    let pending: Vec<_> = ae_analysis::jobs(
        &dir.join("cache"),
        &subject,
        &ae_analysis::Versions::default(),
    )
    .into_iter()
    .filter(|job| job.kind == ae_core::analysis::AnalysisKind::Vad)
    .collect();
    let source = Path::new(&asset.original_path);
    let sources = ae_analysis::Sources {
        ffmpeg: Path::new("ffmpeg"),
        original: source,
        picture: source,
        duration: asset.probe.duration,
    };
    ae_analysis::run(&pending, &subject, &sources, &CancelToken::new(), |_, _| {}).unwrap();
}

/// RMS level in dB, near `hz` only, of `[start, end)` seconds of `file`:
/// the music, a steady tone, apart from the speech.
fn tone_db(file: &Path, hz: u32, start: f64, end: f64) -> f64 {
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-nostats"])
        // Before the input: as output options, the filter would still see
        // the whole file.
        .args(["-ss", &start.to_string(), "-t", &(end - start).to_string()])
        .arg("-i")
        .arg(file)
        .args([
            "-af",
            &format!(
                "bandpass=f={hz}:width_type=q:w=40,bandpass=f={hz}:width_type=q:w=40,\
                 astats=measure_overall=RMS_level:measure_perchannel=none"
            ),
            "-f",
            "null",
            "-",
        ])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stderr);
    text.lines()
        .filter_map(|line| line.split("RMS level dB:").nth(1))
        .filter_map(|value| value.trim().parse::<f64>().ok())
        .next_back()
        .unwrap()
}

#[test]
fn the_music_of_the_sequence_goes_down_under_the_speech_of_the_next_clip() {
    if !require_h264() {
        return;
    }
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fala-base.mp4");
    if !fixture.is_file() {
        eprintln!("skipped: tests/fixtures is missing (run `cargo xtask fixtures`)");
        return;
    }
    let dir = scratch("música com ducking");
    let mut store = ProjectStore::create(&dir.join("projeto.autoedit"), "Música", "test").unwrap();
    // A first clip with no speech, then the fixture from its first speech.
    let silent = dir.join("silêncio.mp4");
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args(["-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=30"])
        .args(["-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono"])
        .args(["-t", "4", "-c:v", "mpeg4", "-q:v", "4", "-c:a", "aac"])
        .arg(&silent)
        .status()
        .unwrap();
    assert!(status.success());
    let quiet = {
        let info = probe(Path::new("ffprobe"), &silent).unwrap();
        store
            .add_asset(NewAsset {
                original_path: &silent.to_string_lossy(),
                fast_hash: &fast_hash(&silent).unwrap(),
                probe: &info,
                flags: classify(&info, &silent),
            })
            .unwrap()
    };
    let speaking = {
        let info = probe(Path::new("ffprobe"), &fixture).unwrap();
        store
            .add_asset(NewAsset {
                original_path: &fixture.to_string_lossy(),
                fast_hash: &fast_hash(&fixture).unwrap(),
                probe: &info,
                flags: classify(&info, &fixture),
            })
            .unwrap()
    };
    analyse(&dir, &quiet);
    analyse(&dir, &speaking);
    let speech = ae_tracks::ducking::speech_of(&speaking, &dir.join("cache")).unwrap();
    let first = speech
        .iter()
        .find(|range| range.end.0 - range.start.0 >= 1_000_000)
        .expect("the fixture has a sentence of a second");
    let entry = first.start;
    let whole = |asset: &MediaAsset| {
        ae_core::ops::SourceRange::new(ae_core::time::Micros::ZERO, asset.probe.duration)
    };
    ae_sequence::insert(&mut store, &quiet, whole(&quiet), 0).unwrap();
    ae_sequence::insert(
        &mut store,
        &speaking,
        ae_core::ops::SourceRange::new(entry, entry + ae_core::time::Micros::from_secs(3)),
        1,
    )
    .unwrap();
    // One steady tone over the whole sequence, ducked by default.
    let tone = dir.join("tom.wav");
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args([
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=9000:sample_rate=48000:duration=8",
        ])
        .args(["-af", "volume=0.1"])
        .arg(&tone)
        .status()
        .unwrap();
    assert!(status.success());
    let added = ae_tracks::probe_file(Path::new("ffprobe"), &tone).unwrap();
    ae_tracks::music::add_music(&mut store, ae_tracks::Track::Sequence, added.file, None, 0)
        .unwrap();
    let output = dir.join("com música.mp4");

    // The preview plays the same ducking, in sequence time: the region
    // starts going down before the seam at 4 s and is down under the speech.
    let preview = ae_batch::sequence_preview(
        &store,
        &sounds(&dir),
        &dir.join("cache"),
        ExportPreset::Original,
    )
    .unwrap();
    assert!(preview.not_analysed.is_empty());
    let region = preview
        .regions
        .iter()
        .find(|region| region.speech_start >= 3_900_000 && region.speech_start <= 4_100_000)
        .unwrap_or_else(|| panic!("no region at the seam: {:?}", preview.regions));
    assert!(region.attack_start < 4_000_000 && region.speech_end > 4_300_000);

    run(&dir, &store, &output, &CancelToken::new()).unwrap();

    // The speech starts at 4 s, where the second clip starts; the music is
    // down 15 dB from there, and starts going down 250 ms before the seam.
    let up = tone_db(&output, 9000, 1.0, 3.5);
    let down = tone_db(&output, 9000, 4.3, 4.9);
    let going = tone_db(&output, 9000, 3.8, 3.95);
    eprintln!("tone: up {up:.2} dB, going down {going:.2} dB, down {down:.2} dB");
    assert!((12.0..=18.0).contains(&(up - down)), "{up} {down}");
    assert!(up - going > 1.0 && going > down, "{up} {going} {down}");
    assert_eq!(work_left(&dir), 0);

    // The region turned off, held to the speech of the video (ADR 0029,
    // item 17): the music stays up there, in the preview and the export.
    let index = preview
        .regions
        .iter()
        .position(|found| found == region)
        .unwrap();
    assert_eq!(preview.region_assets[index], Some(speaking.id));
    ae_tracks::ducking::adjust_sequence_region(
        &mut store,
        &speaking,
        region.source_at,
        Some(ae_tracks::ducking::RegionChoice::Off),
    )
    .unwrap();
    let preview = ae_batch::sequence_preview(
        &store,
        &sounds(&dir),
        &dir.join("cache"),
        ExportPreset::Original,
    )
    .unwrap();
    let off = &preview.regions[index];
    assert!(off.adjusted && off.depth_db == 0.0, "{off:?}");
    // The settings of the sequence are still read: the other regions keep
    // their depth.
    assert!(preview
        .regions
        .iter()
        .enumerate()
        .all(|(other, found)| other == index || found.depth_db == 15.0));
    let output = dir.join("sem ducking na emenda.mp4");
    run(&dir, &store, &output, &CancelToken::new()).unwrap();
    let up = tone_db(&output, 9000, 1.0, 3.5);
    let kept = tone_db(&output, 9000, 4.3, 4.9);
    eprintln!("tone with the region off: up {up:.2} dB, under the speech {kept:.2} dB");
    assert!((up - kept).abs() < 2.0, "{up} {kept}");
}

#[test]
fn ducked_music_over_a_video_not_analysed_names_the_video() {
    let dir = scratch("sem análise");
    let (mut store, _) = project(&dir);
    let tone = dir.join("tom.wav");
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args([
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=2",
        ])
        .arg(&tone)
        .status()
        .unwrap();
    assert!(status.success());
    let added = ae_tracks::probe_file(Path::new("ffprobe"), &tone).unwrap();
    ae_tracks::music::add_music(&mut store, ae_tracks::Track::Sequence, added.file, None, 0)
        .unwrap();
    let output = dir.join("não sai.mp4");

    let refused = run(&dir, &store, &output, &CancelToken::new());

    assert!(
        matches!(&refused, Err(ae_batch::BatchError::SequenceNotAnalysed(name))
            if name == "aula ação 16x9.mp4"),
        "{refused:?}"
    );
    assert!(!output.exists());
}

/// The music of a video in a clip, ducked, over a video not analysed yet:
/// the preview plays it at its level and names the video; the export
/// refuses with the name (ADR 0029, item 18).
#[test]
fn the_ducked_music_of_a_video_not_analysed_plays_in_the_preview_and_stops_the_export() {
    let dir = scratch("música do vídeo sem análise");
    let (mut store, _) = project(&dir);
    let tone = dir.join("tom do vídeo.wav");
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y"])
        .args([
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=2",
        ])
        .arg(&tone)
        .status()
        .unwrap();
    assert!(status.success());
    let wide = store.assets().unwrap().remove(0);
    let added = ae_tracks::probe_file(Path::new("ffprobe"), &tone).unwrap();
    ae_tracks::music::add_music(&mut store, &wide, added.file, None, 0).unwrap();

    let preview = ae_batch::sequence_preview(
        &store,
        &sounds(&dir),
        &dir.join("cache"),
        ExportPreset::Original,
    )
    .unwrap();
    assert_eq!(preview.not_analysed, ["aula ação 16x9.mp4"]);
    let first = &preview.clips[0].edits;
    assert_eq!(first.music.len(), 1);
    assert!(first.ducking.is_empty());

    let output = dir.join("não sai.mp4");
    let refused = run(&dir, &store, &output, &CancelToken::new());
    assert!(
        matches!(&refused, Err(ae_batch::BatchError::SequenceNotAnalysed(name))
            if name == "aula ação 16x9.mp4"),
        "{refused:?}"
    );
    assert!(!output.exists());
}

/// The sequence as a file for another editor (ADR 0025, item 21), on real
/// files: three sources at two rates, one silent with a start timecode, a
/// cut inside the first clip. The frames themselves are checked by the
/// independent parser of `ae-interop` (S13-A3); here, what only real files
/// give: the timecode read, the rates and sizes probed, the paths.
#[test]
fn the_sequence_as_a_file_for_another_editor() {
    let dir = scratch("intercâmbio");
    let (mut store, mut paths) = project(&dir);
    let silent = dir.join("câmera muda.mov");
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=size=640x360:rate=30")
        .args(["-t", "2", "-an", "-c:v", "mpeg4", "-q:v", "4"])
        .args(["-timecode", "01:00:00:00"])
        .arg(&silent)
        .status()
        .unwrap();
    assert!(status.success());
    let info = probe(Path::new("ffprobe"), &silent).unwrap();
    let flags = classify(&info, &silent);
    let asset = store
        .add_asset(NewAsset {
            original_path: &silent.to_string_lossy(),
            fast_hash: &fast_hash(&silent).unwrap(),
            probe: &info,
            flags,
        })
        .unwrap();
    ae_sequence::append_if_assembled(&mut store, &asset).unwrap();
    paths.push(silent.clone());
    // Half a second out of the first clip, in sequence time.
    ae_sequence::cut(
        &mut store,
        ae_core::time::Micros::from_millis(1_000),
        ae_core::time::Micros::from_millis(1_500),
    )
    .unwrap();
    let sounds = Catalog::load(&dir.join("biblioteca"), &dir.join("importados")).unwrap();
    let cache = dir.join("cache");
    let text = |format| {
        ae_batch::sequence_interchange(Path::new("ffprobe"), &store, &sounds, &cache, format)
            .unwrap()
    };
    let edl = text(ae_interop::Format::Edl);
    let events: Vec<Vec<&str>> = edl
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>())
        .filter(|fields| fields.len() == 8)
        .collect();
    // The first clip in two by the cut, then one event per clip.
    assert_eq!(events.len(), 4, "{edl}");
    assert_eq!(edl.matches("* SOURCE FILE: ").count(), 4, "{edl}");
    for path in &paths {
        assert!(
            edl.contains(&format!("* SOURCE FILE: {}", path.display())),
            "{edl}"
        );
    }
    // The sequence is at 25 fps (its first clip): 3 s less half a second,
    // 2 s and 2 s, one after the other.
    let frames = |timecode: &str| {
        let parts: Vec<i64> = timecode
            .split(':')
            .map(|part| part.parse().unwrap())
            .collect();
        ((parts[0] * 60 + parts[1]) * 60 + parts[2]) * 25 + parts[3]
    };
    let mut record = 0;
    for fields in &events {
        assert_eq!(frames(fields[6]), record, "{edl}");
        record = frames(fields[7]);
    }
    assert!(
        (record - (62 + 50 + 50)).abs() <= 1,
        "{record} frames: {edl}"
    );
    // The silent source: picture only, from 01:00:00:00.
    let last = events.last().unwrap();
    assert_eq!(last[2], "V", "{edl}");
    assert_eq!(last[4], "01:00:00:00", "{edl}");
    assert!(events[..3].iter().all(|fields| fields[2] == "B"), "{edl}");
    let fcpxml = text(ae_interop::Format::Fcpxml);
    assert_eq!(fcpxml.matches("<asset id=").count(), 3, "{fcpxml}");
    assert!(
        fcpxml.contains("frameDuration=\"1/25s\" width=\"640\" height=\"360\""),
        "{fcpxml}"
    );
    assert!(
        fcpxml.contains("frameDuration=\"1/30s\" width=\"360\" height=\"640\""),
        "{fcpxml}"
    );
    assert!(fcpxml.contains("<event name=\"Sequência\">"), "{fcpxml}");
    let premiere = text(ae_interop::Format::Premiere);
    for file in ["file-1", "file-2", "file-3"] {
        assert_eq!(
            premiere.matches(&format!("<file id=\"{file}\">")).count(),
            1,
            "{premiere}"
        );
    }
    // The sources are only read.
    for path in &paths {
        assert!(path.is_file());
    }
}
