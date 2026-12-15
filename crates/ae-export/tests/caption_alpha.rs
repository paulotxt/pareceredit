//! S10-A3 (ADR 0022, items 7 to 9 and 27): the subtitles exported alone as
//! ProRes 4444 with alpha, laid over the export without subtitles,
//! reproduce the export with subtitles.
//!
//! - E: `fala-base.mp4` with the cuts of the engine and the Social Media
//!   template (outline, shadow at 50% and a coloured highlight), exported.
//! - L: the same without subtitles.
//! - A: the subtitles alone, `export_caption_video`.
//! - C: A over L by FFmpeg's `overlay` (straight alpha), to `yuv420p` like
//!   E, without a new encode. E and C are read as 8-bit RGB by the same
//!   conversion.
//!
//! Ten frames, each in the middle of a different block; the mean absolute
//! difference of the three channels over the whole frame, in percent of
//! 255. Criterion: the worst frame at most 0.5%. Controls with a large
//! expected effect: no overlay (L against E) above 0.5% on every frame, and
//! the overlay moved 16 px to the right above 0.5% on the worst frame.
//! Diagnostics: the same difference inside the subtitles only, and the
//! alpha read as premultiplied.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use ae_core::ops::{OpState, SourceRange};
use ae_core::project::AssetId;
use ae_core::time::{FrameRate, Micros};
use ae_cuts::{accepted_cuts, suggest, CutInput, CutParams, Intensity};
use ae_export::{
    export_caption_video, export_edited, Edits, ExportPreset, ExportRequest, ExportSettings,
    Subtitles,
};
use ae_media::{available_h264_encoders, capture_stdout, classify, probe};
use ae_subtitles::segment::{segment, SegmentWord};
use ae_subtitles::{builtin_fonts, builtin_template, Scene};
use ae_tasks::CancelToken;

const SAMPLED: usize = 10;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
}

