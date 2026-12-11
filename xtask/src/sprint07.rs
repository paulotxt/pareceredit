//! Sprint 7 acceptance: the loudness of the sound effects library and of
//! imported sounds, measured by FFmpeg (rule of
//! docs/adr/0017-decisoes-da-sprint-7.md, item 4), and the test suites that
//! carry S7-A1, S7-A2 and S7-A4, run and counted here.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use ae_analysis::measure_loudness;
use ae_effects::{ensure_builtin, import_sound, Category, MAX_TRUE_PEAK_DBTP, TARGET_LUFS};
use ae_tasks::CancelToken;
use anyhow::{bail, Context, Result};

use crate::accept::Metric;

/// Largest distance from the target, in LU (S7-A3).
const TOLERANCE_LU: f64 = 1.0;

/// One file measured by `ebur128`.
struct Measured {
    name: String,
    lufs: f64,
    true_peak: f64,
}

fn measure_file(path: &Path, name: &str) -> Result<Measured> {
    let loudness = measure_loudness(Path::new("ffmpeg"), path, 0, &CancelToken::new())
        .with_context(|| format!("ffmpeg could not measure {name}"))?;
    let Some(integrated) = loudness.integrated_mlufs else {
        bail!("{name}: no integrated loudness (silent or too short)");
    };
    Ok(Measured {
        name: name.to_owned(),
        lufs: f64::from(integrated) / 1000.0,
        true_peak: f64::from(loudness.true_peak_mdbtp.unwrap_or(i32::MIN)) / 1000.0,
    })
}

/// The worst distance from the target, with the file it belongs to.
fn worst(measured: &[Measured]) -> (f64, String) {
    measured
        .iter()
        .map(|m| ((m.lufs - TARGET_LUFS).abs(), m.name.clone()))
        .fold((0.0, String::new()), |best, item| {
            if item.0 > best.0 {
                item
            } else {
                best
            }
        })
}

fn loudness_metric(id: &str, description: &str, measured: &[Measured]) -> Metric {
    let (distance, file) = worst(measured);
    let lowest = measured
        .iter()
        .map(|m| m.lufs)
        .fold(f64::INFINITY, f64::min);
    let highest = measured
        .iter()
        .map(|m| m.lufs)
        .fold(f64::NEG_INFINITY, f64::max);
    let peak = measured
        .iter()
        .map(|m| m.true_peak)
        .fold(f64::NEG_INFINITY, f64::max);
    let peak_ok = peak <= MAX_TRUE_PEAK_DBTP + 0.05;
    Metric {
        id: id.to_owned(),
        description: description.to_owned(),
        value: distance,
        unit: "LU".to_owned(),
        target: format!("<= {TOLERANCE_LU} de {TARGET_LUFS} LUFS"),
        pass: !measured.is_empty() && distance <= TOLERANCE_LU,
        note: Some(format!(
            "{} arquivos; integrado de {lowest:.1} a {highest:.1} LUFS; pior: {file}; \
             true peak máximo {peak:.1} dBTP ({} do teto de {MAX_TRUE_PEAK_DBTP} dBTP, \
             registrado sem entrar no critério)",
            measured.len(),
            if peak_ok { "abaixo" } else { "ACIMA" },
        )),
    }
}

/// S7-A3, library: the 40 sounds generated into a fresh folder.
fn library_metric(work: &Path) -> Result<Metric> {
    let library = work.join("biblioteca");
    let sounds = ensure_builtin(&library).context("the library could not be generated")?;
    if sounds.len() != Category::ALL.len() * 4 {
        bail!("the library has {} sounds, not 40", sounds.len());
    }
    let measured = sounds
        .iter()
        .map(|sound| measure_file(&sound.path, &sound.id))
        .collect::<Result<Vec<_>>>()?;
    Ok(loudness_metric(
        "S7-A3",
        "loudness dos 40 sons da biblioteca, medido pelo ebur128 do FFmpeg",
        &measured,
    ))
}

/// A stretch of a fixture (or a tone), written into the work folder: the
/// fixtures are never imported in place, and an import takes at most 30 s.
fn source_sound(root: &Path, dir: &Path, name: &str, input: &[&str]) -> Result<PathBuf> {
    let out = dir.join(name);
    let mut command = Command::new("ffmpeg");
    command.current_dir(root).args(["-v", "error", "-y"]);
    command.args(input);
    command.arg(&out).stdin(Stdio::null());
    let status = command.status().context("failed to start ffmpeg")?;
    if !status.success() {
        bail!("ffmpeg could not write {name}");
    }
    Ok(out)
}

