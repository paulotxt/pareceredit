//! Sprint 14 acceptance (rules of docs/adr/0027-decisoes-da-sprint-14.md,
//! items 10 to 15, fixed before measuring).
//!
//! Every probe starts from a real project built here with the library, as
//! the app builds it (item 1): three speech fixtures, each with a
//! transcript and a subtitle template, a voice chain, and the colour of one
//! of them; a sequence of clips that alternates the three videos, so that
//! both elements of the player hold each video in turn, with a cut inside
//! every clip. The preview reads it through `ae_batch::sequence_preview`,
//! the function of the command of the app.
//!
//! - S14-relógio: where each clip starts in the preview (the exact µs of
//!   its placement) against where the export starts it (the frames of the
//!   clips before it, at the rate of the sequence).

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde_json::Value;

use ae_core::time::Micros;

use crate::accept::Metric;

/// The fixtures of the sequence: a 30, a 25 and another 30 fps video of the
/// same speech, 1280 × 720 and 44 s each.
const VIDEOS: [&str; 3] = ["fala-base.mp4", "fala-25.mp4", "fala-ruido-snr10.mp4"];

/// Clips of the sequence of the passage probe (item 11), as (video, first
/// frame, frames) in the rate of the video: 51 clips that alternate the
/// three videos, of 15, 20 and 25 frames, each from its own place.
fn passage_clips(rates: [f64; 3]) -> Vec<(usize, i64, i64)> {
    let lengths = [15, 20, 25];
    (0..51usize)
        .map(|index| {
            let video = index % 3;
            let second = 1.0 + (index / 3) as f64 * 2.4;
            let first = (second * rates[video]).round() as i64;
            (video, first, lengths[(index + index / 3) % 3])
        })
        .collect()
}

/// Microseconds of frame `frame` at `fps`, rounded as the clips are.
fn at(frame: i64, fps: f64) -> Micros {
    Micros((frame as f64 / fps * 1e6).round() as i64)
}

/// Words of the transcripts: one every half second, in pt-BR with accents.
const WORDS: [&str; 8] = [
    "edição",
    "ação",
    "vídeo",
    "legenda",
    "música",
    "câmera",
    "prévia",
    "sequência",
];

