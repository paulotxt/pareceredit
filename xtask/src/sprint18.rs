//! Sprint 18 acceptance (rules of docs/adr/0032-decisoes-da-sprint-18.md,
//! items 10 to 17, fixed before measuring):
//!
//! - S18-A1 and S18-A2: the METRIC lines of `ae-export --test layer_colour`
//!   (items 11 to 14): the colour of the burned layers in five exports, the
//!   description of each, and the two outputs whose height changes the
//!   reading.
//! - The guard of S18-A1 (item 13): `e2e/layer-colour.spec.ts` reads the
//!   same regions of the same exports in Edge.
//! - S18-A3 (items 7 and 15): the graph of an export without layers, and the
//!   caption tests (S10-A3) that must keep passing.
//! - S18-A5 (item 8): the test of the text that draws nothing.
//! - S18-A4 (item 16): S4-A1, S4-A4, S9-A3, S14-A3, S16-A2, S16-A4 (the
//!   S16-A4-quadro at most 1.10 %, item 9), S17-A1 and S17-A2 again.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use serde_json::Value;

use crate::accept::Metric;

/// S18-A1: the largest difference of a channel, in levels of 255.
const MAX_LEVELS: f64 = 3.0;
/// The guard of S18-A1: Edge against the reading of item 12.
const MAX_EDGE_LEVELS: f64 = 2.0;
/// S18-A2: the S9-A3 rule.
const MAX_DIFFERENCE: f64 = 1.0;
/// The sources of item 10.
const SOURCES: usize = 5;
/// The tests of `caption_alpha.rs` and `sequence_slice.rs`.
const SLICE_AND_CAPTION_TESTS: u32 = 2;

/// The S9-A3-picture Sprint 9 measured and left as its caveat (ADR 0020,
/// item 24): the bound of that caveat in this run (ADR 0032, item 16).
const PICTURE_CEILING: f64 = 1.22;
/// The ceiling of the S16-A4-quadro from this sprint on (item 9).
const FRAME_CEILING: f64 = 1.10;

fn lines_of<'a>(lines: &'a [(String, Value)], label: &str) -> Vec<&'a Value> {
    lines
        .iter()
        .filter(|(name, _)| name == label)
        .map(|(_, value)| value)
        .collect()
}

fn largest(values: impl Iterator<Item = f64>) -> f64 {
    values.fold(f64::NAN, f64::max)
}

fn least(values: impl Iterator<Item = f64>) -> f64 {
    values.fold(f64::NAN, f64::min)
}

