//! S18-A1 and S18-A2 (ADR 0032, items 10 to 14): the colour of the burned
//! layers, read the way the webview reads the export.
//!
//! - Five sources of 3 s, made from `testsrc2`: unmarked HD, BT.709,
//!   BT.601, unmarked SD and BT.709 at the full range.
//! - Each is exported once with a subtitle in a solid box, a PNG of three
//!   solid bands and a video overlay of the same three bands, unmarked and
//!   then marked BT.601, at two instants.
//! - Every solid region is the mean of its inside, at least 8 px from any
//!   edge. The subtitle box is found by drawing the block with the native
//!   engine (the preview draws through the same one).
//! - The export is decoded by its marks or, without them, by its coded
//!   height (BT.601 under 720 lines), with the matrix said explicitly.
//! - Criterion: every channel of every region within 3 levels of what the
//!   preview shows. Control: the other matrix fails in each export.
//! - S18-A2: the description of each output, and the "Teste rápido" and
//!   "1080p" outputs whose height changes the reading.
//!
//! The regions and the readings go to `leitura.json` for the guard read
//! by Edge (`e2e/layer-colour.spec.ts`, run by `cargo xtask accept
//! --sprint 18`).

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use ae_core::ops::SourceRange;
use ae_core::time::Micros;
use ae_core::timemap::TimeMap;
use ae_export::{
    export_edited, Edits, ExportPreset, ExportRequest, ExportSettings, Framing, Overlay, Quality,
    Subtitles,
};
use ae_frame::{Aspect, Centre, FollowMode, Reframe};
use ae_media::{available_h264_encoders, classify, probe};
use ae_subtitles::{builtin_fonts, Canvas, Caption, CaptionWord, Engine, Scene, Template};
use ae_tasks::CancelToken;

/// The three solid colours of the picture and of the video overlay.
const BANDS: [[u8; 3]; 3] = [[253, 254, 0], [224, 16, 32], [16, 32, 224]];
/// The colour of the box of the subtitle.
const BOX: [u8; 3] = [253, 254, 0];
/// Pixels kept away from every edge of a region.
const INSET: i64 = 8;
/// S18-A1: the largest difference on any channel, in levels of 255.
const MAX_LEVELS: f64 = 3.0;
/// The instants measured, in seconds of the output: the unmarked video
/// overlay is on screen at the first, the BT.601 one at the second.
const SAMPLES: [f64; 2] = [1.0, 2.2];
const RATE: u32 = 30;

fn dir() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/accept/sprint18");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn ffmpeg(args: &[&str]) {
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-y"])
        .args(args)
        .status()
        .unwrap();
    assert!(status.success(), "ffmpeg {args:?}");
}

const UNMARKED: &str =
    "setparams=range=unknown:colorspace=unknown:color_primaries=unknown:color_trc=unknown";

/// A source of the measurement: its name, size, the conversion of the
/// `testsrc2` RGB into its pixels and the tags written in the file.
struct Source {
    name: &'static str,
    width: u32,
    height: u32,
    convert: &'static str,
    tags: &'static [&'static str],
}

const SOURCES: [Source; 5] = [
    Source {
        name: "sem-marca-hd",
        width: 1920,
        height: 1080,
        convert: "out_color_matrix=bt709:out_range=tv",
        tags: &[],
    },
    Source {
        name: "bt709",
        width: 1920,
        height: 1080,
        convert: "out_color_matrix=bt709:out_range=tv",
        tags: &[
            "-colorspace",
            "bt709",
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-color_range",
            "tv",
        ],
    },
    Source {
        name: "bt601",
        width: 1920,
        height: 1080,
        convert: "out_color_matrix=bt601:out_range=tv",
        tags: &[
            "-colorspace",
            "smpte170m",
            "-color_primaries",
            "smpte170m",
            "-color_trc",
            "smpte170m",
            "-color_range",
            "tv",
        ],
    },
    Source {
        name: "sem-marca-sd",
        width: 640,
        height: 480,
        convert: "out_color_matrix=bt601:out_range=tv",
        tags: &[],
    },
    Source {
        name: "bt709-completa",
        width: 1920,
        height: 1080,
        convert: "out_color_matrix=bt709:out_range=pc",
        tags: &[
            "-colorspace",
            "bt709",
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-color_range",
            "pc",
        ],
    },
];

