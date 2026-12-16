//! Acceptance measurements of Sprint 2 (docs/SPRINTS.md), made end to end
//! through the `ae` CLI, the built desktop app and the browser tests.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Instant, SystemTime};

use ae_analysis::{jobs, Job, Picture, Sources, Subject, Versions};
use ae_core::analysis::AnalysisKind;
use ae_core::ops::{OpKind, OpState, Operation, Origin, SourceRange};
use ae_core::project::AssetId;
use ae_core::time::{FrameRate, Micros};
use ae_core::timemap::TimeMap;
use ae_cuts::{suggest, CutInput, CutParams, Intensity};
use ae_export::{
    build_cut_graph_from, export_edited, Edits, ExportRequest, FrameRange, GraphSources,
    AUDIO_LABEL, VIDEO_LABEL,
};
use ae_media::{available_h264_encoders, classify, plan_transcode, probe, RunningFfmpeg};
use ae_tasks::CancelToken;
use anyhow::{bail, Context, Result};
use serde::Deserialize;
use serde_json::Value;

use crate::accept::Metric;
use crate::sprint01::{build_cli, long_source, run_ae, FlowStep};

const INTENSITIES: [(Intensity, &str); 3] = [
    (Intensity::Soft, "soft"),
    (Intensity::Balanced, "balanced"),
    (Intensity::Dynamic, "dynamic"),
];
/// Sample rate of the exported sound, and the one it is checked at.
const SAMPLE_RATE: u32 = 48_000;

/// One line of `ae process`.
#[derive(Deserialize)]
struct Processed {
    analyses_computed: Vec<String>,
    speech: Vec<SourceRange>,
    breaths: Vec<SourceRange>,
    cut_ranges: Vec<SourceRange>,
    output_duration_us: i64,
    exported: Option<Exported>,
}

#[derive(Deserialize)]
struct Exported {
    output: PathBuf,
    duration_us: i64,
}

/// What the answer key of the fixtures says about the speech.
struct Known {
    silences: Vec<SourceRange>,
    speech: Vec<SourceRange>,
    breaths: Vec<SourceRange>,
    words: Vec<SourceRange>,
    duration: Micros,
}

fn span(value: &Value) -> Result<SourceRange> {
    let field = |name: &str| {
        value
            .get(name)
            .and_then(Value::as_i64)
            .with_context(|| format!("the manifest lacks `{name}`"))
    };
    Ok(SourceRange::new(
        Micros(field("start_us")?),
        Micros(field("end_us")?),
    ))
}

fn known(fixtures: &Path) -> Result<Known> {
    let text = fs::read_to_string(fixtures.join("manifest.json"))
        .context("tests/fixtures/manifest.json is missing: run `cargo xtask fixtures`")?;
    let manifest: Value = serde_json::from_str(&text)?;
    let list = |pointer: &str| {
        manifest
            .pointer(pointer)
            .and_then(Value::as_array)
            .with_context(|| format!("the manifest lacks `{pointer}`"))
    };
    let silences: Vec<SourceRange> = list("/transcript/silences")?
        .iter()
        .map(span)
        .collect::<Result<_>>()?;
    let breaths = list("/transcript/silences")?
        .iter()
        .filter_map(|silence| silence.get("breath"))
        .map(span)
        .collect::<Result<_>>()?;
    let mut words: Vec<SourceRange> = list("/transcript/words")?
        .iter()
        .map(span)
        .collect::<Result<_>>()?;
    words.sort();
    let duration = Micros(
        manifest
            .pointer("/files/0/duration_us")
            .and_then(Value::as_i64)
            .context("the manifest lacks the duration of the base fixture")?,
    );
    Ok(Known {
        speech: outside(&silences, duration),
        silences,
        breaths,
        words,
        duration,
    })
}

/// What is left of `[0, duration)` outside the sorted `ranges`.
fn outside(ranges: &[SourceRange], duration: Micros) -> Vec<SourceRange> {
    let mut rest = Vec::new();
    let mut cursor = Micros::ZERO;
    for range in ranges {
        if range.start > cursor {
            rest.push(SourceRange::new(cursor, range.start));
        }
        cursor = cursor.max(range.end);
    }
    if duration > cursor {
        rest.push(SourceRange::new(cursor, duration));
    }
    rest
}

fn process(
    ae: &Path,
    project: &Path,
    cache: &Path,
    intensity: &str,
    export: Option<&Path>,
) -> Result<Processed> {
    let mut args: Vec<OsString> = vec![
        "process".into(),
        project.into(),
        "--cuts".into(),
        intensity.into(),
        "--cache".into(),
        cache.into(),
    ];
    if let Some(folder) = export {
        args.push("--export".into());
        args.push(folder.into());
    }
    let output = run_ae(ae, &args)?;
    let line = output
        .lines()
        .find(|line| line.starts_with('{'))
        .context("`ae process` printed nothing")?;
    Ok(serde_json::from_str(line)?)
}

fn cut_ranges(operations: &[Operation]) -> Vec<SourceRange> {
    operations
        .iter()
        .filter(|operation| operation.kind == OpKind::Cut)
        .map(|operation| operation.range)
        .collect()
}

/// What one intensity did on the clean fixture.
struct Run {
    name: &'static str,
    edges: usize,
    edges_within: usize,
    worst_edge_ms: i64,
    invasion_ms: i64,
    borderline: usize,
    cuts: usize,
    expected_cuts: usize,
    processed: Processed,
}