/// The real project of the probes; see the module documentation. Returns
/// its path and the rates of its three videos.
pub(crate) fn sequence_project(root: &Path, work: &Path) -> Result<(PathBuf, [f64; 3])> {
    use ae_core::ops::SourceRange;
    use ae_core::words::{Word, WordId};
    use ae_store::{fast_hash, Change, NewAsset, ProjectStore, TranscriptInfo, TranscriptRecord};

    let fixtures = root.join("tests/fixtures");
    let project = work.join("projeto da sequência.autoedit");
    if project.exists() {
        fs::remove_file(&project)?;
    }
    let mut store = ProjectStore::create(&project, "Sequência", "accept")?;
    let mut assets = Vec::new();
    let mut rates = [0.0; 3];
    for (index, name) in VIDEOS.iter().enumerate() {
        let source = fixtures.join(name);
        if !source.is_file() {
            bail!(
                "{} is missing: run `cargo xtask fixtures` first",
                source.display()
            );
        }
        let info = ae_media::probe(Path::new("ffprobe"), &source)?;
        let flags = ae_media::classify(&info, &source);
        let asset = store.add_asset(NewAsset {
            original_path: &source.to_string_lossy(),
            fast_hash: &fast_hash(&source)?,
            probe: &info,
            flags,
        })?;
        let rate = info
            .video
            .as_ref()
            .and_then(|video| video.frame_rate)
            .with_context(|| format!("{name} has no video frame rate"))?;
        rates[index] = rate.num() as f64 / rate.den() as f64;
        // A word every half second over the whole video.
        let words: Vec<Word> = (0..)
            .map(|n: i64| (n, Micros(250_000 + n * 500_000)))
            .take_while(|(_, start)| start.0 + 400_000 < info.duration.0)
            .map(|(n, start)| Word {
                id: WordId(0),
                asset_id: asset.id,
                text: WORDS[n as usize % WORDS.len()].into(),
                heard: WORDS[n as usize % WORDS.len()].into(),
                start,
                end: Micros(start.0 + 400_000),
                confidence: 1.0,
                speaker: None,
                is_filler: false,
            })
            .collect();
        store.apply(
            "transcript.set",
            vec![Change::Transcript {
                asset_id: asset.id,
                before: None,
                after: Some(TranscriptRecord {
                    info: TranscriptInfo {
                        model: "accept".into(),
                        language: "pt".into(),
                        cache_key: "accept".into(),
                    },
                    words,
                }),
            }],
        )?;
        let template = ae_subtitles::builtin_template("minimalista")
            .context("the built-in template minimalista is missing")?;
        ae_captions::set_template(&mut store, &asset, template)?;
        ae_audio::set_chain(&mut store, &asset, &ae_audio::VoiceChain::default())?;
        assets.push(asset);
    }
    // The colour of the 25 fps video: adjustments, no LUT.
    ae_frame::colour::set_colour(
        &mut store,
        &assets[1],
        Some(ae_frame::colour::ColourParams {
            exposure: 0.5,
            contrast: 20.0,
            saturation: 150.0,
            ..Default::default()
        }),
    )?;

    let clips = passage_clips(rates);
    for (index, &(video, first, frames)) in clips.iter().enumerate() {
        let fps = rates[video];
        let asset = &assets[video];
        let source = SourceRange::new(at(first, fps), at(first + frames, fps));
        if index == 0 {
            ae_sequence::start(&mut store, std::slice::from_ref(asset), "sequence.start")?;
            let id = ae_sequence::Sequence::read(&store)?
                .clips
                .first()
                .context("the sequence started without its clip")?
                .id;
            ae_sequence::trim(&mut store, id, source)?;
        } else {
            ae_sequence::insert(&mut store, asset, source, index)?;
        }
        // A cut of 4 frames inside the clip, from its 6th frame.
        let cut = SourceRange::new(at(first + 5, fps), at(first + 9, fps));
        ae_cuts::cut_range(&mut store, asset, cut)?;
    }
    // The music of the sequence: a tone under `work`, from inside the 10th
    // clip, so that the export moves it with that clip (item 9a).
    let tone = work.join("música da sequência.wav");
    let status = std::process::Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-v",
            "error",
            "-nostdin",
            "-y",
            "-f",
            "lavfi",
            "-i",
        ])
        .arg("sine=frequency=330:sample_rate=48000:duration=30")
        .arg(&tone)
        .stdin(std::process::Stdio::null())
        .status()
        .context("failed to start ffmpeg")?;
    if !status.success() {
        bail!("ffmpeg could not write the music of the sequence");
    }
    let tenth = ae_batch::sequence_preview(
        &store,
        &sounds(work)?,
        &work.join("cache"),
        ae_export::ExportPreset::Original,
    )?
    .clips
    .get(9)
    .map(|clip| clip.start_us)
    .context("the sequence has fewer than 10 clips")?;
    let added = ae_tracks::probe_file(Path::new("ffprobe"), &tone)?;
    ae_tracks::music::add_music(
        &mut store,
        ae_tracks::Track::Sequence,
        added.file,
        None,
        tenth + 100_000,
    )?;
    Ok((project, rates))
}

/// The catalogue of sounds of a probe: empty, under `work`.
fn sounds(work: &Path) -> Result<ae_effects::Catalog> {
    Ok(ae_effects::Catalog::load(
        &work.join("biblioteca"),
        &work.join("importados"),
    )?)
}

/// Frames per second of the sequence.
fn rate_of(preview: &ae_batch::SequencePreview) -> f64 {
    let rate = preview.rate.as_rational();
    rate.num() as f64 / rate.den() as f64
}

