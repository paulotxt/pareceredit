//! Acceptance of Sprint 11 (ADR 0023).
//!
//! - S11-A1: the regression. The measurements of Sprints 1 to 10 run again,
//!   one sprint after the other, unchanged, into this sprint's metrics file
//!   only. A metric that fails counts only when it is not in the caveat map
//!   of ADR 0023, item 6, under the condition written there; every [M]
//!   criterion of those sprints in docs/SPRINTS.md must have a metric.
//! - The frame-rate ceiling of an empty page is measured right before the
//!   two timeline measures (item 7), as a diagnostic.
//! - The profile (items 10 to 12): ten minutes of speech in 1080p with
//!   everything v2 adds to an export, built the way the app builds it, then
//!   exported by the CLI inside a job object: peak memory against the 1.5 GB
//!   of §12, and processor time as a record.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use anyhow::{bail, Context, Result};
use serde::Deserialize;

use crate::accept::Metric;
use crate::memory::MeasuredJob;

/// The sprints the regression measures (ADR 0023, item 1).
const SPRINTS: std::ops::RangeInclusive<u32> = 1..=10;
/// The frame rate both timeline measures ask for (S2-A7, S8-A3).
const TIMELINE_FPS: f64 = 58.0;

fn measure_sprint(sprint: u32, root: &Path) -> Result<Vec<Metric>> {
    match sprint {
        1 => crate::sprint01::measure(root),
        2 => crate::sprint02::measure(root),
        3 => crate::sprint03::measure(root),
        4 => crate::sprint04::measure(root),
        5 => crate::sprint05::measure(root),
        6 => crate::sprint06::measure(root),
        7 => crate::sprint07::measure(root),
        8 => crate::sprint08::measure(root),
        9 => crate::sprint09::measure(root),
        10 => crate::sprint10::measure(root),
        _ => anyhow::bail!("sprint {sprint} is not part of the regression"),
    }
}

/// The [M] criteria of Sprints 1 to 10, as `docs/SPRINTS.md` marks them:
/// `**S2-A1 [M]:**`.
fn measured_criteria(sprints: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for line in sprints.lines() {
        let Some(rest) = line.trim_start().strip_prefix("- **") else {
            continue;
        };
        let Some(id) = rest.split_whitespace().next() else {
            continue;
        };
        let marked = rest[id.len()..].trim_start().starts_with("[M]");
        let sprint = id
            .strip_prefix('S')
            .and_then(|tail| tail.split('-').next())
            .and_then(|number| number.parse::<u32>().ok());
        if marked && sprint.is_some_and(|sprint| SPRINTS.contains(&sprint)) {
            found.insert(id.to_owned());
        }
    }
    found
}

/// Whether metric `id` belongs to criterion `criterion` (`S2-A1-soft` and
/// `S2-A1` belong to `S2-A1`; `S2-A10` does not).
fn belongs(id: &str, criterion: &str) -> bool {
    id == criterion
        || id
            .strip_prefix(criterion)
            .is_some_and(|rest| rest.starts_with('-'))
}

fn passed(metrics: &[Metric], id: &str) -> bool {
    metrics.iter().any(|metric| metric.id == id && metric.pass)
}