/// Encodes the RGB `input` graph into `output` with `convert` and `tags`.
fn encode(input: &str, convert: &str, tags: &[&str], output: &Path) {
    // The frames carry the same marks as the file: what the tags do not
    // say stays unknown.
    let mut marks = UNMARKED.to_owned();
    for pair in tags.chunks_exact(2) {
        let name = match pair[0] {
            "-colorspace" => "colorspace",
            "-color_primaries" => "color_primaries",
            "-color_trc" => "color_trc",
            "-color_range" => "range",
            other => panic!("unexpected tag {other}"),
        };
        marks = marks.replace(&format!("{name}=unknown"), &format!("{name}={}", pair[1]));
    }
    let graph = format!(
        "{input},format=gbrp,scale={convert}:flags=accurate_rnd+full_chroma_int,format=yuv420p,{marks}"
    );
    let mut args = vec!["-f", "lavfi", "-i", &graph];
    args.extend(["-c:v", "libx264", "-crf", "12", "-pix_fmt", "yuv420p"]);
    args.extend(tags);
    let output = output.to_str().unwrap();
    args.push(output);
    ffmpeg(&args);
}

fn make_source(source: &Source) -> PathBuf {
    let file = dir().join(format!("fonte {}.mp4", source.name));
    if !file.exists() {
        encode(
            &format!(
                "testsrc2=size={}x{}:rate={RATE}:duration=3",
                source.width, source.height
            ),
            source.convert,
            source.tags,
            &file,
        );
    }
    file
}

fn hex(colour: [u8; 3]) -> String {
    format!("0x{:02X}{:02X}{:02X}", colour[0], colour[1], colour[2])
}

/// Three solid bands side by side, each `side` square.
fn bands_graph(side: u32, height: u32, extra: &str) -> String {
    let [a, b, c] = BANDS.map(hex);
    format!(
        "color=c={a}:s={side}x{height}{extra}[a];color=c={b}:s={side}x{height}{extra}[b];\
         color=c={c}:s={side}x{height}{extra}[c];[a][b][c]hstack=3"
    )
}

fn picture() -> PathBuf {
    let file = dir().join("tres cores.png");
    if !file.exists() {
        let graph = bands_graph(200, 200, "");
        ffmpeg(&[
            "-f",
            "lavfi",
            "-i",
            &graph,
            "-frames:v",
            "1",
            "-pix_fmt",
            "rgb24",
            file.to_str().unwrap(),
        ]);
    }
    file
}

/// The video overlay: 1920x1080, unmarked (read as BT.709 by its height)
/// or marked BT.601.
fn video_overlay(marked: bool) -> PathBuf {
    let file = dir().join(if marked {
        "sobreposicao bt601.mp4"
    } else {
        "sobreposicao sem marca.mp4"
    });
    if !file.exists() {
        let graph = bands_graph(640, 1080, &format!(":r={RATE}:d=3"));
        if marked {
            encode(
                &graph,
                "out_color_matrix=bt601:out_range=tv",
                &[
                    "-colorspace",
                    "smpte170m",
                    "-color_primaries",
                    "smpte170m",
                    "-color_trc",
                    "smpte170m",
                    "-color_range",
                    "tv",
                ],
                &file,
            );
        } else {
            encode(&graph, "out_color_matrix=bt709:out_range=tv", &[], &file);
        }
    }
    file
}

/// The template of the subtitle: Podcast with an opaque yellow box and the
/// widest padding, no animation.
fn template() -> Template {
    Template::from_json(&format!(
        r##"{{
  "version": 1,
  "id": "s18-caixa",
  "name": "S18",
  "style": {{
    "font_family": "Poppins",
    "font_weight": 700,
    "font_size": 0.08,
    "color": "#FFFFFF",
    "background": {{ "shape": "box", "color": "#{:02X}{:02X}{:02X}FF", "padding": 1.0 }},
    "position": {{ "align": "center", "bottom": 0.9, "max_width": 0.8 }}
  }},
  "animation": {{ "enter": "none", "exit": "none", "duration_ms": 0 }},
  "segmentation": {{
    "mode": "traditional",
    "max_chars_per_line": 42,
    "max_lines": 2,
    "max_chars_per_second": 17.0,
    "min_duration_ms": 1000,
    "max_duration_ms": 7000
  }}
}}"##,
        BOX[0], BOX[1], BOX[2]
    ))
    .unwrap()
}