/// Where the export starts each clip, counted here: it joins the segments
/// of the clips, each its kept frames at the rate of the sequence, so a
/// clip starts after the frames of those before it.
fn export_starts(preview: &ae_batch::SequencePreview) -> Vec<i64> {
    let fps = rate_of(preview);
    let mut frames = 0i64;
    preview
        .clips
        .iter()
        .map(|clip| {
            let start = (frames as f64 / fps * 1e6).round() as i64;
            frames += clip
                .kept_frames
                .iter()
                .map(|span| span.end - span.start)
                .sum::<i64>();
            start
        })
        .collect()
}

/// The largest distance, in µs, between `used` and the starts of the
/// export, clip by clip.
fn worst_distance(used: &[i64], export: &[i64]) -> i64 {
    used.iter()
        .zip(export)
        .map(|(used, export)| (used - export).abs())
        .max()
        .unwrap_or(i64::MAX)
}

/// S14-relógio (ADR 0027, item 9a): the start the preview gives the music
/// of each clip is where the export starts its segment, as counted here.
/// The control feeds the same check the microsecond of the timeline, which
/// drifts from the export over clips off the grid of frames.
fn clock_metrics(project: &Path, work: &Path) -> Result<Vec<Metric>> {
    let store = ae_store::ProjectStore::open(project)?;
    let preview = ae_batch::sequence_preview(
        &store,
        &sounds(work)?,
        &work.join("cache"),
        ae_export::ExportPreset::Original,
    )?;
    let fps = rate_of(&preview);
    let export = export_starts(&preview);
    let used: Vec<i64> = preview.clips.iter().map(|clip| clip.export_at_us).collect();
    let timeline: Vec<i64> = preview.clips.iter().map(|clip| clip.start_us).collect();
    let worst = worst_distance(&used, &export);
    let drift = worst_distance(&timeline, &export);
    let frames = |us: i64| us as f64 * fps / 1e6;
    Ok(vec![
        Metric {
            id: "S14-relogio".into(),
            description: "início que a prévia dá à música de cada clipe, contra o início do \
                          segmento na exportação (quadros dos clipes anteriores na taxa da \
                          sequência); 51 clipes de vídeos de 30, 25 e 30 fps, com um corte \
                          dentro de cada"
                .into(),
            value: worst as f64,
            unit: "µs (pior clipe)".into(),
            // The library counts in integers and this count in floats.
            target: "<= 1".into(),
            pass: preview.clips.len() == 51 && worst <= 1,
            note: Some(format!(
                "{} clipes a {}/{} fps; a posição na timeline chega a {:.2} quadro da \
                 exportação (registrado: o relógio da exportação vale, item 9a)",
                preview.clips.len(),
                preview.rate.as_rational().num(),
                preview.rate.as_rational().den(),
                frames(drift)
            )),
        },
        Metric {
            id: "S14-relogio-controle".into(),
            description: "controle: a mesma conta com a posição de cada clipe na timeline \
                          precisa reprovar"
                .into(),
            value: drift as f64,
            unit: "µs (pior clipe)".into(),
            target: "> 1 (reprova)".into(),
            pass: drift > 1,
            note: Some(format!("{:.2} quadro", frames(drift))),
        },
    ])
}

/// The report of the probe of the sequence of the project, run with the
/// clips waiting (`standby`) or not, its data under `data`.
fn passage_probe(
    root: &Path,
    work: &Path,
    project: &Path,
    standby: bool,
    data: &Path,
) -> Result<Value> {
    let name = if standby { "com-espera" } else { "controle" };
    let config = work.join(format!("sonda-projeto-{name}.json"));
    fs::write(
        &config,
        serde_json::to_string_pretty(&serde_json::json!({
            "videos": [],
            "clips": [],
            "standby": standby,
            "projectPath": project.to_string_lossy(),
        }))?,
    )?;
    let report = work.join(format!("sonda-projeto-{name}-resultado.json"));
    let text = crate::sprint00::run_probe_with(
        root,
        data,
        &report,
        &[("PARECEREDIT_PROBE_SEQUENCE", config.as_os_str())],
    )?;
    fs::copy(
        &report,
        root.join(format!("logs/s14-sonda-projeto-{name}.json")),
    )?;
    let value: Value = serde_json::from_str(&text)
        .with_context(|| format!("the probe report is not the project one: {text:.200}"))?;
    if value.get("ready").and_then(Value::as_bool) != Some(true) {
        bail!(
            "the app did not get the project ready: {}",
            value
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("no reason")
        );
    }
    Ok(value)
}

