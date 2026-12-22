//! The colour of a video in the export (ADR 0020, items 18, 19 and 24).
//!
//! - **Lossless parity:** FFmpeg's `lut3d=interp=trilinear` on an `rgb24`
//!   picture against the trilinear lookup in Rust (`Cube::sample`), the one
//!   the preview shader repeats. A table moved by one cell is the control.
//! - **Through the export:** the exported frame with the colour (`E`)
//!   against the lookup applied to the same frame exported without it
//!   (`B`), both decoded by FFmpeg with an explicit matrix and range. `B`
//!   against `E` is the control: the metric sees the colour.
//!
//! The metric of S9-A3: mean absolute difference over every pixel and
//! channel, divided by 255, at most 1 %.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use ae_core::ops::SourceRange;
use ae_core::time::Micros;
use ae_core::timemap::TimeMap;
use ae_export::{
    export_edited, filter_path, Edits, ExportPreset, ExportRequest, ExportSettings, Framing,
};
use ae_frame::colour::{grid, grid_file, parse_cube, ColourParams, Cube};
use ae_frame::Centre;
use ae_media::{available_h264_encoders, classify, probe};
use ae_tasks::CancelToken;

const WIDTH: u32 = 320;
const HEIGHT: u32 = 240;

fn scratch(name: &str) -> PathBuf {
    // A quote and a colon-free accented folder: the path goes inside a
    // filtergraph.
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("cor")
        .join("ação d'água");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

/// A "teal and orange" table of 33³ points: the shadows go to teal, the
/// light to orange, by the luma.
fn teal_and_orange() -> Cube {
    let n = 33;
    let mut text = String::from("TITLE \"Teal and orange\"\nLUT_3D_SIZE 33\n");
    for b in 0..n {
        for g in 0..n {
            for r in 0..n {
                let c = [r, g, b].map(|v| f64::from(v) / f64::from(n - 1));
                let y = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
                let teal = [0.0, 0.42, 0.48];
                let orange = [1.0, 0.62, 0.32];
                let out: Vec<f64> = (0..3)
                    .map(|i| {
                        let target = teal[i] + (orange[i] - teal[i]) * y;
                        c[i] * 0.6 + target * 0.4
                    })
                    .collect();
                text.push_str(&format!("{:.6} {:.6} {:.6}\n", out[0], out[1], out[2]));
            }
        }
    }
    parse_cube(&text).unwrap()
}

/// The three adjustments of S9-A3: (a) the LUT, (b) exposure, contrast and
/// saturation, (c) the LUT at 70 % with (b).
fn adjustments() -> Vec<(&'static str, ColourParams)> {
    let lut = Some(ae_frame::LutRef {
        sha256: "teste".into(),
        title: "Teal and orange".into(),
        size: 33,
    });
    let b = ColourParams {
        exposure: 1.0,
        contrast: 30.0,
        saturation: 150.0,
        ..ColourParams::default()
    };
    vec![
        (
            "a",
            ColourParams {
                lut: lut.clone(),
                ..ColourParams::default()
            },
        ),
        ("b", b.clone()),
        (
            "c",
            ColourParams {
                lut,
                intensity: 70.0,
                ..b
            },
        ),
    ]
}

fn uses_lut(params: &ColourParams) -> Option<Cube> {
    params.lut.as_ref().map(|_| teal_and_orange())
}

/// Gradients and colour bars, as `rgb24`.
fn test_picture() -> Vec<u8> {
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-f", "lavfi", "-i"])
        .arg(format!("testsrc2=size={WIDTH}x{HEIGHT}:rate=1"))
        .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout.len(), (WIDTH * HEIGHT * 3) as usize);
    output.stdout
}

