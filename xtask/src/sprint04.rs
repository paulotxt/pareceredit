//! Acceptance measurements of Sprint 4 (subtitles).

use std::fs;
use std::path::Path;
use std::process::Command;

use ae_subtitles::{
    builtin_fonts, builtin_templates, Canvas, Caption, CaptionWord, Engine, Scene, Template,
    BUILTIN_FONT_FILES,
};
use anyhow::{bail, Context, Result};

use crate::accept::Metric;

/// Instants of the parity scene (output time, microseconds): entries,
/// highlights, word-by-word steps and exits of both blocks.
const PARITY_TIMES_US: [i64; 12] = [
    1_000_000, 1_030_000, 1_090_000, 1_500_000, 1_950_000, 2_600_000, 3_100_000, 3_950_000,
    4_200_000, 4_700_000, 5_300_000, 5_980_000,
];

fn word(text: &str, start_ms: i64, end_ms: i64) -> CaptionWord {
    CaptionWord {
        text: text.into(),
        start_us: start_ms * 1000,
        end_us: end_ms * 1000,
    }
}

/// Two blocks in pt-BR with accents: the first on two lines, the second on one.
fn parity_scene(template: Template) -> Scene {
    let first = Caption {
        start_us: 1_000_000,
        end_us: 4_000_000,
        lines: vec![
            vec![
                word("Olá,", 1000, 1300),
                word("pessoal,", 1300, 1800),
                word("sejam", 1900, 2200),
                word("bem-vindos", 2200, 2800),
            ],
            vec![
                word("à", 2800, 2900),
                word("edição", 2900, 3300),
                word("de", 3300, 3400),
                word("vídeo!", 3400, 3900),
            ],
        ],
        style: None,
    };
    let second = Caption {
        start_us: 4_100_000,
        end_us: 6_000_000,
        lines: vec![vec![
            word("Isso", 4100, 4500),
            word("muda", 4500, 5000),
            word("tudo", 5000, 5900),
        ]],
        style: None,
    };
    Scene {
        template,
        captions: vec![first, second],
    }
}

/// Builds the WebAssembly module of the subtitle engine.
pub(crate) fn build_wasm(root: &Path) -> Result<std::path::PathBuf> {
    let status = Command::new(env!("CARGO"))
        .args(["build", "--quiet", "--release", "-p", "ae-subtitles"])
        .args(["--target", "wasm32-unknown-unknown"])
        .current_dir(root)
        .status()
        .context("failed to start cargo")?;
    if !status.success() {
        bail!("the wasm build of ae-subtitles failed");
    }
    Ok(root.join("target/wasm32-unknown-unknown/release/ae_subtitles.wasm"))
}

/// S4-paridade: every built-in template, at entry, highlight, word-by-word
/// and exit instants, drawn by the native and the WebAssembly builds.
fn parity_metric(root: &Path, work: &Path) -> Result<Metric> {
    let wasm = build_wasm(root)?;
    let (width, height) = (1080u32, 1920u32);
    let mut engine = Engine::new(builtin_fonts());
    let mut frames = 0usize;
    let mut drawn = 0usize;
    let mut different = 0usize;
    let mut differing_frames = Vec::new();
    for template in builtin_templates() {
        let id = template.id.clone();
        let scene = parity_scene(template);
        let dir = work.join(format!("paridade-{id}"));
        fs::create_dir_all(&dir)?;
        let scene_file = dir.join("cena.json");
        fs::write(&scene_file, serde_json::to_vec(&scene)?)?;
        let output = Command::new("node")
            .arg(root.join("xtask/scripts/subtitle-scene.mjs"))
            .arg(&wasm)
            .arg(&scene_file)
            .args([width.to_string(), height.to_string()])
            .arg(&dir)
            .args(
                BUILTIN_FONT_FILES
                    .iter()
                    .map(|f| root.join("assets/fonts").join(f)),
            )
            .arg("--")
            .args(PARITY_TIMES_US.iter().map(i64::to_string))
            .output()
            .context("failed to run node")?;
        if !output.status.success() {
            bail!(
                "the wasm render of {id} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        for at in PARITY_TIMES_US {
            let mut canvas = Canvas::new(width, height);
            engine.render_scene(&scene, at, &mut canvas);
            let native = canvas.pixels();
            let from_wasm = fs::read(dir.join(format!("{at}.rgba")))?;
            if from_wasm.len() != native.len() {
                bail!("{id} at {at} us: frame sizes differ");
            }
            let ink = native
                .chunks_exact(4)
                .zip(from_wasm.chunks_exact(4))
                .filter(|(a, b)| a[3] > 0 || b[3] > 0)
                .count();
            let differ = native
                .chunks_exact(4)
                .zip(from_wasm.chunks_exact(4))
                .filter(|(a, b)| a != b)
                .count();
            frames += 1;
            drawn += ink;
            different += differ;
            if differ > 0 {
                differing_frames.push(format!("{id}@{}ms", at / 1000));
            }
        }
    }
    Ok(Metric {
        id: "S4-paridade".into(),
        description:
            "pixels that differ between native and wasm, all templates and animation instants"
                .into(),
        value: different as f64,
        unit: "pixels".into(),
        target: "= 0, and something drawn".into(),
        pass: different == 0 && drawn > 0,
        note: Some(if differing_frames.is_empty() {
            format!("{frames} frames at {width}x{height}, {drawn} drawn pixels, all identical")
        } else {
            format!(
                "{different} of {drawn} drawn pixels differ, in {}",
                differing_frames.join(", ")
            )
        }),
    })
}

pub fn measure(root: &Path) -> Result<Vec<Metric>> {
    let work = root.join("target/accept/sprint04");
    if work.exists() {
        fs::remove_dir_all(&work)?;
    }
    fs::create_dir_all(&work)?;
    Ok(vec![parity_metric(root, &work)?])
}
