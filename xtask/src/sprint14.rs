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

pub fn measure(root: &Path) -> Result<Vec<Metric>> {
    let work = root.join("target/accept/sprint14");
    if work.exists() {
        fs::remove_dir_all(&work)?;
    }
    fs::create_dir_all(&work)?;
    fs::create_dir_all(root.join("logs"))?;
    let (project, _rates) = sequence_project(root, &work)?;
    clock_metrics(&project, &work)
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