/// FFmpeg's `lut3d` with the table in `file`, on `picture`, no encoding.
fn ffmpeg_lut(picture: &[u8], file: &Path) -> Vec<u8> {
    let input = scratch("imagem.rgb");
    std::fs::write(&input, picture).unwrap();
    let output = Command::new("ffmpeg")
        .args([
            "-v", "error", "-nostdin", "-f", "rawvideo", "-pix_fmt", "rgb24",
        ])
        .args(["-s", &format!("{WIDTH}x{HEIGHT}"), "-i"])
        .arg(&input)
        .arg("-vf")
        .arg(format!("lut3d=file={}:interp=trilinear", filter_path(file)))
        .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

/// The table applied in Rust, as the preview does.
fn rust_lut(picture: &[u8], table: &Cube) -> Vec<u8> {
    picture
        .chunks(3)
        .flat_map(|pixel| {
            let rgb = [0, 1, 2].map(|i| f64::from(pixel[i]) / 255.0);
            table
                .sample(rgb)
                .map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)
        })
        .collect()
}

/// The largest difference of one channel of one pixel, in levels.
fn largest(a: &[u8], b: &[u8]) -> u8 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .map(|(x, y)| x.abs_diff(*y))
        .max()
        .unwrap_or(0)
}

/// Mean absolute difference over every pixel and channel, in % of 255.
fn difference(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    let sum: u64 = a
        .iter()
        .zip(b)
        .map(|(x, y)| u64::from(x.abs_diff(*y)))
        .sum();
    sum as f64 / a.len() as f64 / 255.0 * 100.0
}

#[test]
fn ffmpeg_and_the_lookup_agree_without_encoding() {
    let picture = test_picture();
    for (name, params) in adjustments() {
        let lut = uses_lut(&params);
        let table = grid(&params, lut.as_ref());
        let file = grid_file(&scratch("tabelas"), &params, lut.as_ref()).unwrap();
        let ffmpeg = ffmpeg_lut(&picture, &file);
        let rust = rust_lut(&picture, &table);
        let parity = difference(&ffmpeg, &rust);
        let most = largest(&ffmpeg, &rust);
        eprintln!("METRIC s9a3_lossless_{name}_pct {parity:.4}");
        eprintln!("METRIC s9a3_lossless_{name}_max {most}");
        assert!(parity <= 1.0, "({name}) lossless parity {parity:.3} %");
        // The control of the interpolation is per pixel (ADR 0020, item 24,
        // note of S9-T07): the rounding of the last bit, never more.
        assert!(most <= 1, "({name}) a pixel off by {most} levels");
        let changed = difference(&picture, &ffmpeg);
        assert!(
            changed > 1.0,
            "({name}) the colour changes the picture: {changed:.3} %"
        );
    }
    // Controls with (a). The table moved by one cell along red, kept at
    // the edge: a 65-point table moves 4 levels, which the mean of 1 % does
    // not see but the largest pixel does (ADR 0020, item 24, note of
    // S9-T07). Rotating the whole list instead (the S9-T06 control) also
    // wraps the last red point of each row into the next green row.
    let (_, params) = adjustments().remove(0);
    let lut = uses_lut(&params);
    let table = grid(&params, lut.as_ref());
    let file = grid_file(&scratch("tabelas"), &params, lut.as_ref()).unwrap();
    let ffmpeg = ffmpeg_lut(&picture, &file);
    let mut moved = table.clone();
    let n = table.size;
    for b in 0..n {
        for g in 0..n {
            for r in 0..n {
                moved.data[r + g * n + b * n * n] =
                    table.data[(r + 1).min(n - 1) + g * n + b * n * n];
            }
        }
    }
    let moved_lut = rust_lut(&picture, &moved);
    let off = difference(&ffmpeg, &moved_lut);
    let off_most = largest(&ffmpeg, &moved_lut);
    eprintln!("METRIC s9a3_control_moved_pct {off:.4}");
    eprintln!("METRIC s9a3_control_moved_max {off_most}");
    assert!(off_most > 1, "a table moved by one cell: {off_most} levels");
    let mut rotated = table.clone();
    rotated.data.rotate_left(1);
    let rotated_off = difference(&ffmpeg, &rust_lut(&picture, &rotated));
    eprintln!("METRIC s9a3_control_rotated_pct {rotated_off:.4}");
}

/// A fixture of S9-A3: name, file, size.
struct Fixture {
    name: &'static str,
    path: PathBuf,
    width: u32,
    height: u32,
}