/// S18-A1 and S18-A2 from one run of the test (items 11 to 14).
fn layer_metrics(root: &Path) -> Result<Vec<Metric>> {
    let log = "accept-s18-camadas.log";
    let (lines, passed) = crate::sprint16::json_lines(root, "ae-export", "layer_colour", log)?;
    let sources = lines_of(&lines, "s18a1");
    let number = crate::sprint16::number;
    let worst = largest(
        sources
            .iter()
            .map(|line| number(line, "worstLevels"))
            .collect::<Result<Vec<_>>>()?
            .into_iter(),
    );
    let control = least(
        sources
            .iter()
            .map(|line| number(line, "worstOtherLevels"))
            .collect::<Result<Vec<_>>>()?
            .into_iter(),
    );
    let readings = sources
        .iter()
        .map(|line| {
            format!(
                "{}: {:.2} ({} {})",
                line.get("source").and_then(Value::as_str).unwrap_or("?"),
                line.get("worstLevels")
                    .and_then(Value::as_f64)
                    .unwrap_or(f64::NAN),
                line.get("matrix").and_then(Value::as_str).unwrap_or("?"),
                line.get("range").and_then(Value::as_str).unwrap_or("?"),
            )
        })
        .collect::<Vec<_>>()
        .join("; ");
    let described = lines_of(&lines, "s18a2-descricao");
    let same = described
        .iter()
        .filter(|line| crate::sprint16::flag(line, "same"))
        .count();
    let cases = lines_of(&lines, "s18a2");
    let difference = largest(
        cases
            .iter()
            .map(|line| number(line, "differencePct"))
            .collect::<Result<Vec<_>>>()?
            .into_iter(),
    );
    let control_pct = least(
        cases
            .iter()
            .map(|line| number(line, "controlPct"))
            .collect::<Result<Vec<_>>>()?
            .into_iter(),
    );
    let marked = cases
        .iter()
        .filter(|line| line.get("marked").is_some() && line.get("marked") == line.get("wanted"))
        .count();
    let complete = sources.len() == SOURCES;
    Ok(vec![
        Metric {
            id: "S18-A1".into(),
            description:
                "cor média de cada região sólida das camadas queimadas (legenda de caixa, \
                          imagem e vídeo de sobreposição sem marca e BT.601), lida como o WebView \
                          lê a exportação, contra a cor que a prévia mostra: pior canal em cinco \
                          fontes"
                    .into(),
            value: worst,
            unit: "níveis de 255".into(),
            target: format!("<= {MAX_LEVELS} em toda região de toda exportação"),
            pass: passed && complete && worst <= MAX_LEVELS,
            note: Some(format!(
                "{} fontes; {readings}; log em logs/{log}",
                sources.len()
            )),
        },
        Metric {
            id: "S18-A1-controle".into(),
            description: "controle: as mesmas regiões lidas com a outra matriz, o pior canal da \
                          exportação que menos reprova"
                .into(),
            value: control,
            unit: "níveis de 255".into(),
            target: format!("> {MAX_LEVELS} em cada exportação"),
            pass: complete && control > MAX_LEVELS,
            note: None,
        },
        Metric {
            id: "S18-A2-descricao".into(),
            description:
                "exportações \"Original\" com a descrição de cor da fonte (matriz, faixa, \
                          primárias e transferência, pelo ffprobe)"
                    .into(),
            value: same as f64,
            unit: "exportações".into(),
            target: format!("= {SOURCES}"),
            pass: passed && same == SOURCES && described.len() == SOURCES,
            note: None,
        },
        Metric {
            id: "S18-A2".into(),
            description: "\"Teste rápido\" de uma fonte HD sem marca e \"1080p\" quadrado de uma \
                          fonte SD sem marca: marcados com a matriz dos seus pixels, e a imagem \
                          contra a exportação \"Original\" da mesma fonte (regra do S9-A3)"
                .into(),
            value: difference,
            unit: "% de 255, pior quadro".into(),
            target: format!("<= {MAX_DIFFERENCE}, as duas saídas marcadas certo"),
            pass: passed && cases.len() == 4 && marked == 4 && difference <= MAX_DIFFERENCE,
            note: Some(format!(
                "{marked} de {} quadros com a marca certa",
                cases.len()
            )),
        },
        Metric {
            id: "S18-A2-controle".into(),
            description: "controle: as mesmas saídas lidas pela regra sem a marca (pela altura)"
                .into(),
            value: control_pct,
            unit: "% de 255, menor diferença".into(),
            target: format!("> {MAX_DIFFERENCE}"),
            pass: cases.len() == 4 && control_pct > MAX_DIFFERENCE,
            note: None,
        },
    ])
}

/// The guard of S18-A1 (item 13): Edge reads the regions the test wrote.
fn edge_metric(root: &Path, work: &Path) -> Result<Metric> {
    let log = "accept-s18-edge.log";
    let reading = work.join("leitura.json");
    let places: usize =
        serde_json::from_str::<Vec<Value>>(&fs::read_to_string(&reading).with_context(|| {
            format!(
                "{} is missing: the export test did not run",
                reading.display()
            )
        })?)?
        .iter()
        .map(|export| {
            export
                .get("places")
                .and_then(Value::as_array)
                .map_or(0, Vec::len)
        })
        .sum();
    let passed = crate::sprint09::playwright(
        root,
        "e2e/layer-colour.spec.ts",
        log,
        &[("PARECEREDIT_LAYER_COLOUR", work)],
    )?;
    let reads: Vec<Value> = serde_json::from_str(
        &fs::read_to_string(work.join("leitura-edge.json"))
            .with_context(|| format!("Edge wrote no reading: see logs/{log}"))?,
    )?;
    let worst = largest(
        reads
            .iter()
            .filter_map(|read| read.get("levels").and_then(Value::as_f64)),
    );
    Ok(Metric {
        id: "S18-A1-edge".into(),
        description: "guarda da leitura: o Edge lê as mesmas regiões das mesmas exportações por \
                      um canvas, contra a leitura da regra do item 12"
            .into(),
        value: worst,
        unit: "níveis de 255, pior canal".into(),
        target: format!("<= {MAX_EDGE_LEVELS} em todas as {places} regiões"),
        pass: passed && reads.len() == places && worst <= MAX_EDGE_LEVELS,
        note: Some(format!("{} regiões lidas; log em logs/{log}", reads.len())),
    })
}