/// Longest stretch, in milliseconds, that any of `ranges` takes from a word.
fn invasion_ms(ranges: &[SourceRange], words: &[SourceRange]) -> i64 {
    ranges
        .iter()
        .flat_map(|range| words.iter().filter_map(|word| range.intersection(*word)))
        .map(|common| common.duration().0 / 1000)
        .max()
        .unwrap_or(0)
}

/// Distance, in milliseconds, from each of `edges` to the nearest of `others`.
fn edge_errors(edges: &[Micros], others: &[Micros]) -> Vec<i64> {
    edges
        .iter()
        .map(|edge| {
            others
                .iter()
                .map(|other| (other.0 - edge.0).abs())
                .min()
                .unwrap_or(i64::MAX)
                / 1000
        })
        .collect()
}

/// The start and end of each range that are not the start or the end of the file.
fn inner_edges(ranges: &[SourceRange], duration: Micros) -> Vec<Micros> {
    ranges
        .iter()
        .flat_map(|range| [range.start, range.end])
        .filter(|edge| edge.0 > 0 && edge.0 < duration.0 - 50_000)
        .collect()
}

/// Compares the cuts `ae process` made with those the engine makes from the
/// answer key, as the criteria S2-A1 and S2-A2 ask.
fn compare(known: &Known, intensity: Intensity, name: &'static str, processed: Processed) -> Run {
    let params = CutParams::preset(intensity);
    // A silence whose true length is within 50 ms of the minimum may fall on
    // either side of it with a detection error the criterion allows: whether
    // it is cut is not a mistake either way, so it is left out of both sides.
    let borderline: Vec<SourceRange> = known
        .silences
        .iter()
        .copied()
        .filter(|silence| (silence.duration() - params.min_silence).0.abs() <= 50_000)
        .collect();
    let decided = |cuts: Vec<SourceRange>| -> Vec<SourceRange> {
        cuts.into_iter()
            .filter(|cut| !borderline.iter().any(|silence| silence.overlaps(*cut)))
            .collect()
    };
    let expected = decided(cut_ranges(&suggest(
        &CutInput {
            asset_id: AssetId(1),
            duration: known.duration,
            speech: &known.speech,
            breaths: &known.breaths,
        },
        &params,
        1,
    )));
    let found = decided(processed.cut_ranges.clone());
    let errors = edge_errors(
        &inner_edges(&found, known.duration),
        &inner_edges(&expected, known.duration),
    );
    Run {
        name,
        edges: errors.len(),
        edges_within: errors.iter().filter(|&&error| error <= 50).count(),
        worst_edge_ms: errors.iter().copied().max().unwrap_or(0),
        // Every cut, borderline ones included, against every word.
        invasion_ms: invasion_ms(&processed.cut_ranges, &known.words),
        borderline: borderline.len(),
        cuts: found.len(),
        expected_cuts: expected.len(),
        processed,
    }
}

/// S2-A1 and S2-A2, one pair of metrics per intensity.
fn cut_metrics(runs: &[Run]) -> Vec<Metric> {
    let mut metrics = Vec::new();
    for run in runs {
        let ratio = if run.edges == 0 {
            0.0
        } else {
            run.edges_within as f64 / run.edges as f64
        };
        metrics.push(Metric {
            id: format!("S2-A1-{}", run.name),
            description: "cut edges within 50 ms of where the answer key puts them".into(),
            value: ratio,
            unit: "ratio".into(),
            target: ">= 0.95".into(),
            pass: ratio >= 0.95 && run.edges > 0 && run.cuts == run.expected_cuts,
            note: Some(format!(
                "{} of {} edges, worst {} ms; {} cuts for {} expected; {} silences at the \
                 minimum length left out",
                run.edges_within,
                run.edges,
                run.worst_edge_ms,
                run.cuts,
                run.expected_cuts,
                run.borderline
            )),
        });
        metrics.push(Metric {
            id: format!("S2-A2-{}", run.name),
            description: "longest stretch of a word taken by a cut".into(),
            value: run.invasion_ms as f64,
            unit: "ms".into(),
            target: "<= 30".into(),
            pass: run.invasion_ms <= 30,
            note: Some(format!(
                "{} cuts against the words of the answer key",
                run.processed.cut_ranges.len()
            )),
        });
    }
    metrics
}

/// A pause between two words this long must be found by the detector; the
/// detector itself works from about 130 ms.
const PAUSE_TO_FIND: Micros = Micros::from_millis(200);

/// How the silences the detector found compare with the pauses between the
/// words of the answer key.
struct Detection {
    pauses: usize,
    edges: usize,
    edges_within: usize,
    worst_edge_ms: i64,
    silences: usize,
    invasion_ms: i64,
}

/// The detector alone, whatever the intensity: every pause of the answer key
/// (between words, and at the start and end of the file) against the
/// stretches the detector gave as not being speech.
fn detection(known: &Known, speech: &[SourceRange]) -> Detection {
    let silences = outside(speech, known.duration);
    let pauses: Vec<SourceRange> = outside(&known.words, known.duration)
        .into_iter()
        .filter(|pause| pause.duration() >= PAUSE_TO_FIND)
        .collect();
    let errors = edge_errors(
        &inner_edges(&pauses, known.duration),
        &inner_edges(&silences, known.duration),
    );
    Detection {
        pauses: pauses.len(),
        edges: errors.len(),
        edges_within: errors.iter().filter(|&&error| error <= 50).count(),
        worst_edge_ms: errors.iter().copied().max().unwrap_or(0),
        silences: silences.len(),
        invasion_ms: invasion_ms(&silences, &known.words),
    }
}

