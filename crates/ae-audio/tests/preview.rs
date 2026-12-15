//! The preview of the treated voice: on the source timeline, at the target
//! loudness, and cached.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::ffi::OsString;
use std::path::Path;

use ae_audio::chain::{AudioPreset, VoiceChain};
use ae_audio::preview::CURVE_STEP_MS;
use ae_audio::{cached_preview, prepare_voice, render_preview, PrepareRequest, PreviewRequest};
use ae_core::time::Micros;
use ae_media::{probe, RunningFfmpeg};
use ae_tasks::CancelToken;

#[test]
fn the_preview_reaches_the_target_and_keeps_the_length() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("prévia da voz");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("fala.m4a");
    // 6 s of quiet bursts of a falling tone, a voice-like envelope at -35 dBFS.
    let expression = "0.03*sin(2*PI*(300-80*mod(t,0.5))*t)*lt(mod(t,0.5),0.3)";
    let mut args: Vec<OsString> = ["-y", "-f", "lavfi", "-i"].map(OsString::from).to_vec();
    args.push(format!("aevalsrc='{expression}':s=48000:d=6").into());
    args.extend(["-c:a", "aac", "-b:a", "128k"].map(OsString::from));
    args.push(source.clone().into());
    RunningFfmpeg::spawn(Path::new("ffmpeg"), args)
        .unwrap()
        .wait(&CancelToken::new(), |_| {})
        .unwrap();

    let cache = dir.join("cache");
    let prepare = PrepareRequest {
        ffmpeg: Path::new("ffmpeg"),
        input: &source,
        audio_stream: 0,
        fast_hash: "teste-previa",
        cache_root: &cache,
        denoise_db: 0,
        duration: Micros::from_millis(6_000),
        offset: ae_core::time::Micros::ZERO,
    };
    let prepared = prepare_voice(&prepare, &CancelToken::new(), |_| {}).unwrap();
    let chain = VoiceChain {
        preset: AudioPreset::Podcast,
        denoise_db: 0,
        target_lufs: None,
    };
    assert!(cached_preview(&cache, &prepared, &chain).is_none());
    let request = PreviewRequest {
        ffmpeg: Path::new("ffmpeg"),
        original: &source,
        audio_stream: 0,
        prepared: &prepared,
        chain: &chain,
        cache_root: &cache,
    };
    let preview = render_preview(&request, &CancelToken::new()).unwrap();

    let after = preview.after_lufs.unwrap();
    assert!((after + 16.0).abs() < 1.0, "after {after}");
    let before = preview.before_lufs.unwrap();
    assert!(before < -30.0, "before {before}");
    assert!(preview.gain_db > 10.0, "gain {}", preview.gain_db);
    let points = 6_000 / CURVE_STEP_MS as usize;
    assert!(
        preview.before.len().abs_diff(points) <= 1,
        "{}",
        preview.before.len()
    );
    assert!(
        preview.after.len().abs_diff(points) <= 1,
        "{}",
        preview.after.len()
    );

    let info = probe(Path::new("ffprobe"), &preview.audio).unwrap();
    let length = info.duration.0 - 6_000_000;
    assert!(length.abs() < 50_000, "length differs by {length} us");
    assert_eq!(cached_preview(&cache, &prepared, &chain), Some(preview));
}