fn scene() -> Scene {
    let word = |text: &str, start_us: i64, end_us: i64| CaptionWord {
        text: text.to_owned(),
        start_us,
        end_us,
    };
    Scene {
        template: template(),
        captions: vec![Caption {
            start_us: 300_000,
            end_us: 2_700_000,
            lines: vec![vec![
                word("cor", 300_000, 1_500_000),
                word("certa", 1_500_000, 2_700_000),
            ]],
            style: None,
        }],
    }
}

/// A rectangle of pixels.
#[derive(Debug, Clone, Copy, serde::Serialize)]
struct Region {
    x: i64,
    y: i64,
    width: i64,
    height: i64,
}

impl Region {
    fn inset(self) -> Self {
        Self {
            x: self.x + INSET,
            y: self.y + INSET,
            width: self.width - 2 * INSET,
            height: self.height - 2 * INSET,
        }
    }
}

/// The place of an overlay of `source_width` by `source_height` with the
/// export's rule: an even width, the height by `scale=w:-2`, centred.
fn overlay_box(frame: (u32, u32), x: f32, y: f32, width: f32, source: (u32, u32)) -> Region {
    let (frame_width, frame_height) = (i64::from(frame.0), i64::from(frame.1));
    let w = (((width * frame.0 as f32) / 2.0).round() as i64 * 2).max(2);
    let h = ((w as f64 * f64::from(source.1) / f64::from(source.0) / 2.0).round() as i64) * 2;
    Region {
        x: (frame_width as f32 * x - w as f32 / 2.0).round() as i64,
        y: (frame_height as f32 * y - h as f32 / 2.0).round() as i64,
        width: w,
        height: h,
    }
}

/// The three bands of an overlay box, each kept `INSET` from its edges.
fn band_regions(place: Region) -> Vec<Region> {
    (0..3)
        .map(|band| {
            let left = place.x + place.width * band / 3;
            let right = place.x + place.width * (band + 1) / 3;
            Region {
                x: left,
                y: place.y,
                width: right - left,
                height: place.height,
            }
            .inset()
        })
        .collect()
}

/// The pixels of the box of the subtitle at `at_us`, drawn by the native
/// engine: exactly the colour of the box, then shrunk by `INSET` on every
/// side. Returned as a mask of the frame.
fn box_mask(scene: &Scene, width: u32, height: u32, at_us: i64) -> Vec<bool> {
    let mut engine = Engine::new(builtin_fonts());
    let mut canvas = Canvas::new(width, height);
    engine.render_scene(scene, at_us, &mut canvas).unwrap();
    let (w, h) = (width as usize, height as usize);
    let solid: Vec<bool> = canvas
        .pixels()
        .chunks_exact(4)
        .map(|pixel| pixel[..3] == BOX && pixel[3] == 255)
        .collect();
    let inset = INSET as usize;
    let mut mask = vec![false; w * h];
    for y in inset..h.saturating_sub(inset) {
        for x in inset..w.saturating_sub(inset) {
            mask[y * w + x] = (y - inset..=y + inset)
                .all(|ny| (x - inset..=x + inset).all(|nx| solid[ny * w + nx]));
        }
    }
    mask
}

/// The matrix and range the webview reads `file` with (ADR 0032, items 1
/// and 12): its marks, or BT.601 under 720 coded lines and BT.709 from
/// there, at the limited range.
fn reading(file: &Path) -> (&'static str, &'static str, u32, u32) {
    let info = probe(Path::new("ffprobe"), file).unwrap();
    let video = info.video.unwrap();
    let matrix = match video.color_space.as_deref() {
        Some("smpte170m" | "bt470bg") => "bt601",
        Some("bt709") => "bt709",
        Some(other) if other != "unknown" => panic!("unexpected matrix {other}"),
        _ if video.height < 720 => "bt601",
        _ => "bt709",
    };
    let range = match video.color_range.as_deref() {
        Some("pc" | "jpeg") => "pc",
        _ => "tv",
    };
    (matrix, range, video.width, video.height)
}

/// The reading of a video overlay, as the batch pipeline gives it.
fn file_colour_of(file: &Path) -> (&'static str, &'static str) {
    ae_media::file_colour(&probe(Path::new("ffprobe"), file).unwrap().video.unwrap())
}

