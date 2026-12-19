//! ADR 0031, item 12 (amended): the slice of an overlay of the sequence
//! over a piece that starts in the middle of its fade gives, frame by
//! frame, the opacity of the formula of item 10.
//!
//! The piece starts at frame 33 of the program, at 30 fps; the overlay
//! goes from 1 s to 3 s, fades in for 400 ms (frames 30 to 41) and has an
//! opacity of 0.8. Its picture is white over black, in a folder with an
//! accent and a space. The opacity measured is `(O − B) / (C − B)` on the
//! red channel, with `B` the piece at opacity 0 and `C` at opacity 1, read
//! as RGB after the `yuv420p` of the graph: white over black goes through
//! the luma alone. The opacity, the mix and the luma are each rounded to
//! 8 bits; together they measured up to 1.5/255, and the test allows 2/255.
//! Control: the same slice placed one frame off (a slice that counts its
//! frames from the wrong start) is off by about 0.8/12 on the ramp, far
//! over 2/255, and must fail.

// The clippy.toml exemption only covers `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use ae_core::sequence::overlay_alpha;
use ae_core::time::Rational;
use ae_export::{sequence_slice_graph, slice_alpha, SequenceSlice};

const WIDTH: u32 = 32;
const HEIGHT: u32 = 18;
const FRAMES: i64 = 12;
const FIRST: i64 = 33;

fn work() -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fatia da sequência");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn ffmpeg(args: &[&std::ffi::OsStr]) -> Vec<u8> {
    let output = Command::new("ffmpeg").args(args).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

/// The red channel of each frame of the piece with the slice at `alpha`.
fn piece(dir: &Path, picture: &Path, alpha: String, name: &str) -> Vec<f64> {
    let rate = Rational::new(30, 1).unwrap();
    let slices = [SequenceSlice {
        path: picture,
        x: 0.5,
        y: 0.5,
        width: Some(1.0),
        alpha,
        frames: (0, FRAMES),
    }];
    let prefix = dir.join(name);
    let (inputs, graph, label) = sequence_slice_graph(
        &slices,
        "base",
        1,
        (WIDTH, FRAMES, rate),
        &prefix,
        ae_export::SliceColour {
            matrix: "bt709",
            range: "tv",
            marks: "null",
        },
    )
    .unwrap();
    let graph_file = dir.join(format!("{name}.txt"));
    std::fs::write(&graph_file, format!("[0:v]format=yuv420p[base]{graph}")).unwrap();
    let mut args: Vec<std::ffi::OsString> = ["-v", "error", "-f", "lavfi", "-i"]
        .map(Into::into)
        .to_vec();
    args.push(format!("color=black:s={WIDTH}x{HEIGHT}:r=30:d=0.4").into());
    for input in &inputs {
        args.extend(input.options.iter().map(Into::into));
        args.push("-i".into());
        args.push(input.path.into());
    }
    args.push("-/filter_complex".into());
    args.push(graph_file.into());
    args.extend(
        [
            "-map",
            &format!("[{label}]"),
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "-",
        ]
        .map(Into::into),
    );
    let refs: Vec<&std::ffi::OsStr> = args.iter().map(|arg| arg.as_os_str()).collect();
    let pixels = ffmpeg(&refs);
    let frame = (WIDTH * HEIGHT * 3) as usize;
    assert_eq!(pixels.len(), frame * FRAMES as usize);
    // The middle of the picture, away from the chroma of the edges.
    let at = ((HEIGHT / 2 * WIDTH + WIDTH / 2) * 3) as usize;
    pixels
        .chunks(frame)
        .map(|frame| f64::from(frame[at]))
        .collect()
}

#[test]
fn a_slice_that_starts_in_the_middle_of_the_fade_follows_the_formula() {
    let dir = work();
    let picture = dir.join("branco.png");
    ffmpeg(
        &[
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "color=white:s=32x18",
            "-frames:v",
            "1",
        ]
        .map(std::ffi::OsStr::new)
        .into_iter()
        .chain([picture.as_os_str()])
        .collect::<Vec<_>>(),
    );
    let rate = Rational::new(30, 1).unwrap();
    let span = (1_000_000, 3_000_000);
    let fades = (400_000, 250_000);
    let measured = piece(
        &dir,
        &picture,
        slice_alpha(span, fades, 0.8, FIRST, rate),
        "fatia",
    );
    let under = piece(&dir, &picture, "0".to_owned(), "sem");
    let over = piece(&dir, &picture, "1".to_owned(), "cheia");
    let worst_of = |measured: &[f64]| {
        let mut worst: f64 = 0.0;
        for j in 0..FRAMES as usize {
            let alpha = (measured[j] - under[j]) / (over[j] - under[j]);
            let expected = overlay_alpha(FIRST + j as i64, rate, span, fades, 0.8);
            worst = worst.max((alpha - expected).abs());
            println!(
                "frame {}: {alpha:.4} against {expected:.4}",
                FIRST + j as i64
            );
        }
        worst
    };
    let worst = worst_of(&measured);
    let shifted = piece(
        &dir,
        &picture,
        slice_alpha(span, fades, 0.8, FIRST + 1, rate),
        "deslocada",
    );
    let control = worst_of(&shifted);
    println!("METRIC sequence_slice_worst={worst:.5} control_one_frame_off={control:.5}");
    assert!(worst <= 2.0 / 255.0, "worst {worst}");
    assert!(control > 2.0 / 255.0, "the control passed: {control}");
}
