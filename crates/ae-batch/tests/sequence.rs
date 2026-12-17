//! The export of the sequence (ADR 0025, item 14): one segment per clip,
//! brought to the format of the sequence, joined by copy; the work folder
//! leaves no trace, whatever the end; a source is never overwritten.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use ae_batch::{export_sequence, set_sequence_format, Environment, SequenceFormat};
use ae_core::project::MediaAsset;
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
