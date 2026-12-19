//! Sprint 17 acceptance (rules of docs/adr/0031-decisoes-da-sprint-17.md,
//! items 20 to 26, fixed before measuring):
//!
//! - S17-A4: the passages of the project of S14-A2 in the probe of the app,
//!   with the frame of each jump over a cut found by its position (item 20):
//!   the first music sample at the end of a cut inside its clip or up to a
//!   frame after it, at the early end of the instant it can be seen. The
//!   misses of the other samples, the guard of ADR 0028 and the passages and
//!   jumps of S14-A2 come from the same run, for the A/B of item 21.
//!
//! `PARECEREDIT_ACCEPT_PROBES` (for development only, as
//! `PARECEREDIT_ACCEPT_ONLY`) judges reports of the probe already written,
//! separated by `;`, instead of running the app: the judge was checked on
//! the reports of Sprint 15 that way (item 20).

use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use serde_json::Value;

use crate::accept::Metric;
use crate::sprint14::PlacedClip;

/// A frame of the sequence of the probe, in seconds (ADR 0028: 1/30 s).
const FRAME: f64 = 1.0 / 30.0;

/// The jumps over the cuts of one report, by the rule of item 20.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct JumpMusic {
    /// Cuts inside the clips that have music.
    pub(crate) cuts: usize,
    /// Of them, those whose frame was found among the samples.
    pub(crate) found: usize,
    /// Of the found, those whose music is within a frame.
    pub(crate) inside: usize,
    /// The found ones the probe marks as a jump by the signature of today
    /// (the instant on screen more than 2 ms before the callback).
    pub(crate) with_signature: usize,
    /// Signature frames that are not the frame of a jump by position.
    pub(crate) signature_elsewhere: usize,
    /// Music samples outside the frames of the jumps, and their misses.
    pub(crate) outside: usize,
    pub(crate) outside_misses: usize,
    /// The worst music of a frame of a jump, in ms, at the early end.
    pub(crate) worst_ms: f64,
}

/// The ends of the cuts inside each clip, in seconds of its video: the
/// first kept frame after a frame that is not kept.
pub(crate) fn cut_ends(clips: &[PlacedClip]) -> Vec<Vec<f64>> {
    clips
        .iter()
        .map(|clip| {
            clip.native
                .windows(2)
                .filter(|pair| pair[1] > pair[0] + 1)
                .map(|pair| pair[1] as f64 / clip.fps)
                .collect()
        })
        .collect()
}

/// The instant the probe measured the music of `sample` at, in ms: the
/// latest of its `displayTime` and its callback (`onScreen` of the probe).
fn measured_at(sample: &Value) -> Option<f64> {
    let display = sample.get("displayTime").and_then(Value::as_f64)?;
    let callback = sample.get("callbackTime").and_then(Value::as_f64);
    Some(callback.map_or(display, |callback| callback.max(display)))
}

/// The music of `sample` at the instant it can be seen (item 20): the early
/// end of the instant the probe measured, or later the `revealTime` of a
/// still that covered it. The music runs at its rate while the picture
/// holds its frame.
fn music_seen(sample: &Value) -> Vec<Option<f64>> {
    let late = match (
        measured_at(sample),
        sample.get("revealTime").and_then(Value::as_f64),
    ) {
        (Some(measured), Some(reveal)) => (reveal - measured).max(0.0) / 1000.0,
        _ => 0.0,
    };
    sample
        .get("music")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|music| music.as_f64().map(|delta| delta + late))
        .collect()
}