/// The jumps over the cuts inside the clips, by the rule of
/// S2-previa-pulos: the second frame after the cut, and the delay.
#[derive(Debug, Default)]
struct Jumps {
    total: usize,
    on_time: usize,
    wrong: usize,
}

fn judge_jumps(report: &Value) -> Result<Jumps> {
    let jumps = report
        .get("jumps")
        .and_then(Value::as_array)
        .context("the probe reported no jumps")?;
    let mut judged = Jumps {
        total: jumps.len(),
        ..Jumps::default()
    };
    for jump in jumps {
        let get = |key: &str| {
            jump.get(key)
                .and_then(Value::as_f64)
                .with_context(|| format!("a jump without {key}"))
        };
        let right = (get("resumedTime")? - get("expectedTime")?).abs() < 0.5 / get("fps")?;
        judged.wrong += usize::from(!right);
        judged.on_time += usize::from(right && get("delayFrames")?.abs() <= 1.0);
    }
    Ok(judged)
}

/// Frames of the stage on screen whose subtitles, colour or voice are of
/// another clip than its picture (item 11), out of all of them.
fn layer_swaps(report: &Value) -> Result<(usize, usize)> {
    let samples = report
        .get("samples")
        .and_then(Value::as_array)
        .context("the probe reported no samples")?;
    let wrong = samples
        .iter()
        .filter(|sample| {
            let clip = sample.get("clip").and_then(Value::as_i64);
            let layers = sample.get("layers").and_then(Value::as_array);
            match (clip, layers) {
                (Some(clip), Some(layers)) => {
                    layers.len() != 4 || layers.iter().any(|layer| layer.as_i64() != Some(clip))
                }
                _ => true,
            }
        })
        .count();
    Ok((wrong, samples.len()))
}

/// Per clip, the share of the settled samples of the voice and of the music
/// within one frame (1/30 s) of the picture, with the expected position
/// moved by `shift` seconds (the control of item 13 uses 0.1). A sample
/// whose sound is paused counts as off. Clips without music count only by
/// their voice.
fn sound_shares(report: &Value, shift: f64) -> Result<Vec<(usize, f64, Option<f64>)>> {
    let samples = report
        .get("samples")
        .and_then(Value::as_array)
        .context("the probe reported no samples")?;
    let mut by_clip: std::collections::BTreeMap<usize, (usize, usize, usize, usize)> =
        std::collections::BTreeMap::new();
    let within =
        |delta: Option<f64>| delta.is_some_and(|delta| (delta - shift).abs() <= 1.0 / 30.0);
    for sample in samples {
        if sample.get("settled").and_then(Value::as_bool) != Some(true) {
            continue;
        }
        let clip = sample
            .get("clip")
            .and_then(Value::as_u64)
            .context("a sample without its clip")? as usize;
        let entry = by_clip.entry(clip).or_default();
        entry.0 += 1;
        entry.1 += usize::from(within(sample.get("voice").and_then(Value::as_f64)));
        for music in sample
            .get("music")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            entry.2 += 1;
            entry.3 += usize::from(within(music.as_f64()));
        }
    }
    Ok(by_clip
        .into_iter()
        .map(|(clip, (voices, voice_ok, musics, music_ok))| {
            (
                clip,
                voice_ok as f64 / voices.max(1) as f64,
                (musics > 0).then(|| music_ok as f64 / musics as f64),
            )
        })
        .collect())
}