/// The fixtures of ADR 0020, item 24: the speech base and the HLG file of
/// `cargo xtask fixtures`, copied (the tests never touch the originals),
/// and a small coloured test picture, dense with colour edges.
fn fixtures() -> Vec<Fixture> {
    let picture = scratch("imagem colorida.mp4");
    if !picture.exists() {
        let status = Command::new("ffmpeg")
            .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"])
            .arg(format!("testsrc2=size={WIDTH}x{HEIGHT}:rate=25:duration=4"))
            .args([
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000:duration=4",
            ])
            .args(["-c:v", "mpeg4", "-q:v", "2", "-c:a", "aac"])
            .arg(&picture)
            .status()
            .unwrap();
        assert!(status.success());
    }
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    let copy = |name: &str| {
        let from = repo.join(name);
        assert!(
            from.exists(),
            "{} is missing: run cargo xtask fixtures",
            from.display()
        );
        let to = scratch(name);
        if !to.exists() {
            std::fs::copy(&from, &to).unwrap();
        }
        to
    };
    vec![
        Fixture {
            name: "speech",
            path: copy("fala-base.mp4"),
            width: 1280,
            height: 720,
        },
        Fixture {
            name: "picture",
            path: picture,
            width: WIDTH,
            height: HEIGHT,
        },
        Fixture {
            name: "hlg",
            path: copy("fala-hdr-hlg.mp4"),
            width: 1280,
            height: 720,
        },
    ]
}

fn middle(_: Micros) -> Centre {
    Centre { x: 0.0, y: 0.0 }
}

/// Exports 1.0 to 3.0 s of `fixture` with the table in `grid` (the
/// neutral table for `B`).
fn export(fixture: &Fixture, name: &str, grid: Option<&Path>) -> Option<PathBuf> {
    let encoders = available_h264_encoders(Path::new("ffmpeg"));
    if encoders.is_empty() {
        assert!(
            std::env::var_os("AE_REQUIRE_H264").is_none(),
            "no H.264 encoder available, and AE_REQUIRE_H264 asks for a real export"
        );
        eprintln!("skipped: no H.264 encoder available");
        return None;
    }
    let input = &fixture.path;
    let info = probe(Path::new("ffprobe"), input).unwrap();
    let flags = classify(&info, input);
    let output = scratch(&format!("{} {name}.mp4", fixture.name));
    let _ = std::fs::remove_file(&output);
    let request = ExportRequest {
        ffmpeg: Path::new("ffmpeg"),
        ffprobe: Path::new("ffprobe"),
        input,
        output: &output,
        info: &info,
        flags: &flags,
        voice_track: 0,
        encoders: &encoders,
        settings: ExportSettings {
            preset: ExportPreset::Original,
            frame_rate: None,
            quality: Some(ae_export::Quality::Bitrate(12_000)),
        },
    };
    let cuts = TimeMap::from_cuts(
        info.duration,
        &[
            SourceRange::new(Micros::ZERO, Micros::from_millis(1000)),
            SourceRange::new(Micros::from_millis(3000), info.duration),
        ],
    );
    export_edited(
        &request,
        &Edits {
            cuts: &cuts,
            gains: &[],
            subtitles: None,
            sound: None,
            voice: None,
            effects: None,
            overlays: &[],
            bumpers: Default::default(),
            framing: grid.map(|grid| Framing {
                reframe: None,
                zooms: &[],
                follow: &middle,
                colour: Some(grid),
            }),
        },
        &CancelToken::new(),
        |_| {},
    )
    .unwrap();
    Some(output)
}