impl Detection {
    fn ratio(&self) -> f64 {
        if self.edges == 0 {
            0.0
        } else {
            self.edges_within as f64 / self.edges as f64
        }
    }

    fn note(&self) -> String {
        format!(
            "{} of {} edges of the {} pauses of {} ms or more in the answer key, worst {} ms; \
             {} silences detected; longest stretch of a word taken for silence {} ms",
            self.edges_within,
            self.edges,
            self.pauses,
            PAUSE_TO_FIND.0 / 1000,
            self.worst_edge_ms,
            self.silences,
            self.invasion_ms
        )
    }
}

/// S2-A1 and S2-A2 at the level of the detector, on the clean fixture.
fn detection_metric(known: &Known, speech: &[SourceRange]) -> Metric {
    let found = detection(known, speech);
    Metric {
        id: "S2-A1-deteccao".into(),
        description: "edges of the pauses of the answer key found within 50 ms by the detector"
            .into(),
        value: found.ratio(),
        unit: "ratio".into(),
        target: ">= 0.95, no word invaded by more than 30 ms".into(),
        pass: found.ratio() >= 0.95 && found.edges > 0 && found.invasion_ms <= 30,
        note: Some(found.note()),
    }
}

/// The same measurement on the fixture with noise at 10 dB of signal to
/// noise. Informative: the criteria are defined on the clean fixture, and
/// docs/adr/0011 records why the detector is weaker here.
fn noisy_metric(
    ae: &Path,
    fixtures: &Path,
    work: &Path,
    cache: &Path,
    known: &Known,
) -> Result<Metric> {
    // What the detector gives is the same whatever the intensity; what the
    // cuts do with it is not, so each intensity is run and reported.
    let mut runs = Vec::new();
    for (_, name) in INTENSITIES {
        let project = work.join(format!("ruido-{name}.autoedit"));
        run_ae(
            ae,
            &[
                OsString::from("import"),
                project.clone().into(),
                fixtures.join("fala-ruido-snr10.mp4").into(),
            ],
        )?;
        runs.push(process(ae, &project, cache, name, None)?);
    }
    let first = runs.first().context("no intensity was run")?;
    let found = detection(known, &first.speech);
    let breaths_found = known
        .breaths
        .iter()
        .filter(|breath| first.breaths.iter().any(|found| found.overlaps(**breath)))
        .count();
    let invasions: Vec<String> = runs
        .iter()
        .map(|run| invasion_ms(&run.cut_ranges, &known.words).to_string())
        .collect();
    Ok(Metric {
        id: "S2-INFO-ruido".into(),
        description: "the same edges on the fixture with noise at 10 dB of signal to noise".into(),
        value: found.ratio(),
        unit: "ratio".into(),
        target: "informative (docs/adr/0011)".into(),
        pass: true,
        note: Some(format!(
            "{}; the cuts take at most {} ms of a word in the soft, balanced and dynamic \
             intensities (S2-A2 allows 30 on the clean fixture); {breaths_found} of the {} \
             breaths of the answer key detected",
            found.note(),
            invasions.join(", "),
            known.breaths.len()
        )),
    })
}

/// S2-A5, first half: after the first run, opening the project again and
/// running the engine twice more computed no analysis.
fn cache_metric(runs: &[Run]) -> Metric {
    let first = runs
        .first()
        .map_or(0, |run| run.processed.analyses_computed.len());
    let later: usize = runs
        .iter()
        .skip(1)
        .map(|run| run.processed.analyses_computed.len())
        .sum();
    let reopenings = runs.len().saturating_sub(1);
    let hits = (first * reopenings).saturating_sub(later);
    Metric {
        id: "S2-A5-reabrir".into(),
        description: "analyses found in the cache when the project is opened again".into(),
        value: hits as f64,
        unit: format!("of {}", first * reopenings),
        target: format!("= {}", first * reopenings),
        pass: first == 5 && later == 0 && reopenings > 0,
        note: Some(format!(
            "{first} analyses computed on the first run, {later} on the {reopenings} later \
             ones, each a new process that opens the project file"
        )),
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|data| data.modified()).ok()
}