/// The caveat of ADR 0023, item 6, that covers the failed metric `id`, when
/// its condition holds in this same run. `None`: the failure counts.
pub fn caveat(id: &str, metrics: &[Metric]) -> Option<&'static str> {
    let ceiling_below = |probe: &str| {
        metrics
            .iter()
            .find(|metric| metric.id == probe)
            .is_some_and(|metric| metric.value < TIMELINE_FPS)
    };
    match id {
        "S5-A2-speech" if passed(metrics, "S5-A2-speech-vs-clean") => {
            Some("ADR 0015, item 37 (S5-A2-speech-vs-clean passou)")
        }
        "S9-A3-picture"
            if ["S9-A3-speech", "S9-A3-hlg", "S9-A3-paridade"]
                .iter()
                .all(|other| passed(metrics, other)) =>
        {
            Some("ADR 0020, item 24, nota da S9-T07 (fala, HLG e paridade passaram)")
        }
        "S2-A7-timeline" if ceiling_below("S11-teto-fps-s2") => {
            Some("B7 e B9: a página vazia ficou abaixo de 58 fps na mesma rodada")
        }
        "S8-A3" if ceiling_below("S11-teto-fps-s8") => {
            Some("B7 e B9: a página vazia ficou abaixo de 58 fps na mesma rodada")
        }
        _ => None,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CeilingReport {
    frames: u32,
    fps: f64,
    slow_frames: u32,
}

/// ADR 0023, item 7: the frame rate of an empty page in the same Edge, with
/// the timing loop of the timeline tests. Diagnostic: always passes when it
/// was measured.
pub(crate) fn ceiling(root: &Path, id: &str) -> Result<Metric> {
    let work = root.join("target/accept/sprint11");
    fs::create_dir_all(&work)?;
    let report = work.join(format!("{id}.json"));
    if report.exists() {
        fs::remove_file(&report)?;
    }
    let log_path = root.join(format!("logs/accept-s11-{id}.log"));
    let log = fs::File::create(&log_path)?;
    let status = crate::util::shim("pnpm")
        .args(["-C", "apps/desktop", "exec", "playwright", "test"])
        .arg("e2e/fps-ceiling.spec.ts")
        .env("PARECEREDIT_CEILING_REPORT", &report)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .status()
        .context("failed to start pnpm")?;
    let text = fs::read_to_string(&report).with_context(|| {
        format!(
            "the ceiling probe wrote no report (exit {status}): see {}",
            log_path.display()
        )
    })?;
    let report: CeilingReport = serde_json::from_str(&text)?;
    Ok(Metric {
        id: id.into(),
        description: "quadros por segundo de uma página vazia no mesmo Edge (teto da máquina)"
            .into(),
        value: report.fps,
        unit: "fps".into(),
        target: "diagnóstico, sem limite".into(),
        pass: status.success(),
        note: Some(format!(
            "{} quadros, {} acima de 25 ms; janela de 1920x1080 a 150%",
            report.frames, report.slow_frames
        )),
    })
}

fn failed_measure(sprint: u32, error: &anyhow::Error) -> Metric {
    Metric {
        id: format!("S{sprint}-medicao"),
        description: format!("a medição da Sprint {sprint} terminou"),
        value: 0.0,
        unit: "".into(),
        target: "sem erro".into(),
        pass: false,
        note: Some(format!("{error:#}")),
    }
}

/// S11-A1 over the metrics of the regression (ADR 0023, items 4 to 6).
fn regression_metric(root: &Path, metrics: &[Metric]) -> Result<Metric> {
    let sprints = fs::read_to_string(root.join("docs/SPRINTS.md"))?;
    let criteria = measured_criteria(&sprints);
    let uncovered: Vec<&String> = criteria
        .iter()
        .filter(|criterion| !metrics.iter().any(|metric| belongs(&metric.id, criterion)))
        .collect();
    let mut counted = Vec::new();
    let mut caveated = Vec::new();
    for metric in metrics.iter().filter(|metric| !metric.pass) {
        match caveat(&metric.id, metrics) {
            Some(reason) => caveated.push(format!("{} ({reason})", metric.id)),
            None => counted.push(metric.id.clone()),
        }
    }
    let regression = metrics
        .iter()
        .filter(|metric| !metric.id.starts_with("S11-"))
        .count();
    Ok(Metric {
        id: "S11-A1".into(),
        description: "métricas das Sprints 1 a 10 que reprovaram sem ressalva do ADR 0023, \
                      e critérios [M] sem métrica"
            .into(),
        value: (counted.len() + uncovered.len()) as f64,
        unit: "problemas".into(),
        target: "= 0".into(),
        pass: counted.is_empty() && uncovered.is_empty() && !criteria.is_empty(),
        note: Some(format!(
            "{regression} métricas de {} critérios [M]; reprovadas sem ressalva: {}; com \
             ressalva: {}; critérios sem métrica: {}",
            criteria.len(),
            list(&counted),
            list(&caveated),
            list(&uncovered)
        )),
    })
}

fn list<T: AsRef<str>>(items: &[T]) -> String {
    if items.is_empty() {
        "nenhuma".into()
    } else {
        items
            .iter()
            .map(AsRef::as_ref)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// The transcription model of the preparation (the one of S6-A1).
const MODEL: &str = "small-q5_1";
/// §12, "processando": 1.5 GB (ADR 0023, item 11).
const MEMORY_LIMIT: u64 = 1536 << 20;
const PROFILE_SECONDS: u32 = 600;

fn mib(bytes: u64) -> f64 {
    bytes as f64 / f64::from(1u32 << 20)
}

/// `ffmpeg` with the given arguments, quiet; fails with its message.
fn ffmpeg(args: &[&str], output: &Path) -> Result<()> {
    let result = Command::new("ffmpeg")
        .args(["-hide_banner", "-v", "error", "-nostdin", "-y"])
        .args(args)
        .arg(output)
        .stdin(Stdio::null())
        .output()
        .context("failed to start ffmpeg")?;
    if !result.status.success() {
        bail!(
            "ffmpeg could not write {}: {}",
            output.display(),
            String::from_utf8_lossy(&result.stderr).trim()
        );
    }
    Ok(())
}

/// Ten minutes of `fala-base.mp4`, repeated and scaled to 1080p30. Kept
/// between runs, beside the other long sources.
fn profile_source(root: &Path) -> Result<PathBuf> {
    let dir = root.join("target/accept/cache");
    let source = dir.join("fala-dez-minutos-1080p.mp4");
    if source.exists() {
        return Ok(source);
    }
    fs::create_dir_all(&dir)?;
    let part = dir.join("fala-dez-minutos-1080p.part.mp4");
    let base = root.join("tests/fixtures/fala-base.mp4");
    let seconds = PROFILE_SECONDS.to_string();
    ffmpeg(
        &[
            "-stream_loop",
            "-1",
            "-i",
            &base.to_string_lossy(),
            "-t",
            &seconds,
            "-vf",
            "scale=1920:1080,fps=30",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-crf",
            "20",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-b:a",
            "160k",
        ],
        &part,
    )?;
    fs::rename(&part, &source)?;
    Ok(source)
}

/// The CLI with the application folders of the profile, so neither the
/// user's settings nor their sound library are read or written.
fn ae_command(ae: &Path, app_data: &AppData, args: &[OsString]) -> Command {
    let mut command = Command::new(ae);
    command
        .args(args)
        .env("LOCALAPPDATA", &app_data.local)
        .env("APPDATA", &app_data.roaming)
        .stdin(Stdio::null());
    command
}

fn run_ae(ae: &Path, app_data: &AppData, args: &[OsString]) -> Result<String> {
    let output = ae_command(ae, app_data, args)
        .output()
        .context("failed to start ae")?;
    if !output.status.success() {
        bail!(
            "`ae {}` failed: {}",
            args.first()
                .map(|arg| arg.to_string_lossy())
                .unwrap_or_default(),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

struct AppData {
    local: PathBuf,
    roaming: PathBuf,
}

/// What the project of the profile holds, for the report.
struct Built {
    words: usize,
    parts: Vec<&'static str>,
}

/// Builds the v2 project of the profile (ADR 0023, item 10). The CLI does
/// what it can (import, kit, cuts, transcription, subtitles, voice); the
/// rest goes in through the same library calls the app makes.
fn build_profile(
    root: &Path,
    ae: &Path,
    dir: &Path,
    app_data: &AppData,
    project: &Path,
) -> Result<Built> {
    let ffprobe = Path::new("ffprobe");
    let media = dir.join("midia");
    fs::create_dir_all(&media)?;
    let source = profile_source(root)?;
    // The pieces a user would bring: a logo, an opener, a closer, a song,
    // a B-roll clip and a LUT, all made here.
    let logo = media.join("logo.png");
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "color=c=0xFFC82E:s=320x120",
            "-frames:v",
            "1",
        ],
        &logo,
    )?;
    for (name, colour) in [
        ("abertura.mp4", "0x1F2A44"),
        ("encerramento.mp4", "0x2E1F44"),
    ] {
        ffmpeg(
            &[
                "-f",
                "lavfi",
                "-i",
                &format!("color=c={colour}:s=1920x1080:r=30:d=3"),
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=660:sample_rate=48000:duration=3",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-shortest",
            ],
            &media.join(name),
        )?;
    }
    let music = media.join("musica.m4a");
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=220:sample_rate=48000:duration=620",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=330:sample_rate=48000:duration=620",
            "-filter_complex",
            "[0][1]amix=inputs=2,pan=stereo|c0=c0|c1=c0",
            "-c:a",
            "aac",
            "-b:a",
            "160k",
        ],
        &music,
    )?;
    let broll = media.join("broll.mp4");
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=1280x720:rate=30:duration=8",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
        ],
        &broll,
    )?;
    let cube = media.join("quente.cube");
    fs::write(
        &cube,
        "TITLE \"Quente\"\nLUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 0.9\n1 0 0.9\n         0 1 0.9\n1 1 0.9\n",
    )?;

    // The kit, as the app keeps it in %APPDATA%\ParecerEdit\brands.
    let brands = app_data.roaming.join("ParecerEdit").join("brands");
    let kits = ae_brand::Kits::new(&brands);
    let kit = kits.create("Perfil da v2")?;
    kits.import(ffprobe, &kit.id, ae_brand::KitFile::Logo, &logo)?;
    kits.import(
        ffprobe,
        &kit.id,
        ae_brand::KitFile::Intro,
        &media.join("abertura.mp4"),
    )?;
    kits.import(
        ffprobe,
        &kit.id,
        ae_brand::KitFile::Outro,
        &media.join("encerramento.mp4"),
    )?;
    // The sound library the app writes on first use.
    ae_effects::ensure_builtin(&app_data.local.join("ParecerEdit").join("effects"))?;

    let cache = dir.join("cache");
    let args = |list: &[&dyn AsRef<std::ffi::OsStr>]| -> Vec<OsString> {
        list.iter().map(|arg| arg.as_ref().to_os_string()).collect()
    };
    run_ae(ae, app_data, &args(&[&"import", &project, &source]))?;
    run_ae(
        ae,
        app_data,
        &args(&[
            &"brand",
            &"apply",
            &project,
            &"1",
            &kit.id,
            &"--brands",
            &brands,
        ]),
    )?;
    // After the kit: the subtitles take the Kinetic template.
    let output = run_ae(
        ae,
        app_data,
        &args(&[
            &"process",
            &project,
            &"--cuts",
            &"balanced",
            &"--transcribe",
            &"--model",
            &MODEL,
            &"--models",
            &root.join("models"),
            &"--captions",
            &"kinetic",
            &"--audio",
            &"podcast",
            &"--cache",
            &cache,
        ]),
    )?;
    let words = output
        .lines()
        .filter(|line| line.starts_with('{'))
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter_map(|line| line["words"].as_array().map(Vec::len))
        .sum();

    // What the CLI does not do, through the library, as the app does it.
    let mut store = ae_store::ProjectStore::open(project)?;
    let asset = store
        .assets()?
        .into_iter()
        .next()
        .context("the profile project has no media")?;
    ae_frame::reframe::set_format(
        &mut store,
        &asset,
        Some((ae_frame::Aspect::Vertical, ae_frame::FollowMode::Center)),
        false,
    )?;
    let luts = app_data.roaming.join("ParecerEdit").join("luts");
    fs::create_dir_all(&luts)?;
    let lut = ae_frame::colour::import_lut(&cube, &luts)?;
    ae_frame::colour::set_colour(
        &mut store,
        &asset,
        Some(ae_frame::ColourParams {
            lut: Some(lut),
            intensity: 80.0,
            exposure: 0.2,
            contrast: 10.0,
            saturation: 110.0,
        }),
    )?;
    let song = ae_tracks::probe_file(ffprobe, &music)?.file;
    ae_tracks::music::add_music(&mut store, &asset, song, None, 0)?;
    ae_tracks::ducking::set_ducking(
        &mut store,
        &asset,
        ae_tracks::ducking::DuckingParams::default(),
    )?;
    let clip = ae_tracks::probe_file(ffprobe, &broll)?.file;
    ae_tracks::overlay::add_overlay(&mut store, &asset, clip, 30_000_000)?;
    // An effect every minute, of a different kind each time.
    for (minute, category) in ae_effects::Category::ALL.iter().enumerate() {
        let at = ae_core::time::Micros::from_millis(minute as i64 * 60_000 + 20_000);
        ae_effects::project::add_effect(
            &mut store,
            &asset,
            ae_effects::project::Place::Source(at),
            &ae_effects::sound_id(*category, 0),
            -6.0,
        )?;
    }
    Ok(Built {
        words,
        parts: vec![
            "cortes",
            "legendas Kinetic",
            "cadeia da voz (podcast)",
            "música com ducking",
            "10 efeitos sonoros",
            "B-roll",
            "reenquadramento 9:16",
            "LUT com cor",
            "kit com logo, abertura e encerramento",
        ],
    })
}