/// The metrics of another sprint measured again, renamed `S18-<id>`.
fn again(metrics: Vec<Metric>, keep: impl Fn(&str) -> bool) -> Vec<Metric> {
    metrics
        .into_iter()
        .filter(|metric| keep(&metric.id))
        .map(|mut metric| {
            metric.description = format!("de novo, ADR 0032: {}", metric.description);
            metric.id = format!("S18-{}", metric.id);
            metric
        })
        .collect()
}

/// S16-A4-quadro again (item 9): it counts with its caveat (ADR 0031,
/// item 26) only up to the ceiling.
fn frame_again(metrics: Vec<Metric>) -> Vec<Metric> {
    let mut metrics = again(metrics, |id| id.starts_with("S16-A4"));
    let passes = |id: &str| metrics.iter().any(|metric| metric.id == id && metric.pass);
    let caveat_holds = passes("S18-S16-A4-quadro-alca") && passes("S18-S16-A4-quadro-guarda");
    for metric in &mut metrics {
        if metric.id == "S18-S16-A4-quadro" && !metric.pass {
            metric.target = format!(
                "relatado: {} (a ressalva do ADR 0030, item 18, vale até {FRAME_CEILING} %: \
                 passam o S16-A4-quadro-alca e a guarda; ADR 0032, item 9)",
                metric.target
            );
            metric.pass = caveat_holds && metric.value <= FRAME_CEILING;
        }
    }
    metrics
}

/// The S9-A3-picture again, under the caveat of Sprint 9 (ADR 0020, item
/// 24, note of S9-T07), as Sprint 11 took it: it counts when the speech,
/// the HLG and the parity pass in the same run and it is not above the
/// 1.22 % Sprint 9 measured (ADR 0032, the S18-T08 note on item 16).
fn picture_again(mut metrics: Vec<Metric>) -> Vec<Metric> {
    let passes =
        |metrics: &[Metric], id: &str| metrics.iter().any(|metric| metric.id == id && metric.pass);
    let caveat_holds = ["S18-S9-A3-speech", "S18-S9-A3-hlg", "S18-S9-A3-paridade"]
        .iter()
        .all(|id| passes(&metrics, id));
    for metric in &mut metrics {
        if metric.id == "S18-S9-A3-picture" && !metric.pass {
            metric.target = format!(
                "relatado: {} (a ressalva da Sprint 9, ADR 0020, item 24, vale até \
                 {PICTURE_CEILING} %: passam a fala, o HLG e a paridade; ADR 0032, item 16)",
                metric.target
            );
            metric.pass = caveat_holds && metric.value <= PICTURE_CEILING;
        }
    }
    metrics
}

/// The regressions of item 16, in the same run.
fn regression_metrics(root: &Path, work: &Path) -> Result<Vec<Metric>> {
    let folder = |name: &str| -> Result<std::path::PathBuf> {
        let path = work.join(name);
        fs::create_dir_all(&path)?;
        Ok(path)
    };
    let mut metrics = Vec::new();
    // S4-A1 and S4-A4: the parity and the playback of the subtitles.
    let ae = crate::sprint01::build_cli(root)?;
    let s4 = folder("s4")?;
    let data = crate::sprint00::fresh_app_data(&s4)?;
    metrics.extend(again(
        crate::sprint04::preview_metrics(&ae, root, &data, &s4, "highlight")?,
        |id| id.starts_with("S4-A1") || id == "S4-A4",
    ));
    // S9-A3: the colour of the export.
    let (results, passed) = crate::sprint09::colour_results(root, &folder("s9")?)?;
    metrics.extend(picture_again(again(
        crate::sprint09::judge_colour(&results, passed),
        |id| id.starts_with("S9-A3"),
    )));
    // S14-A3: colour and framing of the sequence.
    metrics.extend(again(
        crate::sprint14::colour_metrics(root, &folder("s14")?)?,
        |id| id.starts_with("S14-A3"),
    ));
    // S16-A2 and S16-A4.
    metrics.extend(again(crate::sprint16::export_metrics(root)?, |id| {
        id.starts_with("S16-A2")
    }));
    let s16 = folder("s16")?;
    metrics.extend(frame_again(crate::sprint16::frame_metrics(root, &s16)?));
    metrics.extend(again(crate::sprint16::passage_metrics(root, &s16)?, |id| {
        id.starts_with("S16-A4")
    }));
    // S17-A1 and S17-A2: the overlays of the sequence.
    metrics.extend(again(vec![crate::sprint17::export_metric(root)?], |_| true));
    metrics.extend(again(
        crate::sprint17::overlay_preview_metrics(root, &folder("s17")?)?,
        |id| id.starts_with("S17-A2"),
    ));
    Ok(metrics)
}

