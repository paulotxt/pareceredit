//! The analyses end to end on media made on the spot: everything is
//! computed once, found in the cache afterwards, and recomputed alone when
//! its algorithm changes (criterion S2-A5 at the level of the crate).

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

use ae_analysis::{
    jobs, load_loudness, load_noisiness, load_scenes, load_voice_activity, load_waveform, run,
    AnalysisError, Job, Picture, Sources, Subject, VadParams, Versions,
};
use ae_core::analysis::AnalysisKind;
use ae_core::time::Micros;
use ae_media::MediaError;
use ae_tasks::CancelToken;

/// A folder of its own for one test, emptied first.
fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("run")
        .join(test)
        .join("ação e análises");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Six seconds: a tone for the first three, silence after; the picture
/// changes at three seconds.
fn make_clip(path: &Path) {
    let status = Command::new("ffmpeg")
        .args(["-hide_banner", "-v", "error", "-nostdin", "-y"])
        .args([
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x240:rate=25:duration=3",
        ])
        .args(["-f", "lavfi", "-i", "mandelbrot=size=320x240:rate=25"])
        .args([
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=300:sample_rate=48000:duration=3",
        ])
        .args([
            "-filter_complex",
            "[1:v]trim=duration=3,setpts=PTS-STARTPTS[b];[0:v][b]concat=n=2:v=1[v];\
             [2:a]apad=whole_dur=6[a]",
        ])
        .args([
            "-map",
            "[v]",
            "-map",
            "[a]",
            "-c:v",
            "ffv1",
            "-c:a",
            "pcm_s16le",
        ])
        .arg(path)
        .status()
        .unwrap();
    assert!(status.success());
}

fn modified(job: &Job) -> SystemTime {
    std::fs::metadata(&job.path).unwrap().modified().unwrap()
}

#[test]
fn everything_is_computed_once_and_recomputed_alone() {
    let dir = scratch("once");
    let clip = dir.join("clipe.mkv");
    make_clip(&clip);
    let cache = dir.join("cache");
    let subject = Subject {
        fast_hash: "clip-hash",
        voice_track: Some(0),
        has_video: true,
        picture: Picture::Original,
    };
    let sources = Sources {
        ffmpeg: Path::new("ffmpeg"),
        original: &clip,
        picture: &clip,
        duration: Micros(6_000_000),
    };
    let cancel = CancelToken::new();

    // First run: nothing is cached, everything is computed.
    let all = jobs(&cache, &subject, &Versions::default());
    assert_eq!(all.len(), 5);
    assert!(all.iter().all(|job| !job.is_cached()));
    let mut stages = Vec::new();
    let mut last = -1.0f32;
    run(&all, &subject, &sources, &cancel, |fraction, stage| {
        assert!(
            fraction >= last,
            "progress went back: {last} then {fraction}"
        );
        last = fraction;
        if stages.last().map(String::as_str) != Some(stage) {
            stages.push(stage.to_owned());
        }
    })
    .unwrap();
    assert_eq!(stages, ["audio", "loudness", "scenes", "done"]);
    assert_eq!(last, 1.0);
    assert!(all.iter().all(Job::is_cached));
    // No temporary file is left next to the results.
    let leftovers: Vec<_> = all
        .iter()
        .filter(|job| job.path.with_extension("part").exists())
        .collect();
    assert!(leftovers.is_empty());

    // The results say what the clip is.
    let by_kind = |kind: AnalysisKind| all.iter().find(|job| job.kind == kind).unwrap();
    let waveform = load_waveform(&by_kind(AnalysisKind::Waveform).path).unwrap();
    assert!((waveform.duration() - Micros(6_000_000)).0.abs() < 50_000);
    let (_, loud) = waveform.window(0, Micros(1_000_000), Micros(1_100_000));
    let (_, quiet) = waveform.window(0, Micros(4_000_000), Micros(4_100_000));
    assert!(loud.iter().all(|peak| peak.max > 3000));
    assert!(quiet.iter().all(|peak| peak.max == 0 && peak.min == 0));
    let activity = load_voice_activity(&by_kind(AnalysisKind::Vad).path).unwrap();
    // A steady tone is not speech.
    assert!(activity.speech_ranges(&VadParams::default()).is_empty());
    let noisiness = load_noisiness(&by_kind(AnalysisKind::Breaths).path).unwrap();
    assert!(noisiness.breaths(&activity, &[]).is_empty());
    let loudness = load_loudness(&by_kind(AnalysisKind::Loudness).path).unwrap();
    assert!(loudness.integrated_mlufs.is_some());
    let scenes = load_scenes(&by_kind(AnalysisKind::Scenes).path).unwrap();
    assert_eq!(scenes.len(), 1);
    assert!((scenes[0] - Micros(3_000_000)).0.abs() <= 40_000);

    // "Reopening": the same jobs are all found, so nothing is pending.
    let again = jobs(&cache, &subject, &Versions::default());
    assert_eq!(again, all);
    assert_eq!(again.iter().filter(|job| !job.is_cached()).count(), 0);
    let before: Vec<SystemTime> = all.iter().map(modified).collect();

    // A new version of the loudness measurement: only it is pending, and
    // running it touches no other result.
    let newer = Versions {
        loudness: Versions::default().loudness + 1,
        ..Versions::default()
    };
    let after_bump = jobs(&cache, &subject, &newer);
    let pending: Vec<Job> = after_bump
        .iter()
        .filter(|job| !job.is_cached())
        .cloned()
        .collect();
    assert_eq!(
        pending.iter().map(|job| job.kind).collect::<Vec<_>>(),
        [AnalysisKind::Loudness]
    );
    let mut stages = Vec::new();
    run(&pending, &subject, &sources, &cancel, |_, stage| {
        stages.push(stage.to_owned());
    })
    .unwrap();
    // The audio was not decoded again for the other analyses.
    assert_eq!(stages, ["loudness", "done"]);
    assert!(after_bump.iter().all(Job::is_cached));
    assert_eq!(all.iter().map(modified).collect::<Vec<_>>(), before);
}