/// The colour description of `file` by `ffprobe`: matrix, range,
/// primaries and transfer, `unknown` where it says nothing.
fn description(file: &Path) -> [String; 4] {
    let video = probe(Path::new("ffprobe"), file).unwrap().video.unwrap();
    [
        video.color_space,
        video.color_range,
        video.color_primaries,
        video.color_transfer,
    ]
    .map(|value| value.unwrap_or_else(|| "unknown".to_owned()))
}

fn other(matrix: &str) -> &'static str {
    if matrix == "bt601" {
        "bt709"
    } else {
        "bt601"
    }
}

/// The frame at `at` seconds (the middle of its frame) of `file`, decoded
/// to 8-bit RGB with `matrix` and `range`.
fn decode(file: &Path, at: f64, matrix: &str, range: &str, size: (u32, u32)) -> Vec<u8> {
    decode_then(file, at, matrix, range, "", size)
}

/// [`decode`], then the RGB filters `then` (a crop or a scale) that give a
/// picture of `size`.
fn decode_then(
    file: &Path,
    at: f64,
    matrix: &str,
    range: &str,
    then: &str,
    size: (u32, u32),
) -> Vec<u8> {
    let frame = (at * f64::from(RATE)).floor() as i64;
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(file)
        .args([
            "-vf",
            &format!(
                "select='eq(n\\,{frame})',scale=in_color_matrix={matrix}:in_range={range}:\
                 flags=accurate_rnd+full_chroma_int,format=rgb24{then}"
            ),
            "-frames:v",
            "1",
            "-f",
            "rawvideo",
            "-",
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout.len(), (size.0 * size.1 * 3) as usize);
    output.stdout
}

fn mean_in(rgb: &[u8], width: u32, region: Region) -> [f64; 3] {
    let mut sum = [0u64; 3];
    let mut count = 0u64;
    for y in region.y..region.y + region.height {
        for x in region.x..region.x + region.width {
            let index = (y as usize * width as usize + x as usize) * 3;
            for channel in 0..3 {
                sum[channel] += u64::from(rgb[index + channel]);
            }
            count += 1;
        }
    }
    assert!(count > 100, "region {region:?} too small");
    sum.map(|value| value as f64 / count as f64)
}

fn mean_masked(rgb: &[u8], mask: &[bool]) -> [f64; 3] {
    let mut sum = [0u64; 3];
    let mut count = 0u64;
    for (pixel, _) in rgb.chunks_exact(3).zip(mask).filter(|(_, inside)| **inside) {
        for channel in 0..3 {
            sum[channel] += u64::from(pixel[channel]);
        }
        count += 1;
    }
    assert!(count > 200, "the box has only {count} pixels inside");
    sum.map(|value| value as f64 / count as f64)
}

fn worst(found: [f64; 3], expected: [f64; 3]) -> f64 {
    found
        .iter()
        .zip(expected)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f64::max)
}

fn request<'a>(
    source: &'a Path,
    output: &'a Path,
    info: &'a ae_core::media::MediaInfo,
    flags: &'a ae_core::media::MediaFlags,
    encoders: &'a [ae_media::H264Encoder],
    preset: ExportPreset,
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
        settings: ExportSettings {
            preset,
            frame_rate: None,
            quality: Some(Quality::Bitrate(20_000)),
        },
    }
}

/// One measured place of one export, for the report and the Edge guard.
#[derive(serde::Serialize)]
struct Measured {
    layer: String,
    at: f64,
    region: Option<Region>,
    /// The subtitle box: a file of one byte per pixel of the frame, 1
    /// inside, next to `leitura.json`.
    mask: Option<String>,
    expected: [f64; 3],
    found: [f64; 3],
    other: [f64; 3],
}