/// S2-A5, second half: on the cache the CLI just filled, a new version of
/// one algorithm leaves exactly that analysis to compute, and computing it
/// adds one file and touches no other.
fn version_metric(ae: &Path, project: &Path, cache: &Path, source: &Path) -> Result<Metric> {
    let listed = run_ae(ae, &[OsString::from("list"), project.into()])?;
    let asset: Value = serde_json::from_str(listed.lines().next().unwrap_or_default())?;
    let fast_hash = asset
        .pointer("/fast_hash")
        .and_then(Value::as_str)
        .context("`ae list` gave no fast_hash")?;
    let duration = Micros(
        asset
            .pointer("/probe/duration")
            .and_then(Value::as_i64)
            .context("`ae list` gave no duration")?,
    );
    let subject = Subject {
        fast_hash,
        voice_track: Some(0),
        has_video: true,
        picture: Picture::Original,
    };
    let sources = Sources {
        ffmpeg: Path::new("ffmpeg"),
        original: source,
        picture: source,
        duration,
    };
    let current = jobs(cache, &subject, &Versions::default());
    if current.len() != 5 || !current.iter().all(Job::is_cached) {
        bail!("the cache does not hold the five analyses of the fixture");
    }

    let mut alone = 0usize;
    let mut problems = Vec::new();
    for kind in AnalysisKind::ALL {
        let mut versions = Versions::default();
        match kind {
            AnalysisKind::Waveform => versions.waveform += 1,
            AnalysisKind::Loudness => versions.loudness += 1,
            AnalysisKind::Vad => versions.vad += 1,
            AnalysisKind::Scenes => versions.scenes += 1,
            AnalysisKind::Breaths => versions.breaths += 1,
        }
        let bumped = jobs(cache, &subject, &versions);
        let pending: Vec<Job> = bumped
            .iter()
            .filter(|job| !job.is_cached())
            .cloned()
            .collect();
        let pending_kinds: Vec<AnalysisKind> = pending.iter().map(|job| job.kind).collect();
        if pending_kinds != [kind] {
            problems.push(format!("{}: pending {pending_kinds:?}", kind.as_str()));
            continue;
        }
        let files_before = crate::sprint00::count_files(cache);
        let stamps: Vec<Option<SystemTime>> =
            current.iter().map(|job| modified(&job.path)).collect();
        ae_analysis::run(&pending, &subject, &sources, &CancelToken::new(), |_, _| {})?;
        let added = crate::sprint00::count_files(cache) - files_before;
        let untouched = current
            .iter()
            .zip(&stamps)
            .all(|(job, stamp)| modified(&job.path) == *stamp);
        if added == 1 && untouched && bumped.iter().all(Job::is_cached) {
            alone += 1;
        } else {
            problems.push(format!(
                "{}: {added} files added, other results untouched: {untouched}",
                kind.as_str()
            ));
        }
    }
    Ok(Metric {
        id: "S2-A5-versao".into(),
        description: "algorithms whose new version invalidated only their own result".into(),
        value: alone as f64,
        unit: "of 5".into(),
        target: "= 5".into(),
        pass: alone == 5 && problems.is_empty(),
        note: Some(if problems.is_empty() {
            "for each analysis in turn: its version raised by one leaves it alone pending, and \
             running it adds one file to the cache and changes no other"
                .into()
        } else {
            problems.join("; ")
        }),
    })
}

/// Mono 16-bit samples of the first audio track, placed on the time of the file.
fn decode_audio(media: &Path) -> Result<Vec<i16>> {
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(media)
        .args(["-map", "0:a:0", "-ac", "1"])
        .args([
            "-af",
            &format!("aresample={SAMPLE_RATE}:async=1:first_pts=0"),
        ])
        .args(["-f", "s16le", "pipe:1"])
        .output()
        .context("failed to run ffmpeg")?;
    if !output.status.success() {
        bail!(
            "audio decode failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(output
        .stdout
        .chunks_exact(2)
        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
        .collect())
}

/// Largest step between neighbouring samples within `reach` samples of each
/// join, as a fraction of full scale.
fn worst_step_near(samples: &[i16], joins: &[i64], reach: i64) -> f64 {
    let mut worst = 0i32;
    for &join in joins {
        let first = usize::try_from((join - reach).max(1)).unwrap_or(1);
        let last = usize::try_from(join + reach)
            .unwrap_or(0)
            .min(samples.len().saturating_sub(1));
        for index in first..=last {
            let step = (i32::from(samples[index]) - i32::from(samples[index - 1])).abs();
            worst = worst.max(step);
        }
    }
    f64::from(worst) / 32_768.0
}

/// S2-A6, length: the export with the most cuts lasts the sum of the kept pieces.
fn export_length_metric(run: &Run) -> Result<Metric> {
    let exported = run
        .processed
        .exported
        .as_ref()
        .context("the dynamic run exported nothing")?;
    let probed = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "csv=p=0",
        ])
        .arg(&exported.output)
        .output()
        .context("failed to run ffprobe")?;
    let measured: f64 = String::from_utf8_lossy(&probed.stdout)
        .trim()
        .parse()
        .context("ffprobe gave no duration for the export")?;
    let difference_ms = measured * 1000.0 - run.processed.output_duration_us as f64 / 1000.0;
    // The fixture is 30 fps.
    let frame_ms = 1000.0 / 30.0;
    Ok(Metric {
        id: "S2-A6-duracao".into(),
        description: "exported length minus the sum of the kept pieces".into(),
        value: difference_ms,
        unit: "ms".into(),
        target: "within +-33.4 (1 frame)".into(),
        pass: difference_ms.abs() <= frame_ms + 0.1
            && (exported.duration_us as f64 / 1000.0 - measured * 1000.0).abs() <= frame_ms,
        note: Some(format!(
            "{} cuts ({}), exported by `ae process`; file of {measured:.3} s, kept pieces add \
             up to {:.3} s",
            run.processed.cut_ranges.len(),
            run.name,
            run.processed.output_duration_us as f64 / 1e6
        )),
    })
}

/// A step between two samples above this, right at a join, is a click.
const CLICK_STEP: f64 = 0.02;
/// Samples each side of a join that are examined: 2 ms, where the fades
/// have brought the sound close to nothing.
const JOIN_REACH: i64 = 96;
/// Fade the exporter puts at each side of a join, in samples.
const EXPORT_FADE: u32 = 480;

