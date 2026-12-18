//! Sprint 10 acceptance (rules of docs/adr/0022-decisoes-da-sprint-10.md,
//! fixed before measuring):
//!
//! - S10-A1: the `METRIC` lines of `ae-interop --test roundtrip`: each case
//!   written in the three formats, read back by an independent parser and
//!   compared with the frames the time map keeps, with a cut moved by one
//!   frame as the control;
//! - S10-A2: the `METRIC` lines of `ae-audio --test sync`: copies of the
//!   fixture shifted by known offsets, the worst error against one frame of
//!   the 30 fps fixture, with noise and a tone refused and the zero offset
//!   failing as controls;
//! - S10-A3: the `METRIC` lines of `ae-export --test caption_alpha`: the
//!   alpha video laid over the export without subtitles, against the export
//!   with them, with the bare export and a shifted overlay as controls;
//! - the brand kits, the openers and the glossary (tests), the CLI options
//!   on a real project, the WebAssembly parity of the new templates and the
//!   data invariant on the app (INV-dados, back as the Sprint 9 report said).

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{bail, Context, Result};
use serde_json::Value;

use crate::accept::Metric;
use crate::sprint01::{build_cli, run_ae, FlowStep};
use crate::sprint07::tests_metric;

/// One frame of the 30 fps fixture, in milliseconds (S10-A2).
const FRAME_MS: f64 = 1000.0 / 30.0;
/// Mean difference per frame, in % (S10-A3).
const ALPHA_LIMIT_PCT: f64 = 0.5;
/// Offset of the shifted copy used by the CLI check, in seconds.
const CLI_OFFSET_S: f64 = 1.5;

/// One `METRIC` line: its label (`s10a1`...), the words without `=` and the
/// `key=value` pairs.
#[derive(Debug, Default)]
pub(crate) struct MetricLine {
    pub(crate) label: String,
    pub(crate) words: Vec<String>,
    pub(crate) values: BTreeMap<String, String>,
}

impl MetricLine {
    pub(crate) fn number(&self, key: &str) -> Option<f64> {
        self.values
            .get(key)
            .and_then(|value| value.trim_end_matches(['s', '%']).parse().ok())
            .or_else(|| {
                self.values
                    .get(key)
                    .and_then(|value| value.trim_end_matches("ms").parse().ok())
            })
    }
}

/// The `METRIC` lines in `stdout`. With `--nocapture`, libtest writes
/// `test <name> ... ` before the first line a test prints, on the same line,
/// so each line is read from where `METRIC` starts.
fn metric_lines(stdout: &str) -> Vec<MetricLine> {
    stdout
        .lines()
        .filter_map(|line| line.split_once("METRIC ").map(|(_, rest)| rest))
        .map(|rest| {
            let mut tokens = rest.split_whitespace();
            let mut line = MetricLine {
                label: tokens.next().unwrap_or_default().to_owned(),
                ..MetricLine::default()
            };
            for token in tokens {
                match token.split_once('=') {
                    Some((key, value)) => {
                        line.values.insert(key.to_owned(), value.to_owned());
                    }
                    None => line.words.push(token.to_owned()),
                }
            }
            line
        })
        .collect()
}

/// Runs one integration test with its output, keeps it in `logs/` and
/// returns its `METRIC` lines and whether it passed.
pub(crate) fn run_metric_test(
    root: &Path,
    krate: &str,
    test: &str,
) -> Result<(Vec<MetricLine>, bool)> {
    let output = Command::new(env!("CARGO"))
        .current_dir(root)
        .args(["test", "-p", krate, "--test", test, "--"])
        // The METRIC lines of two tests must not interleave.
        .args(["--nocapture", "--test-threads=1"])
        // A test without an H.264 encoder fails instead of passing empty.
        .env("AE_REQUIRE_H264", "1")
        .stdin(Stdio::null())
        .output()
        .context("failed to start cargo test")?;
    let log = root.join(format!("logs/accept-s10-{test}.log"));
    fs::write(&log, [&output.stdout[..], &output.stderr[..]].concat())?;
    let lines = metric_lines(&String::from_utf8_lossy(&output.stdout));
    if lines.is_empty() {
        bail!(
            "`{krate} --test {test}` printed no METRIC line: see {}",
            log.display()
        );
    }
    Ok((lines, output.status.success()))
}