/// Over all the settled samples, for the note of S14-A4: of the voice and
/// of the music, how many are within a frame, of how many, and the worst
/// distance in ms (a paused sound counts as off and has no distance).
fn sound_totals(report: &Value) -> Result<[(usize, usize, f64); 2]> {
    let samples = report
        .get("samples")
        .and_then(Value::as_array)
        .context("the probe reported no samples")?;
    let mut totals = [(0, 0, 0.0_f64); 2];
    let mut add = |kind: usize, delta: Option<f64>| {
        let total = &mut totals[kind];
        total.1 += 1;
        if let Some(delta) = delta {
            total.0 += usize::from(delta.abs() <= 1.0 / 30.0);
            total.2 = total.2.max(delta.abs() * 1000.0);
        }
    };
    for sample in samples {
        if sample.get("settled").and_then(Value::as_bool) != Some(true) {
            continue;
        }
        add(0, sample.get("voice").and_then(Value::as_f64));
        for music in sample
            .get("music")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            add(1, music.as_f64());
        }
    }
    Ok(totals)
}

/// S14-A2 and S14-A4 (items 11 and 13): the probe of the app on the real
/// project, with the clips waiting, and the same probe without (the
/// control of S13-A1, recorded only).
fn passage_metrics(root: &Path, work: &Path, project: &Path) -> Result<Vec<Metric>> {
    crate::sprint00::build_app(root)?;
    let data = crate::sprint00::fresh_app_data(&work.join("app"))?;
    let report = passage_probe(root, work, project, true, &data)?;
    // The same data: the proxies and the voices are in its cache already.
    let control = passage_probe(root, work, project, false, &data)?;
    let finished = report.get("finished").and_then(Value::as_bool) == Some(true);
    let clips = report
        .get("clips")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);

    let passages = crate::sprint13::judge_passages(&report)?;
    let control_passages = crate::sprint13::judge_passages(&control)?;
    let needed = (passages.total as f64 * 0.95).ceil() as usize;
    let jumps = judge_jumps(&report)?;
    let jumps_needed = (jumps.total as f64 * 0.95).ceil() as usize;
    let (swaps, frames) = layer_swaps(&report)?;

    let shares = sound_shares(&report, 0.0)?;
    let shifted = sound_shares(&report, 0.1)?;
    let passes = |shares: &[(usize, f64, Option<f64>)]| {
        !shares.is_empty()
            && shares
                .iter()
                .all(|(_, voice, music)| *voice >= 0.95 && music.is_none_or(|music| music >= 0.95))
    };
    let worst_voice = shares.iter().map(|share| share.1).fold(1.0, f64::min);
    let worst_music = shares
        .iter()
        .filter_map(|share| share.2)
        .fold(1.0, f64::min);
    let with_music = shares.iter().filter(|share| share.2.is_some()).count();
    let music_failing: Vec<String> = shares
        .iter()
        .filter(|share| share.2.is_some_and(|music| music < 0.95))
        .map(|share| share.0.to_string())
        .collect();
    let [voice_total, music_total] = sound_totals(&report)?;

    Ok(vec![
        Metric {
            id: "S14-A2".into(),
            description: "passagens entre vídeos na prévia da sequência com legendas, voz e \
                          cor ligadas, em dia (|atraso| <= 1 quadro) e no quadro certo; 51 \
                          clipes de um projeto real que alternam 3 vídeos (30, 25 e 30 fps)"
                .into(),
            value: passages.on_time as f64,
            unit: format!("de {}", passages.total),
            target: format!(">= {needed} e 0 quadros errados"),
            pass: finished
                && clips == 51
                && passages.total >= 50
                && passages.wrong == 0
                && passages.on_time >= needed,
            note: Some(format!(
                "atraso de {:.2} a {:.2} quadro; {} errados ({} sem os quadros da regra); \
                 sonda do app (WebView2) sobre o projeto aberto como o app abre",
                passages.earliest, passages.latest, passages.wrong, passages.not_found
            )),
        },
        Metric {
            id: "S14-A2-pulos".into(),
            description: "pulos dos cortes dentro dos clipes, pela regra do S2-previa-pulos (o \
                          segundo quadro depois do corte, |atraso| <= 1 quadro)"
                .into(),
            value: jumps.on_time as f64,
            unit: format!("de {}", jumps.total),
            target: format!(">= {jumps_needed} e 0 quadros errados"),
            pass: jumps.total >= 50 && jumps.wrong == 0 && jumps.on_time >= jumps_needed,
            note: Some(format!("{} no quadro errado", jumps.wrong)),
        },
        Metric {
            id: "S14-A2-camadas".into(),
            description: "quadros do palco na tela com a legenda, a cor ou a voz de outro clipe \
                          que o da imagem"
                .into(),
            value: swaps as f64,
            unit: format!("de {frames} quadros"),
            target: "0".into(),
            pass: frames > 0 && swaps == 0,
            note: None,
        },
        Metric {
            id: "S14-A2-controle".into(),
            description: "controle: a mesma sonda sem espera; registrado, não reprova".into(),
            value: control_passages.on_time as f64,
            unit: format!("de {}", control_passages.total),
            target: "registrado (ADR 0025, item 19)".into(),
            pass: true,
            note: Some(format!(
                "atraso de {:.2} a {:.2} quadro; {} errados",
                control_passages.earliest, control_passages.latest, control_passages.wrong
            )),
        },
        Metric {
            id: "S14-A4".into(),
            description: "voz tratada e música da sequência a até 1 quadro (1/30 s) da imagem, a \
                          partir do 3º quadro de cada clipe; a música contra o tempo da \
                          exportação do quadro (item 9a)"
                .into(),
            value: (worst_voice.min(worst_music) * 1000.0).round() / 10.0,
            unit: "% (pior clipe)".into(),
            target: ">= 95 em todo clipe, voz e música".into(),
            pass: shares.len() == clips && with_music > 0 && passes(&shares),
            note: Some(format!(
                "pior voz {:.1} %, pior música {:.1} % ({} clipes com música; abaixo de 95 %: \
                 [{}]); amostras a até 1 quadro: voz {} de {} (pior {:.0} ms), música {} de {} \
                 (pior {:.0} ms)",
                worst_voice * 100.0,
                worst_music * 100.0,
                with_music,
                music_failing.join(", "),
                voice_total.0,
                voice_total.1,
                voice_total.2,
                music_total.0,
                music_total.1,
                music_total.2,
            )),
        },
        Metric {
            id: "S14-A4-controle".into(),
            description: "controle: a mesma conta com o esperado deslocado de 100 ms precisa \
                          reprovar"
                .into(),
            value: f64::from(u8::from(passes(&shifted))),
            unit: "passou (1) ou não (0)".into(),
            target: "0".into(),
            pass: !passes(&shifted),
            note: None,
        },
    ])
}