/// S2-A6, joins. The silences the engine cuts are quiet on both sides, so a
/// join there would not click even without a fade. Here the cuts are made in
/// the middle of words, where it would: the product export must not click,
/// and the same cuts rendered without the fades must, which shows that the
/// measurement can tell.
fn joins_metric(fixtures: &Path, work: &Path, known: &Known) -> Result<Metric> {
    let source = fixtures.join("fala-base.mp4");
    let (ffmpeg, ffprobe) = (Path::new("ffmpeg"), Path::new("ffprobe"));
    let info = probe(ffprobe, &source)?;
    let flags = classify(&info, &source);
    let encoders = available_h264_encoders(ffmpeg);
    let encoder = encoders.first().context("no usable H.264 encoder")?;

    // 120 ms taken from the middle of every other long word.
    let cuts: Vec<SourceRange> = known
        .words
        .iter()
        .filter(|word| word.duration() >= Micros::from_millis(350))
        .step_by(2)
        .take(12)
        .map(|word| {
            let middle = Micros((word.start.0 + word.end.0) / 2);
            SourceRange::new(
                middle - Micros::from_millis(60),
                middle + Micros::from_millis(60),
            )
        })
        .collect();
    if cuts.len() < 6 {
        bail!("the answer key has too few long words to cut through");
    }
    let map = TimeMap::from_cuts(info.duration, &cuts);

    // The product export.
    let with_fades = work.join("emendas com fade.mp4");
    let request = ExportRequest {
        ffmpeg,
        ffprobe,
        input: &source,
        output: &with_fades,
        info: &info,
        flags: &flags,
        voice_track: 0,
        encoders: &encoders,
        settings: ae_export::ExportSettings::default(),
    };
    let edits = Edits {
        framing: None,
        cuts: &map,
        gains: &[],
        subtitles: None,
        sound: None,
        voice: None,
        effects: None,
        overlays: &[],
        bumpers: Default::default(),
    };
    export_edited(&request, &edits, &CancelToken::new(), |_| {})?;

    // Where the joins are, to the sample: the same frames the exporter keeps.
    let plan = plan_transcode(&info, &flags, u32::MAX).context("the fixture has no picture")?;
    let rate = FrameRate::try_from(plan.frame_rate)?;
    let keep: Vec<FrameRange> = map
        .kept_frames(rate)
        .into_iter()
        .map(|kept| FrameRange {
            start: kept.start,
            end: kept.end,
        })
        .collect();
    let sources = GraphSources {
        video_source_filters: "",
        video_pad: Some("0:v"),
        video_filters: &plan.filter,
        audio_pad: Some("0:a"),
        audio_filters: "",
        audio_post_filters: "",
        audio_mix: None,
    };
    let joins = build_cut_graph_from(&keep, rate, SAMPLE_RATE, EXPORT_FADE, &sources)?.joins;

    // The control: the same frames, joined without any fade.
    let bare = build_cut_graph_from(&keep, rate, SAMPLE_RATE, 0, &sources)?;
    let graph_file = work.join("emendas sem fade.graph.txt");
    fs::write(&graph_file, &bare.filter)?;
    let without_fades = work.join("emendas sem fade.mp4");
    let mut args: Vec<OsString> = vec!["-y".into(), "-i".into(), source.clone().into()];
    args.push("-/filter_complex".into());
    args.push(graph_file.into());
    args.extend(
        [
            "-map",
            &format!("[{VIDEO_LABEL}]"),
            "-map",
            &format!("[{AUDIO_LABEL}]"),
            "-c:v",
            encoder.ffmpeg_name(),
            "-b:v",
            "2M",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
        ]
        .map(OsString::from),
    );
    args.push(without_fades.clone().into());
    RunningFfmpeg::spawn(ffmpeg, args)?.wait(&CancelToken::new(), |_| {})?;

    let faded = worst_step_near(&decode_audio(&with_fades)?, &joins, JOIN_REACH);
    let hard = worst_step_near(&decode_audio(&without_fades)?, &joins, JOIN_REACH);
    Ok(Metric {
        id: "S2-A6-emendas".into(),
        description: "largest step between samples within 2 ms of a join made inside a word".into(),
        value: faded,
        unit: "of full scale".into(),
        target: format!("<= {CLICK_STEP}, and above it without the fades"),
        pass: faded <= CLICK_STEP && hard > CLICK_STEP && hard >= 3.0 * faded,
        note: Some(format!(
            "{} joins inside words, exported by the product; the same joins without the \
             fades step {hard:.3}, {:.0} times more",
            joins.len(),
            hard / faded.max(1e-6)
        )),
    })
}

/// S2-A7, first half: every analysis of ten minutes of 1080p, from nothing.
fn analysis_time(ae: &Path, root: &Path, work: &Path) -> Result<Metric> {
    let source = long_source(root)?;
    let project = work.join("dez-minutos.autoedit");
    run_ae(
        ae,
        &[
            OsString::from("import"),
            project.clone().into(),
            source.into(),
        ],
    )?;
    let started = Instant::now();
    let processed = process(ae, &project, &work.join("cache-dez-minutos"), "soft", None)?;
    let seconds = started.elapsed().as_secs_f64();
    Ok(Metric {
        id: "S2-A7-analise".into(),
        description: "initial analysis of 10 min of 1080p30, from an empty cache".into(),
        value: seconds,
        unit: "s".into(),
        target: "<= 60".into(),
        pass: seconds <= 60.0 && processed.analyses_computed.len() == 5,
        note: Some(format!(
            "{} analyses ({}), scenes read from the original; synthetic source (testsrc2 \
             and a sine tone)",
            processed.analyses_computed.len(),
            processed.analyses_computed.join(", ")
        )),
    })
}