/// One frame, decoded with the matrix and the range said explicitly: those
/// the webview reads the file with (ADR 0032, items 1 and 12), its marks or,
/// without them, its coded height.
fn decoded(fixture: &Fixture, file: &Path, at_ms: i64) -> Vec<u8> {
    let video = probe(Path::new("ffprobe"), file).unwrap().video.unwrap();
    let (matrix, range) = ae_media::file_colour(&video);
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-ss"])
        .arg(format!("{}.{:03}", at_ms / 1000, at_ms % 1000))
        .arg("-i")
        .arg(file)
        .args([
            "-frames:v",
            "1",
            "-vf",
            &format!("scale=in_color_matrix={matrix}:in_range={range},format=rgb24"),
            "-f",
            "rawvideo",
            "-",
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        output.stdout.len(),
        (fixture.width * fixture.height * 3) as usize
    );
    output.stdout
}

/// The arithmetic of the colour through the export, with the lookup in
/// Rust standing for the preview shader: against the export through the
/// neutral table, which takes the same way through RGB as `E`, so the
/// comparison sees the colour and not the second pass of the 4:2:0
/// chroma. This is a guard of the colour arithmetic, not S9-A3 itself:
/// the criterion compares the real shader on the export without colour
/// (`e2e/colour-parity.spec.ts`, ADR 0020, item 24, note of S9-T07). The
/// chroma pass is measured too, as the plain export against the neutral
/// one, and the lookup on the plain export is reported.
#[test]
fn guard_the_colour_arithmetic_through_the_neutral_export() {
    let neutral = grid_file(&scratch("tabelas"), &ColourParams::default(), None).unwrap();
    for fixture in fixtures() {
        let Some(b_file) = export(&fixture, "neutra", Some(&neutral)) else {
            return;
        };
        // Diagnostic, outside the criterion: the plain export (no RGB pass).
        let plain = export(&fixture, "sem cor", None).unwrap();
        let mut pass: f64 = 0.0;
        for at_ms in [200, 600, 1000, 1400, 1800] {
            let a = decoded(&fixture, &plain, at_ms);
            let b = decoded(&fixture, &b_file, at_ms);
            pass = pass.max(difference(&a, &b));
        }
        eprintln!(
            "METRIC s9a3_chroma_pass_{}_worst_pct {pass:.4}",
            fixture.name
        );
        for (name, params) in adjustments() {
            let lut = uses_lut(&params);
            let table = grid(&params, lut.as_ref());
            let file = grid_file(&scratch("tabelas"), &params, lut.as_ref()).unwrap();
            let e_file = export(&fixture, &format!("cor {name}"), Some(&file)).unwrap();
            let mut worst: f64 = 0.0;
            let mut against_plain: f64 = 0.0;
            for at_ms in [200, 600, 1000, 1400, 1800] {
                let b = decoded(&fixture, &b_file, at_ms);
                let e = decoded(&fixture, &e_file, at_ms);
                let parity = difference(&rust_lut(&b, &table), &e);
                worst = worst.max(parity);
                let a = decoded(&fixture, &plain, at_ms);
                against_plain = against_plain.max(difference(&rust_lut(&a, &table), &e));
                let control = difference(&b, &e);
                assert!(
                    control > 1.0,
                    "({}, {name}, {at_ms} ms) the metric sees the colour: {control:.3} %",
                    fixture.name
                );
            }
            eprintln!(
                "METRIC s9a3_export_{}_{name}_worst_pct {worst:.4}",
                fixture.name
            );
            eprintln!(
                "METRIC s9a3_against_plain_{}_{name}_worst_pct {against_plain:.4}",
                fixture.name
            );
            assert!(
                worst <= 1.0,
                "({}, {name}) worst frame {worst:.3} %",
                fixture.name
            );
        }
    }
}

/// The table of `table` moved by one cell along red: the control of the
/// preview measurement that shows the metric sees an interpolation error.
fn shifted(table: &Cube) -> Vec<f32> {
    let n = table.size;
    let mut out = Vec::with_capacity(n * n * n * 3);
    for b in 0..n {
        for g in 0..n {
            for r in 0..n {
                let point = table.data[(r + 1).min(n - 1) + g * n + b * n * n];
                out.extend(point.map(|v| v as f32));
            }
        }
    }
    out
}

fn write_f32(path: &Path, values: &[f32]) {
    let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    std::fs::write(path, bytes).unwrap();
}

/// Writes everything the S9-A3 measurement of the preview shader needs
/// into the folder `PARECEREDIT_COLOUR_DUMP` names (ADR 0020, item 24):
/// for each fixture and frame, `B` exported without colour, `B` through
/// the neutral table and `E` for each adjustment, decoded by FFmpeg to
/// `rgb24`; the tables as the preview reads them; the test picture and
/// `lut3d` on it, without encoding; the export without colour itself, for
/// the webview's decoder; and `manifest.json`. The Playwright test
/// `e2e/colour-parity.spec.ts` runs the real shader on them.
#[test]
#[ignore = "run by `cargo xtask accept --sprint 9` with PARECEREDIT_COLOUR_DUMP"]
fn dump_frames_for_the_preview_shader() {
    let Some(dump) = std::env::var_os("PARECEREDIT_COLOUR_DUMP").map(PathBuf::from) else {
        panic!("PARECEREDIT_COLOUR_DUMP names the folder to write");
    };
    let _ = std::fs::remove_dir_all(&dump);
    std::fs::create_dir_all(dump.join("tables")).unwrap();
    let tables = scratch("tabelas");
    let mut adjustments_json = Vec::new();
    for (name, params) in adjustments() {
        let lut = uses_lut(&params);
        let binary = ae_frame::colour::grid_binary_file(&tables, &params, lut.as_ref()).unwrap();
        std::fs::copy(&binary, dump.join(format!("tables/{name}.f32"))).unwrap();
        adjustments_json.push(serde_json::json!(name));
    }
    // The shifted control, from the table of (a) as the export reads it.
    let (_, a) = adjustments().into_iter().next().unwrap();
    let a_lut = uses_lut(&a);
    let a_text = grid_file(&tables, &a, a_lut.as_ref()).unwrap();
    let a_table = parse_cube(&std::fs::read_to_string(&a_text).unwrap()).unwrap();
    write_f32(&dump.join("tables/a-shifted.f32"), &shifted(&a_table));
    // Lossless parity: the test picture and lut3d on it.
    let picture = test_picture();
    std::fs::create_dir_all(dump.join("lossless")).unwrap();
    std::fs::write(dump.join("lossless/source.rgb"), &picture).unwrap();
    for (name, params) in adjustments() {
        let lut = uses_lut(&params);
        let file = grid_file(&tables, &params, lut.as_ref()).unwrap();
        std::fs::write(
            dump.join(format!("lossless/{name}.rgb")),
            ffmpeg_lut(&picture, &file),
        )
        .unwrap();
    }
    let neutral = grid_file(&tables, &ColourParams::default(), None).unwrap();
    let mut fixtures_json = Vec::new();
    let frames = [200, 600, 1000, 1400, 1800];
    for fixture in fixtures() {
        let Some(neutral_file) = export(&fixture, "neutra", Some(&neutral)) else {
            panic!("the measurement needs an H.264 encoder");
        };
        let plain = export(&fixture, "sem cor", None).unwrap();
        let folder = dump.join(fixture.name);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::copy(&plain, folder.join("plain.mp4")).unwrap();
        let mut coloured = Vec::new();
        for (name, params) in adjustments() {
            let lut = uses_lut(&params);
            let file = grid_file(&tables, &params, lut.as_ref()).unwrap();
            coloured.push((
                name,
                export(&fixture, &format!("cor {name}"), Some(&file)).unwrap(),
            ));
        }
        for at_ms in frames {
            std::fs::write(
                folder.join(format!("{at_ms}-plain.rgb")),
                decoded(&fixture, &plain, at_ms),
            )
            .unwrap();
            std::fs::write(
                folder.join(format!("{at_ms}-neutral.rgb")),
                decoded(&fixture, &neutral_file, at_ms),
            )
            .unwrap();
            for (name, file) in &coloured {
                std::fs::write(
                    folder.join(format!("{at_ms}-{name}.rgb")),
                    decoded(&fixture, file, at_ms),
                )
                .unwrap();
            }
        }
        fixtures_json.push(serde_json::json!({
            "name": fixture.name,
            "width": fixture.width,
            "height": fixture.height,
        }));
    }
    let manifest = serde_json::json!({
        "size": ae_frame::colour::GRID_SIZE,
        "picture": { "width": WIDTH, "height": HEIGHT },
        "adjustments": adjustments_json,
        "fixtures": fixtures_json,
        "frames_ms": frames,
    });
    std::fs::write(
        dump.join("manifest.json"),
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();
}