#[test]
fn a_cancelled_or_failed_run_leaves_no_file() {
    let dir = scratch("failed");
    let cache = dir.join("cache-cancelado");
    let subject = Subject {
        fast_hash: "missing",
        voice_track: Some(0),
        has_video: true,
        picture: Picture::Original,
    };
    let missing = dir.join("não existe.mkv");
    let sources = Sources {
        ffmpeg: Path::new("ffmpeg"),
        original: &missing,
        picture: &missing,
        duration: Micros(1_000_000),
    };
    let all = jobs(&cache, &subject, &Versions::default());

    let failed = run(&all, &subject, &sources, &CancelToken::new(), |_, _| {});
    assert!(
        matches!(failed, Err(AnalysisError::Media(MediaError::Ffmpeg { .. }))),
        "{failed:?}"
    );
    let cancelled = CancelToken::new();
    cancelled.cancel();
    let stopped = run(&all, &subject, &sources, &cancelled, |_, _| {});
    assert!(
        matches!(stopped, Err(AnalysisError::Media(MediaError::Cancelled))),
        "{stopped:?}"
    );
    assert!(all.iter().all(|job| !job.is_cached()));
    assert!(!cache.exists() || std::fs::read_dir(&cache).unwrap().next().is_none());
}

/// An analysis interrupted half-way is resumed from what it had finished:
/// this is what happens when the app is closed during an analysis and the
/// project is opened again.
#[test]
fn an_interrupted_run_resumes_from_what_was_done() {
    let dir = scratch("resumed");
    let clip = dir.join("clipe.mkv");
    make_clip(&clip);
    let cache = dir.join("cache");
    let subject = Subject {
        fast_hash: "resumed-hash",
        voice_track: Some(0),
        has_video: true,
        picture: Picture::Original,
    };
    let sources = Sources {
        ffmpeg: Path::new("ffmpeg"),
        original: &clip,
        picture: &clip,
        duration: Micros(6_000_000),
    };
    let all = jobs(&cache, &subject, &Versions::default());

    // The run is cancelled as its last stage starts.
    let cancel = CancelToken::new();
    let interrupted = run(&all, &subject, &sources, &cancel, |_, stage| {
        if stage == "scenes" {
            cancel.cancel();
        }
    });
    assert!(
        matches!(
            interrupted,
            Err(AnalysisError::Media(MediaError::Cancelled))
        ),
        "{interrupted:?}"
    );
    let pending: Vec<Job> = all.iter().filter(|job| !job.is_cached()).cloned().collect();
    assert_eq!(
        pending.iter().map(|job| job.kind).collect::<Vec<_>>(),
        [AnalysisKind::Scenes]
    );
    let done_before: Vec<SystemTime> = all
        .iter()
        .filter(|job| job.is_cached())
        .map(modified)
        .collect();
    assert_eq!(done_before.len(), 4);

    // "Reopening": only what is missing runs, and the rest is not touched.
    let mut stages = Vec::new();
    run(
        &pending,
        &subject,
        &sources,
        &CancelToken::new(),
        |_, stage| {
            stages.push(stage.to_owned());
        },
    )
    .unwrap();
    assert_eq!(stages, ["scenes", "done"]);
    assert!(all.iter().all(Job::is_cached));
    let done_after: Vec<SystemTime> = all
        .iter()
        .filter(|job| job.kind != AnalysisKind::Scenes)
        .map(modified)
        .collect();
    assert_eq!(done_after, done_before);
}