/// Steps of the flow probe of the app (`flowProbe.ts`) that belong to this sprint.
const FLOW_STEPS: [&str; 8] = [
    "analysis",
    "suggest cuts",
    "accept, undo and redo",
    "adjust, reject and suggest again",
    "preview skips the cuts",
    "timeline stays fluid",
    "export with cuts",
    "edits survive reopening",
];

/// The sprint in the real app: after the Sprint 1 flow, the window waits for
/// the analyses, suggests and accepts cuts, undoes and redoes, adjusts one
/// cut and rejects another and runs the engine again, plays across a cut,
/// zooms and scrolls the timeline, exports with the cuts and reopens the
/// project. What it left on disk is then checked from the outside.
fn app_flow(ae: &Path, root: &Path, data: &Path, fixtures: &Path, work: &Path) -> Result<Metric> {
    let media = fixtures.join("ação e vídeos/fala base.mp4");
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
    // A failure in an earlier step keeps the steps of this sprint from running.
    let mut problems: Vec<String> = steps
        .iter()
        .filter(|step| !step.ok)
        .map(|step| format!("{}: {}", step.name, step.detail))
        .collect();
    let own: Vec<&FlowStep> = steps
        .iter()
        .filter(|step| FLOW_STEPS.contains(&step.name.as_str()))
        .collect();
    let done = own.iter().filter(|step| step.ok).count();

    // From the outside: the operations stored in the project and the export.
    let project = dir.join("segundo projeto.autoedit");
    let listed = run_ae(ae, &[OsString::from("operations"), project.into()])?;
    let operations: Vec<Operation> = listed
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()?;
    let cuts: Vec<SourceRange> = operations
        .iter()
        .filter(|operation| operation.kind == OpKind::Cut && operation.state == OpState::Accepted)
        .map(|operation| operation.range)
        .collect();
    if cuts.len() < 5 {
        problems.push(format!(
            "{} accepted cuts stored in the project",
            cuts.len()
        ));
    }
    // The edge dragged in the app and the cut rejected there are in the file
    // as the user's own: pinned and manual, and rejected. Only cuts count:
    // the same flow applies a brand kit (Sprint 10), whose subtitle style is
    // pinned and manual too and stays when the kit is taken off (ADR 0023,
    // harness notes).
    let adjusted = operations
        .iter()
        .filter(|operation| {
            operation.kind == OpKind::Cut && operation.pinned && operation.origin == Origin::Manual
        })
        .count();
    let rejected = operations
        .iter()
        .filter(|operation| operation.kind == OpKind::Cut && operation.state == OpState::Rejected)
        .count();
    if adjusted != 1 || rejected != 1 {
        problems.push(format!(
            "{adjusted} adjusted and {rejected} rejected operations stored, expected 1 of each"
        ));
    }
    // Both projects know which analyses are theirs: the first ran them, the
    // second found every one of them in the cache.
    for name in ["projeto da sonda.autoedit", "segundo projeto.autoedit"] {
        let listed = run_ae(ae, &[OsString::from("analyses"), dir.join(name).into()])?;
        let records = listed.lines().filter(|line| line.starts_with('{')).count();
        if records != 5 {
            problems.push(format!(
                "{records} analyses recorded in `{name}`, expected 5"
            ));
        }
    }
    let source_duration = Micros(44_340_958);
    let expected = TimeMap::from_cuts(source_duration, &cuts).output_duration();
    let exported = dir.join("exportado com cortes.mp4");
    match run_ae(ae, &[OsString::from("probe"), exported.into()]) {
        Ok(line) => {
            let probed: Value = serde_json::from_str(line.trim())?;
            let audio = probed
                .pointer("/info/audio")
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            let close = |pointer: &str| {
                probed
                    .pointer(pointer)
                    .and_then(Value::as_i64)
                    .is_some_and(|us| (us - expected.0).abs() <= 34_000)
            };
            if audio != 1 || !close("/info/duration") || !close("/info/video/duration") {
                problems.push(format!(
                    "export with cuts: {audio} audio tracks, durations {:?} and {:?}, expected \
                     {} us",
                    probed.pointer("/info/duration"),
                    probed.pointer("/info/video/duration"),
                    expected.0
                ));
            }
        }
        Err(error) => problems.push(format!("export with cuts: {error:#}")),
    }

    Ok(Metric {
        id: "S2-app-fluxo".into(),
        description: "steps of analyse, cut, review, preview, export and reopen done by the \
                      built app"
            .into(),
        value: done as f64,
        unit: format!("of {}", FLOW_STEPS.len()),
        target: format!("= {}", FLOW_STEPS.len()),
        pass: done == FLOW_STEPS.len() && problems.is_empty(),
        note: Some(if problems.is_empty() {
            format!(
                "{}; from the outside: {} accepted cuts, 1 adjusted and 1 rejected in the \
                 project, 5 analyses recorded in each project, export of {:.3} s",
                own.iter()
                    .map(|step| format!("{}: {}", step.name, step.detail))
                    .collect::<Vec<_>>()
                    .join("; "),
                cuts.len(),
                expected.0 as f64 / 1e6
            )
        } else {
            problems.join("; ")
        }),
    })
}