fn interop_metric(root: &Path) -> Result<Metric> {
    let (lines, passed) = run_metric_test(root, "ae-interop", "roundtrip")?;
    let cases: Vec<&MetricLine> = lines.iter().filter(|line| line.label == "s10a1").collect();
    let identical = cases
        .iter()
        .filter(|line| line.number("identical") == Some(1.0) && line.number("control") == Some(1.0))
        .count();
    let fixtures = cases
        .iter()
        .filter(|line| line.words.iter().any(|word| word.starts_with("fixture")))
        .count();
    Ok(Metric {
        id: "S10-A1".into(),
        description: "casos em que FCPXML, EDL e XML do Premiere, lidos de volta por um parser \
                      independente, têm os mesmos cortes que o mapa de tempo"
            .into(),
        value: identical as f64,
        unit: "casos".into(),
        target: format!("= {} (todos), com a fixture incluída", cases.len()),
        pass: passed && !cases.is_empty() && identical == cases.len() && fixtures > 0,
        note: Some(format!(
            "{} casos, {fixtures} da fixture real; cada caso nos três formatos; controle: um \
             corte e uma entrada de origem movidos em 1 quadro são vistos em todos; log em \
             logs/accept-s10-roundtrip.log",
            cases.len()
        )),
    })
}

fn sync_metric(root: &Path) -> Result<Metric> {
    let (lines, passed) = run_metric_test(root, "ae-audio", "sync")?;
    let of = |label: &'static str| lines.iter().filter(move |line| line.label == label);
    let cases: Vec<&MetricLine> = of("s10a2")
        .filter(|line| line.values.contains_key("error_ms"))
        .collect();
    let worst = of("s10a2")
        .filter(|line| !line.values.contains_key("control"))
        .find_map(|line| line.number("worst_error_ms"));
    // The zero estimator ("already in sync") must fail the same rule.
    let zero = of("s10a2")
        .filter(|line| line.values.get("control").map(String::as_str) == Some("zero"))
        .find_map(|line| line.number("worst_error_ms"));
    let refused = of("s10a2")
        .filter(|line| line.values.contains_key("control") && line.number("refused") == Some(1.0))
        .count();
    let worst_value = worst.unwrap_or(f64::NAN);
    Ok(Metric {
        id: "S10-A2".into(),
        description: "pior erro da sincronização de áudio externo nas cópias da fixture com \
                      deslocamento conhecido"
            .into(),
        value: worst_value,
        unit: "ms".into(),
        target: format!("<= {FRAME_MS:.3} (1 quadro da fixture, a 30 fps)"),
        pass: passed
            && worst.is_some_and(|ms| ms <= FRAME_MS)
            && !cases.is_empty()
            && refused == 2
            && zero.is_some_and(|ms| ms > FRAME_MS),
        note: Some(format!(
            "{} deslocamentos; controles: ruído e tom recusados ({refused} de 2); o \
             estimador zero erra {} ms e falha a regra; log em logs/accept-s10-sync.log",
            cases.len(),
            zero.map_or("?".into(), |ms| format!("{ms:.1}"))
        )),
    })
}

fn alpha_metric(root: &Path) -> Result<Metric> {
    let (lines, passed) = run_metric_test(root, "ae-export", "caption_alpha")?;
    let frames = lines
        .iter()
        .filter(|line| line.label == "s10a3" && line.values.contains_key("frame"))
        .count();
    let summary = lines
        .iter()
        .find(|line| line.label == "s10a3" && line.values.contains_key("worst_pct"));
    let get = |key: &str| {
        summary
            .and_then(|line| line.number(key))
            .unwrap_or(f64::NAN)
    };
    let worst = get("worst_pct");
    let bare = get("least_bare_pct");
    let moved = get("worst_moved_pct");
    Ok(Metric {
        id: "S10-A3".into(),
        description: "diferença média do pior quadro entre o vídeo de legendas com alfa \
                      sobreposto à exportação sem legendas e a exportação com legendas"
            .into(),
        value: worst,
        unit: "%".into(),
        target: format!("<= {ALPHA_LIMIT_PCT}"),
        pass: passed
            && frames > 0
            && worst <= ALPHA_LIMIT_PCT
            && bare > ALPHA_LIMIT_PCT
            && moved > ALPHA_LIMIT_PCT,
        note: Some(format!(
            "{frames} quadros; dentro da área das legendas o pior é {:.3}%; controles: sem a \
             sobreposição o menor é {bare:.3}%, deslocada 16 px o pior é {moved:.3}%; log em \
             logs/accept-s10-caption_alpha.log",
            get("worst_region_pct")
        )),
    })
}