/// Judges the jumps of `report` against the cuts of the project (item 20).
pub(crate) fn jump_music(report: &Value, ends: &[Vec<f64>]) -> Result<JumpMusic> {
    let samples = report
        .get("samples")
        .and_then(Value::as_array)
        .context("the probe reported no samples")?;
    let fps = |clip: usize| -> Option<f64> {
        report
            .get("clips")
            .and_then(Value::as_array)?
            .get(clip)?
            .get("fps")?
            .as_f64()
    };
    let signature = |sample: &Value| {
        let display = sample.get("displayTime").and_then(Value::as_f64);
        let callback = sample.get("callbackTime").and_then(Value::as_f64);
        matches!((display, callback), (Some(d), Some(c)) if d - c < -2.0)
    };
    let within = |delta: &Option<f64>| delta.is_some_and(|delta| delta.abs() <= FRAME);
    // The index of the sample of each jump: (clip, end) -> sample.
    let mut jump_samples = std::collections::BTreeSet::new();
    let mut judged = JumpMusic::default();
    for (clip, clip_ends) in ends.iter().enumerate() {
        let Some(rate) = fps(clip) else { continue };
        let with_music = samples.iter().any(|sample| {
            sample.get("clip").and_then(Value::as_u64) == Some(clip as u64)
                && sample
                    .get("music")
                    .and_then(Value::as_array)
                    .is_some_and(|music| !music.is_empty())
        });
        if !with_music {
            continue;
        }
        for &end in clip_ends {
            judged.cuts += 1;
            let found = samples.iter().position(|sample| {
                let media = sample.get("mediaTime").and_then(Value::as_f64);
                sample.get("clip").and_then(Value::as_u64) == Some(clip as u64)
                    && sample.get("settled").and_then(Value::as_bool) == Some(true)
                    && sample
                        .get("music")
                        .and_then(Value::as_array)
                        .is_some_and(|music| !music.is_empty())
                    && media
                        .is_some_and(|media| media >= end - 0.5 / rate && media < end + 1.5 / rate)
            });
            let Some(index) = found else { continue };
            jump_samples.insert(index);
            judged.found += 1;
            let music = music_seen(&samples[index]);
            judged.inside += usize::from(music.iter().all(within));
            judged.with_signature += usize::from(signature(&samples[index]));
            for delta in music.iter().flatten() {
                judged.worst_ms = judged.worst_ms.max(delta.abs() * 1000.0);
            }
        }
    }
    for (index, sample) in samples.iter().enumerate() {
        if sample.get("settled").and_then(Value::as_bool) != Some(true)
            || jump_samples.contains(&index)
        {
            continue;
        }
        let music = music_seen(sample);
        if signature(sample) && !music.is_empty() {
            judged.signature_elsewhere += 1;
        }
        for delta in &music {
            judged.outside += 1;
            judged.outside_misses += usize::from(!within(delta));
        }
    }
    Ok(judged)
}

/// The metrics of one report of the passages (item 20, per run).
fn jump_metrics(report: &Value, ends: &[Vec<f64>], tag: &str) -> Result<Vec<Metric>> {
    let judged = jump_music(report, ends)?;
    let needed = (judged.cuts as f64 * 0.95).ceil() as usize;
    let guard = crate::sprint14::ressalva_guard(report, None)?;
    let passages = crate::sprint13::judge_passages(report)?;
    let jumps = crate::sprint14::judge_jumps(report)?;
    let note = |extra: String| Some(format!("{tag}{extra}"));
    Ok(vec![
        Metric {
            id: "S17-A4".into(),
            description: "na prévia da sequência, a música a até 1 quadro da imagem no quadro de \
                          cada pulo de corte, achado pela posição (ADR 0031, item 20)"
                .into(),
            value: judged.inside as f64,
            unit: format!("de {} pulos", judged.cuts),
            target: format!(">= {needed} (95 %)"),
            pass: judged.cuts > 0 && judged.inside >= needed,
            note: note(format!(
                "achados {}, com a assinatura da busca {}, assinatura fora dos pulos {}; \
                 pior música no pulo {:.1} ms",
                judged.found, judged.with_signature, judged.signature_elsewhere, judged.worst_ms
            )),
        },
        Metric {
            id: "S17-A4-fora".into(),
            description: "faltas de música fora dos quadros dos pulos (o A/B compara a soma de \
                          3 rodadas, item 20)"
                .into(),
            value: judged.outside_misses as f64,
            unit: format!("de {} amostras", judged.outside),
            target: "diagnóstico por rodada".into(),
            pass: judged.outside > 0,
            note: None,
        },
        Metric {
            id: "S17-A4-guarda".into(),
            description: "a guarda do ADR 0028 na mesma rodada".into(),
            value: f64::from(u8::from(guard.0)),
            unit: "passa".into(),
            target: "1".into(),
            pass: guard.0,
            note: Some(format!(
                "clipes fora {:?}, pior amostra {:.1} ms, pior mediana {:.1} ms",
                guard.1, guard.2, guard.3
            )),
        },
        Metric {
            id: "S17-A4-passagens".into(),
            description: "as passagens do S14-A2 na mesma rodada".into(),
            value: passages.on_time as f64,
            unit: format!("de {}", passages.total),
            target: format!("todas, {} erradas", 0),
            pass: passages.total > 0
                && passages.on_time == passages.total
                && passages.wrong == 0
                && passages.not_found == 0,
            note: Some(format!(
                "atraso de {:.2} a {:.2} quadro",
                passages.earliest, passages.latest
            )),
        },
        Metric {
            id: "S17-A4-pulos".into(),
            description: "os pulos do S14-A2 na mesma rodada".into(),
            value: jumps.on_time as f64,
            unit: format!("de {}", jumps.total),
            target: "todos, 0 errados".into(),
            pass: jumps.total > 0 && jumps.on_time == jumps.total && jumps.wrong == 0,
            note: None,
        },
    ])
}