#[test]
fn burned_layers_have_the_colour_the_preview_shows() {
    let encoders = available_h264_encoders(Path::new("ffmpeg"));
    if encoders.is_empty() {
        assert!(
            std::env::var_os("AE_REQUIRE_H264").is_none(),
            "no H.264 encoder available, and AE_REQUIRE_H264 asks for a real export"
        );
        eprintln!("skipped: no H.264 encoder available");
        return;
    }
    let png = picture();
    let plain = video_overlay(false);
    let marked = video_overlay(true);
    let scene = scene();
    let fonts = builtin_fonts();
    // The video overlays as the preview shows them: each file read by its
    // own reading, the inside of each band.
    let overlay_colours = |file: &Path, at: f64| -> Vec<[f64; 3]> {
        let (matrix, range, width, height) = reading(file);
        let rgb = decode(file, at, matrix, range, (width, height));
        band_regions(Region {
            x: 0,
            y: 0,
            width: i64::from(width),
            height: i64::from(height),
        })
        .into_iter()
        .map(|region| mean_in(&rgb, width, region))
        .collect()
    };
    let expected_bands: Vec<[f64; 3]> = BANDS.iter().map(|c| c.map(f64::from)).collect();
    let (picture_place, video_place) = ((0.5, 0.15, 0.3), (0.5, 0.45, 0.3));
    let overlays = [
        Overlay {
            path: &png,
            image: true,
            trim_us: 0,
            start_us: 0,
            end_us: 3_000_000,
            x: picture_place.0,
            y: picture_place.1,
            width: picture_place.2,
            opacity: 1.0,
            colour: None,
        },
        Overlay {
            path: &plain,
            image: false,
            trim_us: 0,
            start_us: 0,
            end_us: 1_400_000,
            x: video_place.0,
            y: video_place.1,
            width: video_place.2,
            opacity: 1.0,
            colour: Some(file_colour_of(&plain)),
        },
        Overlay {
            path: &marked,
            image: false,
            trim_us: 1_600_000,
            start_us: 1_600_000,
            end_us: 3_000_000,
            x: video_place.0,
            y: video_place.1,
            width: video_place.2,
            opacity: 1.0,
            colour: Some(file_colour_of(&marked)),
        },
    ];

    let mut failures = Vec::new();
    let mut guard = Vec::new();
    for source in &SOURCES {
        let input = make_source(source);
        let info = probe(Path::new("ffprobe"), &input).unwrap();
        let flags = classify(&info, &input);
        let output = dir().join(format!("exportada {}.mp4", source.name));
        let _ = std::fs::remove_file(&output);
        let cuts = TimeMap::from_cuts(info.duration, &[] as &[SourceRange]);
        let report = export_edited(
            &request(
                &input,
                &output,
                &info,
                &flags,
                &encoders,
                ExportPreset::Original,
            ),
            &Edits {
                framing: None,
                cuts: &cuts,
                gains: &[],
                subtitles: Some(Subtitles {
                    scene: &scene,
                    fonts: &fonts,
                }),
                sound: None,
                voice: None,
                effects: None,
                overlays: &overlays,
                bumpers: Default::default(),
            },
            &CancelToken::new(),
            |_| {},
        )
        .unwrap();
        let frame = (report.width, report.height);
        // S18-A2: the "Original" export keeps the description of its source.
        let (wanted, given) = (description(&input), description(&output));
        println!(
            "METRIC s18a2-descricao {}",
            serde_json::json!({
                "source": source.name,
                "sourceDescription": wanted,
                "outputDescription": given,
                "same": wanted == given,
            })
        );
        if wanted != given {
            failures.push(format!(
                "S18-A2 {}: the export says {given:?}, the source {wanted:?}",
                source.name
            ));
        }
        let (matrix, range, _, _) = reading(&output);
        let mut measured = Vec::new();
        let mut worst_found: f64 = 0.0;
        let mut least_other = f64::MAX;
        for (sample, at) in SAMPLES.iter().enumerate() {
            let rgb = decode(&output, *at, matrix, range, frame);
            let swapped = decode(&output, *at, other(matrix), range, frame);
            let mut places: Vec<(String, Region, [f64; 3])> = Vec::new();
            let pictured = overlay_box(
                frame,
                picture_place.0,
                picture_place.1,
                picture_place.2,
                (600, 200),
            );
            for (band, region) in band_regions(pictured).into_iter().enumerate() {
                places.push((format!("imagem {band}"), region, expected_bands[band]));
            }
            let video = if sample == 0 { &plain } else { &marked };
            let shown = overlay_colours(video, *at);
            let placed = overlay_box(
                frame,
                video_place.0,
                video_place.1,
                video_place.2,
                (1920, 1080),
            );
            for (band, region) in band_regions(placed).into_iter().enumerate() {
                let name = if sample == 0 { "sem marca" } else { "bt601" };
                places.push((format!("video {name} {band}"), region, shown[band]));
            }
            for (layer, region, expected) in places {
                let found = mean_in(&rgb, frame.0, region);
                let other = mean_in(&swapped, frame.0, region);
                worst_found = worst_found.max(worst(found, expected));
                least_other = least_other.min(worst(other, expected));
                measured.push(Measured {
                    layer,
                    at: *at,
                    region: Some(region),
                    mask: None,
                    expected,
                    found,
                    other,
                });
            }
            let mask = box_mask(&scene, frame.0, frame.1, (*at * 1e6) as i64);
            let mask_file = format!("mascara {} {sample}.bin", source.name);
            std::fs::write(
                dir().join(&mask_file),
                mask.iter()
                    .map(|inside| u8::from(*inside))
                    .collect::<Vec<_>>(),
            )
            .unwrap();
            let found = mean_masked(&rgb, &mask);
            let other = mean_masked(&swapped, &mask);
            let expected = BOX.map(f64::from);
            worst_found = worst_found.max(worst(found, expected));
            least_other = least_other.min(worst(other, expected));
            measured.push(Measured {
                layer: "legenda".into(),
                at: *at,
                region: None,
                mask: Some(mask_file),
                expected,
                found,
                other,
            });
        }
        // The other matrix must fail somewhere in each export.
        let worst_other = measured
            .iter()
            .map(|place| worst(place.other, place.expected))
            .fold(0.0, f64::max);
        for place in &measured {
            println!(
                "METRIC s18a1-regiao {}",
                serde_json::json!({
                    "source": source.name,
                    "layer": place.layer,
                    "at": place.at,
                    "levels": worst(place.found, place.expected),
                    "otherLevels": worst(place.other, place.expected),
                    "found": place.found,
                    "expected": place.expected,
                })
            );
        }
        println!(
            "METRIC s18a1 {}",
            serde_json::json!({
                "source": source.name,
                "worstLevels": worst_found,
                "worstOtherLevels": worst_other,
                "leastOtherLevels": least_other,
                "matrix": matrix,
                "range": range,
            })
        );
        if worst_found > MAX_LEVELS {
            failures.push(format!("{}: {worst_found:.2} levels", source.name));
        }
        if worst_other <= MAX_LEVELS {
            failures.push(format!(
                "{}: the control (other matrix) passes at {worst_other:.2} levels",
                source.name
            ));
        }
        guard.push(serde_json::json!({
            "source": source.name,
            "file": output.file_name().unwrap().to_string_lossy(),
            "width": frame.0,
            "height": frame.1,
            "rate": RATE,
            "matrix": matrix,
            "range": range,
            "places": measured,
        }));
    }
    std::fs::write(
        dir().join("leitura.json"),
        serde_json::to_string_pretty(&guard).unwrap(),
    )
    .unwrap();
    assert!(failures.is_empty(), "S18-A1: {failures:#?}");
}