/// S11-A2, with an error turned into a failed metric that says why.
fn upgrade_metric(root: &Path) -> Metric {
    crate::upgrade::metric(root, &crate::upgrade::V1).unwrap_or_else(|error| Metric {
        id: "S11-A2".into(),
        description: "o instalador da v2 instala sobre a v1 preservando projetos e configurações"
            .into(),
        value: 0.0,
        unit: "pass".into(),
        target: "= 1".into(),
        pass: false,
        note: Some(format!("{error:#}")),
    })
}

/// ADR 0023, items 10 to 12: the export of the v2 project, measured.
fn profile_metrics(root: &Path) -> Result<Vec<Metric>> {
    let dir = root.join("target/accept/sprint11/perfil");
    if dir.exists() {
        fs::remove_dir_all(&dir)?;
    }
    fs::create_dir_all(&dir)?;
    let app_data = AppData {
        local: dir.join("appdata/Local"),
        roaming: dir.join("appdata/Roaming"),
    };
    fs::create_dir_all(&app_data.local)?;
    fs::create_dir_all(&app_data.roaming)?;
    let ae = crate::sprint01::build_cli(root)?;
    let project = dir.join("perfil da v2.autoedit");
    let built = build_profile(root, &ae, &dir, &app_data, &project)?;

    let export = dir.join("exportado");
    let job = MeasuredJob::new()?;
    let stdout = dir.join("export.out.txt");
    let stderr = dir.join("export.err.txt");
    let started = Instant::now();
    let args: Vec<OsString> = vec![
        "process".into(),
        project.clone().into(),
        // `ae process` wants a step: the format the project already has,
        // so the measure is the export.
        "--reframe".into(),
        "9:16".into(),
        "--export".into(),
        export.clone().into(),
        "--cache".into(),
        dir.join("cache").into(),
    ];
    let (status, peaks) = job.run(
        ae_command(&ae, &app_data, &args)
            .stdout(fs::File::create(&stdout)?)
            .stderr(fs::File::create(&stderr)?),
    )?;
    let wall = started.elapsed().as_secs_f64();
    let cpu = job.cpu_seconds()?;
    if !status.success() {
        bail!(
            "the measured export failed: {}",
            fs::read_to_string(&stderr).unwrap_or_default().trim()
        );
    }
    let output = fs::read_to_string(&stdout)?;
    let exported = output
        .lines()
        .filter(|line| line.starts_with('{'))
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .find_map(|line| {
            let exported = &line["exported"];
            (exported["validated"] == true).then(|| {
                (
                    exported["duration_us"].as_i64().unwrap_or(0) as f64 / 1e6,
                    exported["encoder"].as_str().unwrap_or("?").to_owned(),
                )
            })
        });
    let produced = exported.is_some();
    let (duration, encoder) = exported.unwrap_or((f64::NAN, "?".into()));
    let parts = built.parts.join(", ");
    Ok(vec![
        Metric {
            id: "S11-perfil-ram".into(),
            description: "pico de memória da exportação de 10 min em 1080p com tudo o que a v2 \
                          soma, a CLI e todo processo que ela abriu"
                .into(),
            value: mib(peaks.job_committed),
            unit: "MiB".into(),
            target: format!("<= {} (1,5 GB da §12)", MEMORY_LIMIT >> 20),
            pass: peaks.job_committed <= MEMORY_LIMIT && produced,
            note: Some(format!(
                "projeto com {parts}; {} palavras transcritas na preparação, fora da medição; \
                 maior processo {:.0} MiB; conjunto de trabalho do ae {:.0} MiB",
                built.words,
                mib(peaks.process_committed),
                mib(peaks.command_working_set)
            )),
        },
        Metric {
            id: "S11-perfil-cpu".into(),
            description: "tempo de processador da mesma exportação, somado em todos os \
                          processos do job (registro, sem limite)"
                .into(),
            value: cpu,
            unit: "s".into(),
            target: "registro, sem limite (ADR 0023, item 12)".into(),
            pass: produced,
            note: Some(format!(
                "{wall:.0} s de relógio para {duration:.0} s exportados ({:.2}x a duração), \
                 com {encoder}; processador {:.1}x o relógio",
                wall / duration,
                cpu / wall
            )),
        },
    ])
}