/// A kit written as the app writes it, for the CLI check.
fn write_kit(brands: &Path) -> Result<()> {
    let folder = brands.join("cliente-acao");
    fs::create_dir_all(&folder)?;
    let kit = serde_json::json!({
        "version": 1,
        "id": "cliente-acao",
        "name": "Cliente Ação",
        "colours": {
            "primary": "#1F2A44FF",
            "secondary": "#000000FF",
            "text": "#FFFFFFFF",
            "accent": "#FFC82EFF"
        },
        "template": { "base": "documentario", "fontFamily": "DM Serif Display" },
        "glossary": ["ParecerEdit", "ação"]
    });
    fs::write(folder.join("kit.json"), serde_json::to_vec_pretty(&kit)?)?;
    Ok(())
}

fn json_lines(text: &str) -> Result<Vec<Value>> {
    text.lines()
        .filter(|line| line.starts_with('{'))
        .map(|line| serde_json::from_str(line).context("a JSON line of the CLI"))
        .collect()
}

fn kinds(ae: &Path, project: &Path) -> Result<Vec<String>> {
    Ok(json_lines(&run_ae(
        ae,
        &[OsString::from("operations"), project.into()],
    )?)?
    .iter()
    .filter_map(|op| op["kind"].as_str().map(str::to_owned))
    .collect())
}

/// The CLI options of the sprint on a copy of the fixture in a folder with an
/// accent and a space.
fn cli_metric(root: &Path, work: &Path) -> Result<Metric> {
    let ae = build_cli(root)?;
    let dir = work.join("cli ação");
    fs::create_dir_all(&dir)?;
    let media = dir.join("fala base.mp4");
    fs::copy(
        root.join("tests/fixtures/ação e vídeos/fala base.mp4"),
        &media,
    )?;
    let project = dir.join("projeto.autoedit");
    let imported = json_lines(&run_ae(
        &ae,
        &[
            OsString::from("import"),
            project.clone().into(),
            media.clone().into(),
        ],
    )?)?;
    let id = imported
        .first()
        .and_then(|line| line["id"].as_i64())
        .context("the CLI imported nothing")?
        .to_string();
    let mut problems = Vec::new();
    let mut done = Vec::new();

    // The three files for other editors.
    let out = dir.join("intercâmbio");
    for format in ["fcpxml", "edl", "premiere"] {
        let lines = json_lines(&run_ae(
            &ae,
            &[
                OsString::from("interchange"),
                project.clone().into(),
                format.into(),
                out.clone().into(),
            ],
        )?)?;
        let written = lines
            .first()
            .and_then(|line| line["output"].as_str())
            .map(PathBuf::from);
        match written {
            // The EDL is read back: the project has no cuts, so it must hold
            // the whole picture as one event (rate and start from the plan).
            Some(path) if format == "edl" => match edl_covers_whole(&path, &media) {
                Ok(frames) => done.push(format!("edl gravado ({frames} quadros, conferidos)")),
                Err(error) => problems.push(format!("edl: {error:#}")),
            },
            Some(path) if fs::metadata(&path).is_ok_and(|meta| meta.len() > 0) => {
                done.push(format!("{format} gravado"));
            }
            other => problems.push(format!("{format}: {other:?}")),
        }
    }

    // A kit applied and taken off.
    let brands = dir.join("marcas");
    write_kit(&brands)?;
    let listed = json_lines(&run_ae(
        &ae,
        &[
            OsString::from("brands"),
            "--brands".into(),
            brands.clone().into(),
        ],
    )?)?;
    if listed.len() != 1 || listed[0]["id"] != "cliente-acao" {
        problems.push(format!("brands listed {listed:?}"));
    }
    run_ae(
        &ae,
        &[
            OsString::from("brand"),
            "apply".into(),
            project.clone().into(),
            id.clone().into(),
            "cliente-acao".into(),
            "--brands".into(),
            brands.clone().into(),
        ],
    )?;
    let applied = kinds(&ae, &project)?;
    run_ae(
        &ae,
        &[
            OsString::from("brand"),
            "remove".into(),
            project.clone().into(),
            id.clone().into(),
        ],
    )?;
    let removed = kinds(&ae, &project)?;
    if applied.iter().any(|kind| kind == "brand") && !removed.iter().any(|kind| kind == "brand") {
        done.push("kit aplicado e tirado".into());
    } else {
        problems.push(format!("kit: {applied:?} then {removed:?}"));
    }

    // A copy of the sound shifted by a known offset, lined up and taken off.
    let shifted = dir.join("gravador à parte.wav");
    let delay = (CLI_OFFSET_S * 1000.0).round() as i64;
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-i"])
        .arg(&media)
        .args(["-vn", "-ac", "1", "-ar", "48000"])
        .args(["-af", &format!("adelay={delay}:all=1")])
        .arg(&shifted)
        .status()
        .context("failed to start ffmpeg")?;
    if !status.success() {
        bail!("ffmpeg could not write the shifted copy");
    }
    let synced = json_lines(&run_ae(
        &ae,
        &[
            OsString::from("sync-audio"),
            project.clone().into(),
            id.clone().into(),
            shifted.clone().into(),
        ],
    )?)?;
    let offset_ms = synced
        .first()
        .and_then(|line| line["offset_us"].as_f64())
        .map_or(f64::NAN, |us| us / 1000.0);
    let error_ms = (offset_ms - CLI_OFFSET_S * 1000.0).abs();
    let with_external = kinds(&ae, &project)?;
    run_ae(
        &ae,
        &[
            OsString::from("sync-audio"),
            project.clone().into(),
            id.clone().into(),
            "--off".into(),
        ],
    )?;
    let without = kinds(&ae, &project)?;
    if error_ms <= FRAME_MS
        && with_external.iter().any(|kind| kind == "external_audio")
        && !without.iter().any(|kind| kind == "external_audio")
    {
        done.push(format!(
            "áudio externo a {offset_ms:+.1} ms (erro {error_ms:.2} ms)"
        ));
    } else {
        problems.push(format!(
            "sync-audio: {offset_ms} ms, {with_external:?} then {without:?}"
        ));
    }

    // Without subtitles there is nothing to write alone: said, not failed.
    let captions = json_lines(&run_ae(
        &ae,
        &[
            OsString::from("captions-video"),
            project.clone().into(),
            dir.join("legendas").into(),
        ],
    )?)?;
    if captions
        .first()
        .is_some_and(|line| line["skipped"].is_string())
    {
        done.push("captions-video sem legendas avisa e pula".into());
    } else {
        problems.push(format!("captions-video: {captions:?}"));
    }

    Ok(Metric {
        id: "S10-CLI".into(),
        description: "opções novas da CLI num projeto real: intercâmbio, kit de marca, áudio \
                      externo e legendas com alfa"
            .into(),
        value: done.len() as f64,
        unit: "verificações".into(),
        target: "= 6, 0 problemas".into(),
        pass: problems.is_empty() && done.len() == 6,
        note: Some(if problems.is_empty() {
            done.join("; ")
        } else {
            format!("problemas: {}", problems.join("; "))
        }),
    })
}