fn jump_group(root: &Path, work: &Path) -> Result<Vec<Metric>> {
    let (project, _rates) = crate::sprint14::sequence_project(root, work)?;
    let (clips, _rate) = crate::sprint14::placed_clips(&project, work)?;
    let ends = cut_ends(&clips);
    if let Ok(paths) = std::env::var("PARECEREDIT_ACCEPT_PROBES") {
        let mut metrics = Vec::new();
        for path in paths.split(';').filter(|path| !path.trim().is_empty()) {
            let text = fs::read_to_string(path.trim())
                .with_context(|| format!("reading the probe report {path}"))?;
            let report: Value = serde_json::from_str(&text)?;
            metrics.extend(jump_metrics(&report, &ends, &format!("{}: ", path.trim()))?);
        }
        return Ok(metrics);
    }
    crate::sprint00::build_app(root)?;
    let data = crate::sprint00::fresh_app_data(&work.join("app"))?;
    let report =
        crate::sprint14::project_probe(root, work, &project, "pulo", true, Value::Null, &data)?;
    jump_metrics(&report, &ends, "")
}

/// The metrics a development run measures: all of them, unless
/// `PARECEREDIT_ACCEPT_ONLY` names some (pulo). The acceptance of the
/// sprint always runs without it.
fn wanted(group: &str) -> bool {
    std::env::var("PARECEREDIT_ACCEPT_ONLY").map_or(true, |only| {
        only.split(',').any(|name| name.trim() == group)
    })
}

pub fn measure(root: &Path) -> Result<Vec<Metric>> {
    let work = root.join("target/accept/sprint17");
    if work.exists() {
        fs::remove_dir_all(&work)?;
    }
    fs::create_dir_all(&work)?;
    fs::create_dir_all(root.join("logs"))?;
    let mut metrics = Vec::new();
    if wanted("pulo") {
        metrics.extend(jump_group(root, &work)?);
    }
    Ok(metrics)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample(clip: u64, media: f64, display: f64, callback: f64, music: f64) -> Value {
        json!({
            "settled": true, "clip": clip, "mediaTime": media,
            "displayTime": display, "callbackTime": callback, "music": [music],
        })
    }

    #[test]
    fn the_frame_of_a_jump_is_found_by_its_position_and_seen_when_revealed() {
        // One clip at 30 fps, a cut ending at frame 39 (1.3 s).
        let mut jump = sample(0, 1.3, 96.5, 99.9, -0.035);
        let report = json!({
            "clips": [{ "fps": 30.0 }],
            "samples": [
                sample(0, 1.1, 0.0, -16.6, 0.0),
                sample(0, 1.133_333, 33.3, 16.7, 0.0),
                jump.clone(),
                sample(0, 1.333_333, 166.7, 150.0, 0.001),
            ],
        });
        let ends = vec![vec![1.3]];
        let judged = jump_music(&report, &ends).unwrap();
        assert_eq!(judged.cuts, 1);
        assert_eq!(judged.found, 1);
        assert_eq!(judged.with_signature, 1);
        assert_eq!(judged.inside, 0, "-35 ms is out at the early end");
        assert_eq!((judged.outside, judged.outside_misses), (3, 0));

        // Measured at its callback (99.9); a still lifted 20 ms later shows
        // it then: -15 ms, inside.
        jump["revealTime"] = json!(119.9);
        let report = json!({ "clips": [{ "fps": 30.0 }], "samples": [jump] });
        let judged = jump_music(&report, &ends).unwrap();
        assert_eq!(judged.inside, 1);
    }

    #[test]
    fn a_jump_whose_frame_is_not_sampled_is_a_miss() {
        let report = json!({
            "clips": [{ "fps": 30.0 }],
            "samples": [sample(0, 1.1, 0.0, -16.6, 0.0), sample(0, 1.5, 33.0, 16.0, 0.0)],
        });
        let judged = jump_music(&report, &[vec![1.3]]).unwrap();
        assert_eq!((judged.cuts, judged.found, judged.inside), (1, 0, 0));
    }
}