pub fn measure(root: &Path) -> Result<Vec<Metric>> {
    let mut metrics = Vec::new();
    // While a part is being written: `AE_S11_ONLY=perfil` or
    // `AE_S11_ONLY=atualizacao` skips the hours of regression. Such a run
    // has no S11-A1, so it never passes as the acceptance of the sprint.
    match std::env::var("AE_S11_ONLY").as_deref() {
        Ok("perfil") => return profile_metrics(root),
        Ok("atualizacao") => return Ok(vec![upgrade_metric(root)]),
        _ => {}
    }
    // `AE_S11_SPRINTS=2,3` measures only those sprints, to check a harness
    // fix; the criteria of the others are then uncovered and S11-A1 fails.
    let only: Option<Vec<u32>> = std::env::var("AE_S11_SPRINTS").ok().map(|list| {
        list.split(',')
            .filter_map(|sprint| sprint.trim().parse().ok())
            .collect()
    });
    for sprint in SPRINTS.filter(|sprint| only.as_ref().is_none_or(|only| only.contains(sprint))) {
        // The ceiling right before each timeline measure (item 7).
        if sprint == 2 || sprint == 8 {
            let id = format!("S11-teto-fps-s{sprint}");
            metrics.push(ceiling(root, &id).unwrap_or_else(|error| Metric {
                id,
                description: "teto de quadros não medido".into(),
                value: f64::NAN,
                unit: "fps".into(),
                target: "diagnóstico, sem limite".into(),
                pass: false,
                note: Some(format!("{error:#}")),
            }));
        }
        eprintln!("regression: Sprint {sprint}");
        match measure_sprint(sprint, root) {
            Ok(found) => metrics.extend(found),
            Err(error) => metrics.push(failed_measure(sprint, &error)),
        }
        // Item "Consequências": the work folder of a measured sprint goes,
        // to keep the disk; caches (`cache`, `sprint06-cache`) stay.
        let work = root.join(format!("target/accept/sprint{sprint:02}"));
        if work.exists() {
            fs::remove_dir_all(&work)
                .with_context(|| format!("cannot remove {}", work.display()))?;
        }
    }
    let summary = regression_metric(root, &metrics)?;
    metrics.push(summary);
    match profile_metrics(root) {
        Ok(found) => metrics.extend(found),
        Err(error) => metrics.push(Metric {
            id: "S11-perfil-ram".into(),
            description: "o perfil de memória e CPU terminou".into(),
            value: f64::NAN,
            unit: "MiB".into(),
            target: "sem erro".into(),
            pass: false,
            note: Some(format!("{error:#}")),
        }),
    }
    metrics.push(upgrade_metric(root));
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
            target: String::new(),
            pass,
            note: None,
        }
    }

    #[test]
    fn the_measured_criteria_are_read_from_the_sprint_plan() {
        let plan = "- **S1-A1 [M]:** todas.\n- **S1-A6:** não.\n  - **S2-A10 [M]:** sim.\n\
                    - **S0-A4 [M] (P1):** fora.\n- **S11-A1:** fora.\n";
        let found: Vec<String> = measured_criteria(plan).into_iter().collect();
        assert_eq!(found, ["S1-A1", "S2-A10"]);
        assert!(belongs("S2-A1-soft", "S2-A1"));
        assert!(belongs("S2-A1", "S2-A1"));
        assert!(!belongs("S2-A10", "S2-A1"));
    }

    #[test]
    fn a_caveat_holds_only_under_its_condition() {
        let mut metrics = vec![
            metric("S5-A2-speech", -1.0, false),
            metric("S5-A2-speech-vs-clean", -0.2, true),
            metric("S2-A7-timeline", 56.0, false),
            metric("S11-teto-fps-s2", 59.0, true),
        ];
        assert!(caveat("S5-A2-speech", &metrics).is_some());
        // The ceiling was fine: a slow timeline is the product's.
        assert!(caveat("S2-A7-timeline", &metrics).is_none());
        metrics[3].value = 55.0;
        assert!(caveat("S2-A7-timeline", &metrics).is_some());
        metrics[1].pass = false;
        assert!(caveat("S5-A2-speech", &metrics).is_none());
        assert!(caveat("S4-A1", &metrics).is_none());
    }
}