pub fn measure(root: &Path) -> Result<Vec<Metric>> {
    let work = root.join("target/accept/sprint14");
    if work.exists() {
        fs::remove_dir_all(&work)?;
    }
    fs::create_dir_all(&work)?;
    fs::create_dir_all(root.join("logs"))?;
    let (project, _rates) = sequence_project(root, &work)?;
    let mut metrics = clock_metrics(&project, &work)?;
    metrics.extend(passage_metrics(root, &work, &project)?);
    Ok(metrics)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clips_alternate_the_three_videos_without_overlapping_in_any() {
        let clips = passage_clips([30.0, 25.0, 30.0]);
        assert_eq!(clips.len(), 51);
        // Both elements hold each video in turn: clip i is on element i % 2.
        for element in 0..2 {
            let videos: std::collections::BTreeSet<usize> = clips
                .iter()
                .enumerate()
                .filter(|(index, _)| index % 2 == element)
                .map(|(_, clip)| clip.0)
                .collect();
            assert_eq!(videos.len(), 3);
        }
        for video in 0..3 {
            let mine: Vec<_> = clips.iter().filter(|clip| clip.0 == video).collect();
            for pair in mine.windows(2) {
                assert!(pair[0].1 + pair[0].2 < pair[1].1);
            }
        }
    }
}