/// The player of the app going over cut lists, on the kind of file it
/// plays in the product: a proxy (H.264 with a keyframe every half second)
/// served through `stream://`. On the proxy of the fixture, the list of the
/// proof P1 (docs/adr/0004), judged the same way, and a list with kept
/// pieces of one and two frames; on the proxy of ten minutes, a list with
/// cuts of about twenty seconds. That proof left the last two to this sprint.
fn preview_metrics(
    ae: &Path,
    root: &Path,
    data: &Path,
    fixtures: &Path,
    work: &Path,
) -> Result<Vec<Metric>> {
    let proxy_of = |source: PathBuf, name: &str| -> Result<PathBuf> {
        let proxy = work.join(name);
        run_ae(
            ae,
            &[OsString::from("proxy"), source.into(), proxy.clone().into()],
        )?;
        Ok(proxy)
    };
    let short_file = proxy_of(fixtures.join("fala-base.mp4"), "previa-proxy.mp4")?;
    let long_file = proxy_of(long_source(root)?, "previa-proxy-dez-minutos.mp4")?;
    let on_fixture =
        crate::sprint00::preview_probe(root, data, &work.join("previa-pulos.json"), &short_file)?;
    let on_long = crate::sprint00::preview_probe(
        root,
        data,
        &work.join("previa-pulos-dez-minutos.json"),
        &long_file,
    )?;

    // The bar of the proof P1: 95% of the jumps on the right frame, at most
    // one frame early or late. Where `timed` is false only the right frame
    // is required, and the timing is reported.
    let metric =
        |id: &str, description: &str, list: &str, timed: bool, jumps: crate::sprint00::Jumps| {
            Metric {
                id: id.into(),
                description: description.into(),
                value: jumps.on_time as f64,
                unit: format!("of {}", jumps.total),
                target: if timed {
                    format!(">= {}", (jumps.total as f64 * 0.95).ceil())
                } else {
                    "no wrong frame; the timing is informative (docs/adr/0012, item 15)".into()
                },
                pass: jumps.wrong_frame == 0 && (!timed || jumps.ratio() >= 0.95),
                note: Some(format!(
                    "delay from {:.2} to {:.2} frames; {} jumps resumed on the wrong frame; {list}",
                    jumps.earliest, jumps.latest, jumps.wrong_frame
                )),
            }
        };
    Ok(vec![
        metric(
            "S2-previa-pulos",
            "jumps of the preview resumed within 1 frame, on the cut list of the proof P1",
            "pieces of 10, 15 and 20 frames, cuts of 3, 7, 11 and 15; proxy of the fixture",
            true,
            crate::sprint00::judge_jumps(&on_fixture.segments, &on_fixture.jumps)?,
        ),
        metric(
            "S2-previa-curtos",
            "jumps of the preview resumed within 1 frame, around kept pieces of 1 and 2 frames",
            "pieces of 15 frames alternating with pieces of 1 and 2, cuts of 5; proxy of the \
             fixture",
            false,
            crate::sprint00::judge_jumps(&on_fixture.short_segments, &on_fixture.short_jumps)?,
        ),
        metric(
            "S2-previa-longos",
            "jumps of the preview resumed within 1 frame, over cuts of about 20 s",
            "pieces of 15 frames, cuts of 19 to 23 s; proxy of 10 min of 1080p30 (synthetic)",
            true,
            crate::sprint00::judge_jumps(&on_long.long_segments, &on_long.long_jumps)?,
        ),
    ])
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TimelineReport {
    pub(crate) frames: u32,
    pub(crate) fps: f64,
    pub(crate) p95_ms: f64,
    pub(crate) worst_ms: f64,
    pub(crate) slow_frames: u32,
    pub(crate) picture_changed: bool,
    pub(crate) canvas_width: u32,
}

/// S2-A7, second half: frames per second of the timeline while it is zoomed
/// and scrolled on every frame, on a simulated project of two hours.
/// Measured by Playwright in Edge (the engine of WebView2) on the web build.
fn timeline_fps(root: &Path, work: &Path) -> Result<Metric> {
    let report = work.join("timeline-fps.json");
    let log = fs::File::create(root.join("logs/accept-playwright-timeline.log"))?;
    let status = crate::util::shim("pnpm")
        .args(["-C", "apps/desktop", "exec", "playwright", "test"])
        .arg("e2e/timeline-fps.spec.ts")
        .env("PARECEREDIT_TIMELINE_REPORT", &report)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .status()
        .context("failed to start pnpm")?;
    let text = fs::read_to_string(&report).with_context(|| {
        format!(
            "the browser test wrote no report (exit {status}): see \
             logs/accept-playwright-timeline.log"
        )
    })?;
    let report: TimelineReport = serde_json::from_str(&text)?;
    Ok(Metric {
        id: "S2-A7-timeline".into(),
        description: "frames per second of the timeline on a project of 2 h".into(),
        value: report.fps,
        unit: "fps".into(),
        target: ">= 58 (60 Hz display)".into(),
        pass: status.success() && report.fps >= 58.0 && report.picture_changed,
        note: Some(format!(
            "{} frames; 95% within {:.1} ms, worst {:.1} ms, {} over 25 ms; 3000 cuts, 240 \
             thumbnails, canvas of {} device pixels (window of 1920x1080 at 150%); zoom and \
             scroll on every frame; Edge with simulated IPC",
            report.frames, report.p95_ms, report.worst_ms, report.slow_frames, report.canvas_width
        )),
    })
}

pub fn measure(root: &Path) -> Result<Vec<Metric>> {
    let work = root.join("target/accept/sprint02");
    if work.exists() {
        fs::remove_dir_all(&work)?;
    }
    fs::create_dir_all(&work)?;
    fs::create_dir_all(root.join("logs"))?;
    let fixtures = root.join("tests/fixtures");
    let known = known(&fixtures)?;
    let ae = build_cli(root)?;

    // One project with the clean fixture, processed in each intensity with
    // one cache: the first run analyses, the others must find everything.
    let project = work.join("aceite.autoedit");
    let cache = work.join("cache");
    let source = fixtures.join("fala-base.mp4");
    run_ae(
        &ae,
        &[
            OsString::from("import"),
            project.clone().into(),
            source.clone().into(),
        ],
    )?;
    let mut runs = Vec::new();
    for (intensity, name) in INTENSITIES {
        let export = (intensity == Intensity::Dynamic).then(|| work.join("exportado"));
        let processed = process(&ae, &project, &cache, name, export.as_deref())?;
        runs.push(compare(&known, intensity, name, processed));
    }

    let mut metrics = cut_metrics(&runs);
    let dynamic = runs.last().context("no intensity was run")?;
    metrics.push(detection_metric(&known, &dynamic.processed.speech));
    metrics.push(noisy_metric(&ae, &fixtures, &work, &cache, &known)?);
    metrics.push(cache_metric(&runs));
    metrics.push(version_metric(&ae, &project, &cache, &source)?);
    metrics.push(export_length_metric(dynamic)?);
    metrics.push(joins_metric(&fixtures, &work, &known)?);
    metrics.push(analysis_time(&ae, root, &work)?);

    crate::sprint00::build_app(root)?;
    let data = crate::sprint00::fresh_app_data(&work)?;
    let real = crate::sprint00::RealData::snapshot();
    metrics.push(app_flow(&ae, root, &data, &fixtures, &work)?);
    metrics.extend(preview_metrics(&ae, root, &data, &fixtures, &work)?);
    metrics.push(crate::sprint00::data_folder_metric(
        "S2-INV-dados",
        &data,
        &real,
    ));
    metrics.push(timeline_fps(root, &work)?);
    Ok(metrics)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(start: i64, end: i64) -> SourceRange {
        SourceRange::new(Micros::from_millis(start), Micros::from_millis(end))
    }

    #[test]
    fn a_click_near_a_join_is_found_and_one_far_away_is_not() {
        let mut samples = vec![0i16; 48_000];
        // A jump of most of the scale 10 ms after the join at half a second.
        samples[24_480] = 20_000;
        assert!(worst_step_near(&samples, &[24_000], 2400) > 0.5);
        assert_eq!(worst_step_near(&samples, &[24_000], JOIN_REACH), 0.0);
        assert_eq!(worst_step_near(&samples, &[10_000], 2400), 0.0);
        assert_eq!(worst_step_near(&samples, &[], 2400), 0.0);
        // Joins at the very ends do not read outside the samples.
        assert_eq!(worst_step_near(&samples, &[0, 47_999, 90_000], 2400), 0.0);
    }

    #[test]
    fn steps_of_this_sprint_are_told_from_the_others() {
        assert!(FLOW_STEPS.contains(&"suggest cuts"));
        assert!(!FLOW_STEPS.contains(&"create project"));
    }

    /// Words at 1-2 s and 2.3-3 s and 3.05-4 s in a file of 5 s.
    fn sample() -> Known {
        let words = vec![ms(1000, 2000), ms(2300, 3000), ms(3050, 4000)];
        let silences = vec![ms(0, 1000), ms(2000, 2300), ms(4000, 5000)];
        let duration = Micros::from_millis(5000);
        Known {
            speech: outside(&silences, duration),
            silences,
            breaths: Vec::new(),
            words,
            duration,
        }
    }

    #[test]
    fn what_is_outside_some_ranges_is_the_rest_of_the_file() {
        let duration = Micros::from_millis(5000);
        assert_eq!(
            outside(&[ms(1000, 2000), ms(1500, 3000)], duration),
            [ms(0, 1000), ms(3000, 5000)]
        );
        assert_eq!(outside(&[], duration), [ms(0, 5000)]);
        assert!(outside(&[ms(0, 5000)], duration).is_empty());
    }

    #[test]
    fn a_detector_that_matches_the_answer_key_scores_full() {
        let known = sample();
        // Off by 20 ms at one edge; the 50 ms pause between the last two
        // words is too short to be expected.
        let found = detection(&known, &[ms(1020, 2000), ms(2300, 4000)]);
        assert_eq!((found.pauses, found.edges, found.edges_within), (3, 4, 4));
        assert_eq!(found.worst_edge_ms, 20);
        // The silence found runs 20 ms into the first word.
        assert_eq!(found.invasion_ms, 20);
        assert_eq!(found.ratio(), 1.0);
    }

    #[test]
    fn missed_pauses_and_eaten_words_lower_the_score() {
        let known = sample();
        // The pause at 2-2.3 s is missed, and the first word is taken for
        // silence up to 1.4 s.
        let found = detection(&known, &[ms(1400, 4000)]);
        assert_eq!((found.edges, found.edges_within), (4, 1));
        assert_eq!(found.invasion_ms, 400);
        assert!(found.ratio() < 0.95);
        // Nothing detected as speech at all.
        let nothing = detection(&known, &[]);
        assert_eq!(nothing.edges_within, 0);
        assert_eq!(nothing.invasion_ms, 1000);
    }

    #[test]
    fn edges_at_the_ends_of_the_file_do_not_count() {
        let duration = Micros::from_millis(5000);
        assert_eq!(
            inner_edges(&[ms(0, 1000), ms(4000, 5000)], duration),
            [Micros::from_millis(1000), Micros::from_millis(4000)]
        );
    }
}