/// Reads back an EDL of an uncut 30 fps video: one event from `00:00:00:00`
/// on the source and the record side, as long as the frames FFprobe counts.
/// The rate is fixed and packets are counted as frames: this holds for the
/// constant 30 fps fixture it is used on, not for any video.
fn edl_covers_whole(edl: &Path, media: &Path) -> Result<u64> {
    let output = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-count_packets"])
        .args(["-show_entries", "stream=nb_read_packets", "-of", "csv=p=0"])
        .arg(media)
        .output()
        .context("ffprobe")?;
    let frames: u64 = String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .context("ffprobe counted no frames")?;
    let timecode = |frames: u64| {
        let seconds = frames / 30;
        format!(
            "{:02}:{:02}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60,
            frames % 30
        )
    };
    let text = fs::read_to_string(edl)?;
    let events: Vec<Vec<&str>> = text
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>())
        .filter(|words| {
            words
                .first()
                .is_some_and(|word| word.len() == 3 && word.parse::<u32>().is_ok())
        })
        .collect();
    let [event] = events.as_slice() else {
        bail!("{} events, expected 1", events.len());
    };
    let times: Vec<&str> = event.iter().rev().take(4).rev().copied().collect();
    let (start, end) = (timecode(0), timecode(frames));
    let wanted = [start.as_str(), end.as_str(), start.as_str(), end.as_str()];
    if times != wanted {
        bail!("event {times:?}, expected {wanted:?}");
    }
    Ok(frames)
}

/// Steps of the flow probe of the app (`flowProbe.ts`) added in this sprint.
const FLOW_STEPS: [&str; 2] = ["brand kit", "interchange export"];