/// The S9-A3 metric: the mean absolute difference over every pixel and
/// channel, in percent of 255.
fn difference(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    let sum: u64 = a
        .iter()
        .zip(b)
        .map(|(x, y)| u64::from(x.abs_diff(*y)))
        .sum();
    sum as f64 / a.len() as f64 / 255.0 * 100.0
}

/// S18-A2: the largest difference between an output whose height changes
/// the reading and the "Original" export of the same source.
const MAX_DIFFERENCE: f64 = 1.0;

/// Exports `input` with nothing on it but `framing`.
fn export_plain(
    input: &Path,
    output: &Path,
    preset: ExportPreset,
    framing: Option<Framing<'_>>,
    encoders: &[ae_media::H264Encoder],
) -> (u32, u32) {
    let info = probe(Path::new("ffprobe"), input).unwrap();
    let flags = classify(&info, input);
    let _ = std::fs::remove_file(output);
    let cuts = TimeMap::from_cuts(info.duration, &[] as &[SourceRange]);
    let report = export_edited(
        &request(input, output, &info, &flags, encoders, preset),
        &Edits {
            framing,
            cuts: &cuts,
            gains: &[],
            subtitles: None,
            sound: None,
            voice: None,
            effects: None,
            overlays: &[],
            bumpers: Default::default(),
        },
        &CancelToken::new(),
        |_| {},
    )
    .unwrap();
    (report.width, report.height)
}

/// One comparison of S18-A2: `changed` read by its marks and by the rule
/// without them (the control), then `then_changed`, against `original`
/// read by its rule, then `then_original`; both give a picture of `size`.
struct Comparison<'a> {
    name: &'a str,
    changed: &'a Path,
    then_changed: &'a str,
    original: &'a Path,
    then_original: &'a str,
    size: (u32, u32),
    marked: &'a str,
}