/// The metrics a development run measures: all of them, unless
/// `PARECEREDIT_ACCEPT_ONLY` names some (camadas, edge, testes, regressao).
/// The acceptance of the sprint always runs without it.
fn wanted(group: &str) -> bool {
    std::env::var("PARECEREDIT_ACCEPT_ONLY").map_or(true, |only| {
        only.split(',').any(|name| name.trim() == group)
    })
}

pub fn measure(root: &Path) -> Result<Vec<Metric>> {
    let work = root.join("target/accept/sprint18");
    if work.exists() {
        fs::remove_dir_all(&work)?;
    }
    fs::create_dir_all(&work)?;
    fs::create_dir_all(root.join("logs"))?;
    let mut metrics = Vec::new();
    if wanted("camadas") || wanted("edge") {
        metrics.extend(layer_metrics(root)?);
    }
    if wanted("edge") || wanted("regressao") {
        crate::sprint00::build_app(root)?;
    }
    if wanted("edge") {
        metrics.push(edge_metric(root, &work)?);
    }
    if wanted("testes") {
        metrics.push(crate::sprint07::tests_metric(
            root,
            "S18-A3",
            "o grafo de uma exportação sem camadas de uma fonte HD (sem marca, BT.709, BT.601 e \
             HDR) é o de antes mais o setparams final, em todos os formatos; a saída diz a \
             matriz quando a altura mudaria a leitura",
            &[
                "-p",
                "ae-export",
                "--lib",
                "--",
                "an_hd_export_without_layers_only_gains_the_final_marks",
                "the_output_says_its_matrix_when_its_height_would_change_the_reading",
            ],
            2,
        )?);
        metrics.push(crate::sprint07::tests_metric(
            root,
            "S18-A3-legendas",
            "os testes das fatias da sequência e das legendas continuam passando: o vídeo de \
             legendas com alfa sobre a exportação sem elas (S10-A3, com a emenda do item 15)",
            &[
                "-p",
                "ae-export",
                "--test",
                "caption_alpha",
                "--test",
                "sequence_slice",
            ],
            SLICE_AND_CAPTION_TESTS,
        )?);
        metrics.push(crate::sprint07::tests_metric(
            root,
            "S18-A5",
            "o texto da sequência que não desenha nada para a exportação com uma mensagem que \
             nomeia a sobreposição; o mesmo texto com uma palavra dá a imagem",
            &[
                "-p",
                "ae-batch",
                "--lib",
                "--",
                "a_text_that_draws_nothing_is_an_error_that_names_the_overlay",
            ],
            1,
        )?);
    }
    if wanted("regressao") {
        metrics.extend(regression_metrics(root, &work)?);
    }
    Ok(metrics)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metric(id: &str, value: f64, pass: bool) -> Metric {
        Metric {
            id: id.into(),
            description: String::new(),
            value,
            unit: String::new(),
            target: "<= 1".into(),
            pass,
            note: None,
        }
    }

    #[test]
    fn the_frame_counts_with_its_caveat_only_up_to_the_ceiling() {
        let run = |value: f64, guard: bool| {
            frame_again(vec![
                metric("S16-A4-quadro-alca", 0.4, true),
                metric("S16-A4-quadro-guarda", 0.2, guard),
                metric("S16-A4-quadro", value, false),
            ])
            .into_iter()
            .find(|metric| metric.id == "S18-S16-A4-quadro")
            .map(|metric| metric.pass)
        };
        assert_eq!(run(1.016, true), Some(true));
        assert_eq!(run(1.10, true), Some(true));
        assert_eq!(run(1.11, true), Some(false));
        assert_eq!(run(1.016, false), Some(false));
    }

    #[test]
    fn the_picture_counts_with_its_caveat_only_up_to_the_ceiling() {
        let run = |value: f64, parity: bool| {
            picture_again(vec![
                metric("S18-S9-A3-speech", 0.58, true),
                metric("S18-S9-A3-hlg", 0.44, true),
                metric("S18-S9-A3-paridade", 0.16, parity),
                metric("S18-S9-A3-picture", value, false),
            ])
            .into_iter()
            .find(|metric| metric.id == "S18-S9-A3-picture")
            .map(|metric| metric.pass)
        };
        assert_eq!(run(1.179, true), Some(true));
        assert_eq!(run(1.22, true), Some(true));
        assert_eq!(run(1.23, true), Some(false));
        assert_eq!(run(1.179, false), Some(false));
    }
}