/// S7-A3, imported sounds: a stretch of speech under an accented path, quiet
/// and loud tones, each imported with a license and measured as copied.
fn import_metric(root: &Path, work: &Path) -> Result<Metric> {
    let sources = work.join("sons do usuário");
    let copies = work.join("importados");
    fs::create_dir_all(&sources)?;
    let speech = root.join("tests/fixtures/ação e vídeos/fala base.mp4");
    let speech = speech.to_string_lossy().into_owned();
    let files = [
        (
            source_sound(
                root,
                &sources,
                "trecho de fala.wav",
                &["-ss", "2", "-t", "6", "-i", &speech, "-vn", "-ac", "2"],
            )?,
            Category::Ambient,
        ),
        (
            source_sound(
                root,
                &sources,
                "tom baixo.flac",
                &[
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=440:duration=2,volume=-40dB",
                ],
            )?,
            Category::Riser,
        ),
        (
            source_sound(
                root,
                &sources,
                "estalo alto.wav",
                &[
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=2000:duration=0.2,volume=8",
                ],
            )?,
            Category::Click,
        ),
    ];
    let mut measured = Vec::new();
    for (file, category) in &files {
        let before = fs::read(file)?;
        let name = file
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        let sound = import_sound(
            Path::new("ffmpeg"),
            file,
            &copies,
            &name,
            *category,
            "gravação de teste do aceite",
            &CancelToken::new(),
        )
        .with_context(|| format!("{name} could not be imported"))?;
        // Invariant 1: what the user chose is never written.
        if fs::read(file)? != before {
            bail!("{name} changed while it was imported");
        }
        measured.push(measure_file(&sound.path, &name)?);
    }
    Ok(loudness_metric(
        "S7-A3-importados",
        "loudness das cópias normalizadas de 3 sons importados (fala, tom baixo, estalo alto)",
        &measured,
    ))
}

/// Runs one test target and counts what passed; it passes when the target
/// ran at least `minimum` tests and none failed.
pub(crate) fn tests_metric(
    root: &Path,
    id: &str,
    description: &str,
    args: &[&str],
    minimum: u32,
) -> Result<Metric> {
    let output = Command::new("cargo")
        .current_dir(root)
        .arg("test")
        .args(args)
        // A test without an H.264 encoder fails instead of passing empty.
        .env("AE_REQUIRE_H264", "1")
        .stdin(Stdio::null())
        .output()
        .context("failed to start cargo test")?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let (mut passed, mut failed) = (0u32, 0u32);
    for line in stdout.lines() {
        let Some(rest) = line.strip_prefix("test result: ") else {
            continue;
        };
        for part in rest.split(';') {
            let mut words = part.split_whitespace();
            let count = words.find_map(|w| w.parse::<u32>().ok());
            let what = part.trim_end();
            if let Some(count) = count {
                if what.ends_with("passed") {
                    passed += count;
                } else if what.ends_with("failed") {
                    failed += count;
                }
            }
        }
    }
    let pass = output.status.success() && failed == 0 && passed >= minimum;
    Ok(Metric {
        id: id.to_owned(),
        description: description.to_owned(),
        value: f64::from(passed),
        unit: "testes".to_owned(),
        target: format!(">= {minimum}, 0 falhas"),
        pass,
        note: Some(format!(
            "cargo test {}: {passed} passaram, {failed} falharam",
            args.join(" ")
        )),
    })
}

pub fn measure(root: &Path) -> Result<Vec<Metric>> {
    let work = root.join("target/accept/sprint07");
    if work.exists() {
        fs::remove_dir_all(&work)?;
    }
    fs::create_dir_all(&work)?;
    let mut metrics = vec![library_metric(&work)?, import_metric(root, &work)?];
    metrics.push(tests_metric(
        root,
        "S7-A1",
        "proptest das regras (orçamento, intervalo, sem repetição, fala) e motor de sugestões",
        &["-p", "ae-effects", "--lib", "--test", "suggest"],
        10,
    )?);
    metrics.push(tests_metric(
        root,
        "S7-A2",
        "efeitos ancorados em palavras seguem os cortes e somem com a palavra cortada",
        &["-p", "ae-effects", "--test", "project"],
        1,
    )?);
    metrics.push(tests_metric(
        root,
        "S7-A4",
        "desativar, substituir e excluir um efeito: no PCM do bus e numa exportação real",
        &["-p", "ae-effects", "--test", "bus", "--test", "export"],
        4,
    )?);
    metrics.push(tests_metric(
        root,
        "S7-A4-exportacao",
        "efeitos na exportação: loudness da voz tratada mantido, mídia sem som ganha o som",
        &["-p", "ae-export", "--test", "export", "effects_"],
        2,
    )?);
    metrics.push(tests_metric(
        root,
        "S7-A4-lote",
        "o lote exporta os efeitos do projeto e para com o nome de um som ausente",
        &["-p", "ae-batch", "--test", "effects"],
        2,
    )?);
    Ok(metrics)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_worst_file_is_the_farthest_from_the_target() {
        let m = |name: &str, lufs: f64| Measured {
            name: name.to_owned(),
            lufs,
            true_peak: -3.0,
        };
        let measured = [m("a", -18.2), m("b", -16.9), m("c", -18.0)];
        let (distance, file) = worst(&measured);
        assert!((distance - 1.1).abs() < 1e-9);
        assert_eq!(file, "b");
        assert!(!loudness_metric("x", "", &measured).pass);
        assert!(loudness_metric("x", "", &measured[..1]).pass);
        assert!(!loudness_metric("x", "", &[]).pass);
    }
}