fn compare(case: &Comparison<'_>, failures: &mut Vec<String>) {
    let [matrix, ..] = description(case.changed);
    if matrix != case.marked {
        failures.push(format!(
            "{}: the output is marked {matrix}, not {}",
            case.name, case.marked
        ));
    }
    let (read_matrix, read_range, width, height) = reading(case.changed);
    // The rule without the marks: by the height alone.
    let unmarked = ae_media::unmarked_matrix(height);
    let (original_matrix, original_range, _, _) = reading(case.original);
    for at in SAMPLES {
        let expected = decode_then(
            case.original,
            at,
            original_matrix,
            original_range,
            case.then_original,
            case.size,
        );
        let found = decode_then(
            case.changed,
            at,
            read_matrix,
            read_range,
            case.then_changed,
            case.size,
        );
        let control = decode_then(
            case.changed,
            at,
            unmarked,
            read_range,
            case.then_changed,
            case.size,
        );
        let (found, control) = (
            difference(&found, &expected),
            difference(&control, &expected),
        );
        println!(
            "METRIC s18a2 {}",
            serde_json::json!({
                "case": case.name,
                "at": at,
                "size": [width, height],
                "marked": matrix,
                "wanted": case.marked,
                "differencePct": found,
                "controlPct": control,
            })
        );
        if found > MAX_DIFFERENCE {
            failures.push(format!("{} at {at}: {found:.3} %", case.name));
        }
        if control <= MAX_DIFFERENCE {
            failures.push(format!(
                "{} at {at}: the control passes at {control:.3} %",
                case.name
            ));
        }
    }
}

fn middle_sd(_: Micros) -> Centre {
    Centre { x: 320.0, y: 240.0 }
}

#[test]
fn outputs_whose_height_changes_the_reading_are_marked() {
    let encoders = available_h264_encoders(Path::new("ffmpeg"));
    if encoders.is_empty() {
        assert!(
            std::env::var_os("AE_REQUIRE_H264").is_none(),
            "no H.264 encoder available, and AE_REQUIRE_H264 asks for a real export"
        );
        eprintln!("skipped: no H.264 encoder available");
        return;
    }
    let mut failures = Vec::new();

    // "Teste rápido" of an unmarked HD source: 960x540 of BT.709 pixels.
    let hd = make_source(&SOURCES[0]);
    let hd_original = dir().join("s18a2 original sem-marca-hd.mp4");
    let hd_quick = dir().join("s18a2 teste rapido sem-marca-hd.mp4");
    let original_size = export_plain(&hd, &hd_original, ExportPreset::Original, None, &encoders);
    let quick_size = export_plain(&hd, &hd_quick, ExportPreset::QuickTest, None, &encoders);
    assert_eq!(original_size, (1920, 1080));
    assert_eq!(quick_size, (960, 540));
    compare(
        &Comparison {
            name: "teste rapido sem-marca-hd",
            changed: &hd_quick,
            then_changed: "",
            original: &hd_original,
            then_original: ",scale=960:540:flags=area",
            size: quick_size,
            marked: "bt709",
        },
        &mut failures,
    );

    // "1080p" of an unmarked SD source, square (ADR 0032, item 14 and its
    // S18-T05 note): 1080x1080 of BT.601 pixels from a 480x480 window.
    let sd = make_source(&SOURCES[3]);
    let sd_original = dir().join("s18a2 original sem-marca-sd.mp4");
    let sd_square = dir().join("s18a2 1080p sem-marca-sd.mp4");
    let sd_size = export_plain(&sd, &sd_original, ExportPreset::Original, None, &encoders);
    assert_eq!(sd_size, (640, 480));
    let square = Reframe {
        aspect: Aspect::Square,
        mode: FollowMode::Center,
        holds: Vec::new(),
    };
    let square_size = export_plain(
        &sd,
        &sd_square,
        ExportPreset::Full1080,
        Some(Framing {
            reframe: Some(&square),
            zooms: &[],
            follow: &middle_sd,
            colour: None,
        }),
        &encoders,
    );
    assert_eq!(square_size, (1080, 1080));
    compare(
        &Comparison {
            name: "1080p sem-marca-sd",
            changed: &sd_square,
            then_changed: ",scale=480:480:flags=area",
            original: &sd_original,
            then_original: ",crop=480:480:80:0",
            size: (480, 480),
            marked: "smpte170m",
        },
        &mut failures,
    );
    assert!(failures.is_empty(), "S18-A2: {failures:#?}");
}