fn work(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/accept/sprint10/legendas");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

/// The answer key of the fixture: its speech and its words.
struct Key {
    duration: Micros,
    speech: Vec<SourceRange>,
    words: Vec<(String, i64, i64)>,
}

fn key() -> Option<Key> {
    let text = std::fs::read_to_string(fixtures().join("manifest.json")).ok()?;
    let manifest: serde_json::Value = serde_json::from_str(&text).unwrap();
    let duration = Micros(manifest["files"][0]["duration_us"].as_i64()?);
    let mut speech = Vec::new();
    let mut cursor = Micros::ZERO;
    for silence in manifest.pointer("/transcript/silences")?.as_array()? {
        let start = Micros(silence["start_us"].as_i64()?);
        if start > cursor {
            speech.push(SourceRange::new(cursor, start));
        }
        cursor = Micros(silence["end_us"].as_i64()?);
    }
    if duration > cursor {
        speech.push(SourceRange::new(cursor, duration));
    }
    let words = manifest["transcript"]["words"]
        .as_array()?
        .iter()
        .map(|word| {
            (
                word["text"].as_str().unwrap().to_owned(),
                word["start_us"].as_i64().unwrap(),
                word["end_us"].as_i64().unwrap(),
            )
        })
        .collect();
    Some(Key {
        duration,
        speech,
        words,
    })
}

/// Mean absolute difference of two RGB frames, in percent of 255, over
/// the pixels `inside` allows (all of them without a mask).
fn difference(a: &[u8], b: &[u8], inside: Option<&[bool]>) -> f64 {
    let mut total = 0u64;
    let mut count = 0u64;
    for (index, (x, y)) in a.chunks_exact(3).zip(b.chunks_exact(3)).enumerate() {
        if inside.is_some_and(|mask| !mask[index]) {
            continue;
        }
        total += x
            .iter()
            .zip(y)
            .map(|(p, q)| u64::from(p.abs_diff(*q)))
            .sum::<u64>();
        count += 3;
    }
    total as f64 / count.max(1) as f64 / 255.0 * 100.0
}

/// The frames numbered `frames` (sorted) of what `inputs` and `graph`
/// give, as 8-bit RGB through the BT.709 limited-range conversion.
fn rgb_frames(
    inputs: &[&Path],
    graph: &str,
    frames: &[i64],
    pixel: &str,
    size: usize,
) -> Vec<Vec<u8>> {
    let select = frames
        .iter()
        .map(|frame| format!("eq(n\\,{frame})"))
        .collect::<Vec<_>>()
        .join("+");
    let mut args: Vec<OsString> = Vec::new();
    for input in inputs {
        args.push("-i".into());
        args.push(input.as_os_str().to_owned());
    }
    let convert = if pixel == "rgba" {
        // The alpha plane of the caption video, as it is.
        "format=rgba".to_owned()
    } else {
        "scale=in_color_matrix=bt709:in_range=tv:flags=accurate_rnd+full_chroma_int,format=rgb24"
            .to_owned()
    };
    let graph = format!("{graph}select='{select}',{convert}[out]");
    for value in [
        "-filter_complex",
        &graph,
        "-map",
        "[out]",
        "-fps_mode",
        "passthrough",
        "-f",
        "rawvideo",
        "-",
    ] {
        args.push(value.into());
    }
    let bytes = capture_stdout(Path::new("ffmpeg"), args, &CancelToken::new()).unwrap();
    assert_eq!(bytes.len(), size * frames.len(), "frames read back");
    bytes.chunks_exact(size).map(<[u8]>::to_vec).collect()
}

#[test]
fn the_caption_video_over_the_plain_export_gives_the_export_with_captions() {
    let source = fixtures().join("fala-base.mp4");
    let Some(key) = key().filter(|_| source.is_file()) else {
        eprintln!("skipped: tests/fixtures is missing (run `cargo xtask fixtures`)");
        return;
    };
    let encoders = available_h264_encoders(Path::new("ffmpeg"));
    let info = probe(Path::new("ffprobe"), &source).unwrap();
    let flags = classify(&info, &source);

    // The cuts of the engine on the answer key, all accepted.
    let mut operations = suggest(
        &CutInput {
            asset_id: AssetId(1),
            duration: key.duration,
            speech: &key.speech,
            breaths: &[],
        },
        &CutParams::preset(Intensity::Balanced),
        1,
    );
    for operation in &mut operations {
        operation.state = OpState::Accepted;
    }
    let cuts = accepted_cuts(&operations, info.duration);

    // The words in output time, a block starting after every cut.
    let mut words: Vec<SegmentWord> = Vec::new();
    let mut previous: Option<(i64, i64)> = None;
    for (text, start, end) in &key.words {
        let (Some(out_start), Some(out_end)) = (
            cuts.to_output(Micros(*start)),
            cuts.to_output(Micros(end - 1)),
        ) else {
            continue;
        };
        let after_cut = previous
            .is_some_and(|(source_end, output_end)| out_start.0 - output_end < start - source_end);
        words.push(SegmentWord {
            text: text.clone(),
            start_us: out_start.0,
            end_us: out_end.0 + 1,
            after_cut,
        });
        previous = Some((*end, out_end.0 + 1));
    }
    let template = builtin_template("social-media").unwrap();
    let captions: Vec<_> = segment(&words, &template.segmentation)
        .iter()
        .map(|block| block.caption(&words))
        .collect();
    assert!(captions.len() >= SAMPLED, "{} blocks", captions.len());
    let scene = Scene { template, captions };
    let fonts = builtin_fonts();

    fn request<'a>(
        source: &'a Path,
        output: &'a Path,
        info: &'a ae_core::media::MediaInfo,
        flags: &'a ae_core::media::MediaFlags,
        encoders: &'a [ae_media::H264Encoder],
    ) -> ExportRequest<'a> {
        ExportRequest {
            ffmpeg: Path::new("ffmpeg"),
            ffprobe: Path::new("ffprobe"),
            input: source,
            output,
            info,
            flags,
            voice_track: 0,
            encoders,
            // The source size: 1280x720 for the fixture.
            settings: ExportSettings {
                preset: ExportPreset::Original,
                ..ExportSettings::default()
            },
        }
    }
    let request = |output| request(&source, output, &info, &flags, &encoders);
    let edits = |with_captions: bool| Edits {
        framing: None,
        cuts: &cuts,
        gains: &[],
        subtitles: with_captions.then_some(Subtitles {
            scene: &scene,
            fonts: &fonts,
        }),
        sound: None,
        voice: None,
        effects: None,
        overlays: &[],
        bumpers: Default::default(),
    };
    let (with, plain, alpha) = (
        work("com legendas.mp4"),
        work("sem legendas.mp4"),
        work("legendas com alfa.mov"),
    );
    for file in [&with, &plain, &alpha] {
        let _ = std::fs::remove_file(file);
    }
    let report = export_edited(&request(&with), &edits(true), &CancelToken::new(), |_| {}).unwrap();
    export_edited(&request(&plain), &edits(false), &CancelToken::new(), |_| {}).unwrap();
    let caption_video =
        export_caption_video(&request(&alpha), &edits(true), &CancelToken::new(), |_| {}).unwrap();
    assert_eq!(
        (caption_video.width, caption_video.height),
        (report.width, report.height)
    );
    assert_eq!(caption_video.frame_rate, report.frame_rate);
    let alpha_info = probe(Path::new("ffprobe"), &alpha).unwrap();
    let alpha_video = alpha_info.video.unwrap();
    assert_eq!(alpha_video.codec, "prores");
    assert_eq!(alpha_video.color_space.as_deref(), Some("bt709"));

    // Ten blocks spread over the video, a frame in the middle of each.
    let rate = FrameRate::try_from(report.frame_rate).unwrap();
    let mut frames: Vec<i64> = (0..SAMPLED)
        .map(|index| {
            let block = &scene.captions[index * scene.captions.len() / SAMPLED];
            rate.floor_to_frame(Micros((block.start_us + block.end_us) / 2))
        })
        .collect();
    frames.dedup();
    assert_eq!(frames.len(), SAMPLED, "one frame per block");
    let (width, height) = (report.width as usize, report.height as usize);
    let size = width * height * 3;

    let reference = rgb_frames(&[&with], "[0:v]", &frames, "rgb24", size);
    let laid = |options: &str| {
        rgb_frames(
            &[&plain, &alpha],
            &format!("[0:v][1:v]overlay={options}:format=auto,format=yuv420p,"),
            &frames,
            "rgb24",
            size,
        )
    };
    let composed = laid("x=0:y=0");
    let moved = laid("x=16:y=0");
    let premultiplied = laid("x=0:y=0:alpha=premultiplied");
    let bare = rgb_frames(&[&plain], "[0:v]", &frames, "rgb24", size);

    // Where the subtitles are: alpha above 0 in any sampled frame, grown by
    // 4 px.
    let alphas = rgb_frames(&[&alpha], "[0:v]", &frames, "rgba", width * height * 4);
    let mut covered = vec![false; width * height];
    for frame in &alphas {
        for (index, pixel) in frame.chunks_exact(4).enumerate() {
            covered[index] |= pixel[3] > 0;
        }
    }
    let mut region = vec![false; width * height];
    for y in 0..height {
        for x in 0..width {
            if !covered[y * width + x] {
                continue;
            }
            for ny in y.saturating_sub(4)..(y + 5).min(height) {
                for nx in x.saturating_sub(4)..(x + 5).min(width) {
                    region[ny * width + nx] = true;
                }
            }
        }
    }

    let mut worst = 0.0f64;
    let mut worst_region = 0.0f64;
    let mut least_bare = f64::MAX;
    let mut worst_moved = 0.0f64;
    let mut worst_premultiplied = 0.0f64;
    for (index, frame) in frames.iter().enumerate() {
        let whole = difference(&reference[index], &composed[index], None);
        let inside = difference(&reference[index], &composed[index], Some(&region));
        let without = difference(&reference[index], &bare[index], None);
        let shifted = difference(&reference[index], &moved[index], None);
        let premult = difference(&reference[index], &premultiplied[index], None);
        println!(
            "METRIC s10a3 frame={frame} pct={whole:.3} region_pct={inside:.3} \
             control_bare_pct={without:.3} control_moved_pct={shifted:.3} \
             diagnostic_premultiplied_pct={premult:.3}"
        );
        worst = worst.max(whole);
        worst_region = worst_region.max(inside);
        least_bare = least_bare.min(without);
        worst_moved = worst_moved.max(shifted);
        worst_premultiplied = worst_premultiplied.max(premult);
    }
    println!(
        "METRIC s10a3 worst_pct={worst:.3} worst_region_pct={worst_region:.3} \
         least_bare_pct={least_bare:.3} worst_moved_pct={worst_moved:.3} \
         worst_premultiplied_pct={worst_premultiplied:.3}"
    );
    assert!(
        least_bare > 0.5,
        "control: without the overlay only {least_bare:.3}%"
    );
    assert!(
        worst_moved > 0.5,
        "control: moved 16 px only {worst_moved:.3}%"
    );
    assert!(worst <= 0.5, "S10-A3: {worst:.3}% on the worst frame");
}