fn app_flow(root: &Path, data: &Path, work: &Path) -> Result<Metric> {
    let media = root.join("tests/fixtures/ação e vídeos/fala base.mp4");
    let dir = work.join("sonda ação");
    if dir.exists() {
        fs::remove_dir_all(&dir)?;
    }
    fs::create_dir_all(&dir)?;
    let report = crate::sprint00::run_probe(
        root,
        data,
        &work.join("fluxo-app.json"),
        Some(("PARECEREDIT_PROBE_FLOW", &media)),
    )?;
    let steps: Vec<FlowStep> = serde_json::from_str(&report)?;
    let problems: Vec<String> = steps
        .iter()
        .filter(|step| !step.ok)
        .map(|step| format!("{}: {}", step.name, step.detail))
        .collect();
    let own: Vec<&FlowStep> = steps
        .iter()
        .filter(|step| FLOW_STEPS.contains(&step.name.as_str()))
        .collect();
    let done = own.iter().filter(|step| step.ok).count();
    let edl = dir.join("para outro editor.edl");
    let edl_ok = fs::read_to_string(&edl).is_ok_and(|text| text.contains("FCM:"));
    Ok(Metric {
        id: "S10-app".into(),
        description: "passos da sprint na sonda de fluxo do app: kit de marca aplicado, tirado \
                      e apagado; EDL gravada pelo comando do app"
            .into(),
        value: done as f64,
        unit: format!("de {}", FLOW_STEPS.len()),
        target: format!("= {}", FLOW_STEPS.len()),
        pass: done == FLOW_STEPS.len() && problems.is_empty() && edl_ok,
        note: Some(if problems.is_empty() && edl_ok {
            own.iter()
                .map(|step| format!("{}: {}", step.name, step.detail))
                .collect::<Vec<_>>()
                .join("; ")
        } else if !edl_ok {
            format!("a EDL não está em {}", edl.display())
        } else {
            problems.join("; ")
        }),
    })
}

pub fn measure(root: &Path) -> Result<Vec<Metric>> {
    let work = root.join("target/accept/sprint10");
    if work.exists() {
        fs::remove_dir_all(&work)?;
    }
    fs::create_dir_all(&work)?;
    fs::create_dir_all(root.join("logs"))?;
    let mut metrics = vec![
        interop_metric(root)?,
        sync_metric(root)?,
        alpha_metric(root)?,
    ];
    metrics.push(tests_metric(
        root,
        "S10-kits",
        "kits de marca: criar, importar logo e vinhetas, listar por nome, aplicar num comando \
         que o desfazer leva de volta, reaplicar, tirar, kit apagado",
        // Two tests: the files of a kit (copies, names, a broken kit) and
        // applying it (one undoable command, re-applied, taken off, deleted).
        &["-p", "ae-brand"],
        2,
    )?);
    metrics.push(tests_metric(
        root,
        "S10-vinhetas",
        "abertura e encerramento na exportação (quadros, som, barras pretas, recusa de \
         sobrescrever) e loudness medida só no trecho do programa",
        &[
            "-p",
            "ae-export",
            "--test",
            "bumpers",
            "--test",
            "export",
            "--",
            "the_opener_and_the_closer_go_around_the_program",
            "the_voice_chain_normalises_and_keeps_the_sound_on_the_picture",
        ],
        2,
    )?);
    metrics.push(tests_metric(
        root,
        "S10-templates",
        "templates Documentário, Kinetic e Dinâmico e o efeito WordPop",
        &["-p", "ae-subtitles"],
        60,
    )?);
    metrics.push(crate::sprint04::parity_of(
        root,
        &work,
        "S10-paridade",
        |id| matches!(id, "documentario" | "kinetic" | "dinamico"),
    )?);
    metrics.push(cli_metric(root, &work)?);
    crate::sprint00::build_app(root)?;
    let data = crate::sprint00::fresh_app_data(&work)?;
    let real = crate::sprint00::RealData::snapshot();
    metrics.push(app_flow(root, &data, &work)?);
    metrics.push(crate::sprint00::data_folder_metric(
        "S10-INV-dados",
        &data,
        &real,
    ));
    Ok(metrics)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metric_lines_are_read_after_the_libtest_prefix() {
        let stdout = "test sync ... METRIC s10a2 offset=+1.5000s error_ms=0.067 peak=0.912\n\
                      METRIC s10a1 fixture_cuts events=4 identical=1 control=1\n\
                      ok\n";
        let lines = metric_lines(stdout);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].label, "s10a2");
        assert_eq!(lines[0].number("error_ms"), Some(0.067));
        assert_eq!(lines[0].number("offset"), Some(1.5));
        assert_eq!(lines[1].words, vec!["fixture_cuts"]);
        assert_eq!(lines[1].number("events"), Some(4.0));
    }
}
