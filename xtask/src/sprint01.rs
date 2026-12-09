//! Acceptance measurements of Sprint 1 (docs/SPRINTS.md), made end to end
//! through the `ae` CLI, the built desktop app and the browser tests.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use serde::Deserialize;
use serde_json::Value;

use crate::accept::Metric;

#[derive(Deserialize)]
struct Manifest {
    files: Vec<Fixture>,
}

#[derive(Deserialize)]
struct Fixture {
    id: String,
    path: String,
    expected: Expected,
    sdr_reference_luma: Option<f64>,
}

/// The answer key written by `cargo xtask fixtures`.
#[derive(Deserialize)]
struct Expected {
    vfr: bool,
    hdr: Option<String>,
    rotation: u64,
    audio_tracks: usize,
    width: u64,
    height: u64,
}

pub fn measure(root: &Path) -> Result<Vec<Metric>> {
    let work = root.join("target/accept/sprint01");
    if work.exists() {
        fs::remove_dir_all(&work)?;
    }
    fs::create_dir_all(&work)?;
    fs::create_dir_all(root.join("logs"))?;

    let fixtures = root.join("tests/fixtures");
    let manifest = fs::read_to_string(fixtures.join("manifest.json"))
        .context("tests/fixtures/manifest.json is missing: run `cargo xtask fixtures`")?;
    let manifest: Manifest = serde_json::from_str(&manifest)?;
    let ae = build_cli(root)?;

    let mut metrics = vec![
        classification(&ae, &fixtures, &work, &manifest)?,
        hdr_luma(&ae, &fixtures, &work, &manifest)?,
        probe_time(&ae, &fixtures, &manifest)?,
        proxy_speed(&ae, root, &work)?,
        export_validation(&ae, &fixtures, &work, &manifest)?,
    ];
    crate::sprint00::build_app(root)?;
    let data = crate::sprint00::fresh_app_data(&work)?;
    let real = crate::sprint00::RealData::snapshot();
    metrics.push(app_flow(&ae, root, &data, &fixtures, &work)?);
    metrics.push(idle_memory(root, &data)?);
    metrics.push(crate::sprint00::data_folder_metric(
        "S1-INV-dados",
        &data,
        &real,
    ));
    metrics.push(long_tasks(root, &work)?);
    Ok(metrics)
}

/// Builds the `ae` CLI and returns the path of its executable.
pub(crate) fn build_cli(root: &Path) -> Result<PathBuf> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let status = Command::new(cargo)
        .args(["build", "--quiet", "-p", "ae-cli"])
        .current_dir(root)
        .stdin(Stdio::null())
        .status()
        .context("failed to start cargo")?;
    if !status.success() {
        bail!("the ae-cli build failed");
    }
    Ok(root
        .join("target/debug")
        .join(format!("ae{}", std::env::consts::EXE_SUFFIX)))
}

/// Runs `ae` and returns what it printed, or its error message.
pub(crate) fn run_ae<S: AsRef<OsStr>>(ae: &Path, args: &[S]) -> Result<String> {
    let output = Command::new(ae)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .context("failed to start ae")?;
    if !output.status.success() {
        bail!("{}", String::from_utf8_lossy(&output.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// What differs between an asset as stored in the project (a line of
/// `ae list`) and the answer key, if anything.
fn differences(asset: &Value, expected: &Expected) -> Vec<String> {
    let found_hdr = asset.pointer("/flags/hdr").and_then(Value::as_str);
    let checks = [
        (
            "vfr",
            asset.pointer("/flags/vfr") == Some(&Value::Bool(expected.vfr)),
        ),
        ("hdr", found_hdr == expected.hdr.as_deref()),
        (
            "rotation",
            asset.pointer("/flags/rotation").and_then(Value::as_u64) == Some(expected.rotation),
        ),
        (
            "audio tracks",
            asset
                .pointer("/probe/audio")
                .and_then(Value::as_array)
                .map(Vec::len)
                == Some(expected.audio_tracks),
        ),
        (
            "multi_audio flag",
            asset.pointer("/flags/multi_audio") == Some(&Value::Bool(expected.audio_tracks > 1)),
        ),
        (
            "width",
            asset.pointer("/probe/video/width").and_then(Value::as_u64) == Some(expected.width),
        ),
        (
            "height",
            asset.pointer("/probe/video/height").and_then(Value::as_u64) == Some(expected.height),
        ),
    ];
    checks
        .iter()
        .filter(|(_, matches)| !matches)
        .map(|(name, _)| (*name).to_owned())
        .collect()
}

/// S1-A1: every fixture is imported into a project; the project is then
/// opened again by another process and what it stored is compared with the
/// answer key.
fn classification(ae: &Path, fixtures: &Path, work: &Path, manifest: &Manifest) -> Result<Metric> {
    let project = work.join("aceite.autoedit");
    let mut wrong = Vec::new();
    for fixture in &manifest.files {
        let args = [
            OsString::from("import"),
            project.clone().into(),
            fixtures.join(&fixture.path).into(),
        ];
        if let Err(error) = run_ae(ae, &args) {
            wrong.push(format!("{}: {error:#}", fixture.id));
        }
    }

    let listed = run_ae(ae, &[OsString::from("list"), project.into()])?;
    let stored: Vec<Value> = listed
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()?;
    let mut right = 0usize;
    for fixture in &manifest.files {
        let path = fixtures.join(&fixture.path);
        let asset = stored
            .iter()
            .find(|asset| asset.pointer("/original_path").and_then(Value::as_str) == path.to_str());
        match asset.map(|asset| differences(asset, &fixture.expected)) {
            Some(different) if different.is_empty() => right += 1,
            Some(different) => wrong.push(format!("{}: {}", fixture.id, different.join(", "))),
            None => wrong.push(format!("{}: not in the project", fixture.id)),
        }
    }
    let total = manifest.files.len();
    Ok(Metric {
        id: "S1-A1".into(),
        description: "fixtures imported and stored in the project as in the answer key".into(),
        value: right as f64,
        unit: format!("of {total}"),
        target: format!("= {total}"),
        pass: right == total && total > 0 && stored.len() == total && wrong.is_empty(),
        note: Some(if wrong.is_empty() {
            format!(
                "vfr, hdr, rotation, audio tracks and coded size read back from the project \
                 file; {} assets stored",
                stored.len()
            )
        } else {
            wrong.join("; ")
        }),
    })
}

/// S1-A2: the proxy of the HDR fixture is as bright as the SDR picture the
/// fixture was converted from.
fn hdr_luma(ae: &Path, fixtures: &Path, work: &Path, manifest: &Manifest) -> Result<Metric> {
    let (fixture, reference) = manifest
        .files
        .iter()
        .find_map(|fixture| Some((fixture, fixture.sdr_reference_luma?)))
        .context("the manifest has no HDR fixture with an SDR reference")?;
    let proxy = work.join("hdr-proxy.mp4");
    let args = [
        OsString::from("proxy"),
        fixtures.join(&fixture.path).into(),
        proxy.clone().into(),
    ];
    run_ae(ae, &args)?;
    let luma = crate::util::mean_luma(&[OsString::from("-i"), proxy.into()])?;
    let difference = (luma - reference) / reference * 100.0;
    Ok(Metric {
        id: "S1-A2".into(),
        description: "mean luma of the HDR proxy against the SDR reference".into(),
        value: difference,
        unit: "%".into(),
        target: "within +-10".into(),
        pass: difference.abs() <= 10.0,
        note: Some(format!(
            "proxy {luma:.1}, reference {reference:.1} (8-bit luma, fixture {})",
            fixture.id
        )),
    })
}

/// S1-A3, first half: starting the CLI and probing one file.
fn probe_time(ae: &Path, fixtures: &Path, manifest: &Manifest) -> Result<Metric> {
    let mut slowest = (0.0f64, "");
    for fixture in &manifest.files {
        let started = Instant::now();
        run_ae(
            ae,
            &[OsString::from("probe"), fixtures.join(&fixture.path).into()],
        )?;
        let seconds = started.elapsed().as_secs_f64();
        if seconds > slowest.0 {
            slowest = (seconds, &fixture.id);
        }
    }
    Ok(Metric {
        id: "S1-A3-sondagem".into(),
        description: "slowest open and probe of one fixture, process start included".into(),
        value: slowest.0,
        unit: "s".into(),
        target: "< 2".into(),
        pass: slowest.0 < 2.0,
        note: Some(format!(
            "slowest: {}; {} files",
            slowest.1,
            manifest.files.len()
        )),
    })
}

const LONG_SOURCE_SECONDS: f64 = 600.0;

/// Ten minutes of 1080p30 with sound. Kept between runs: it takes minutes to make.
pub(crate) fn long_source(root: &Path) -> Result<PathBuf> {
    let dir = root.join("target/accept/cache");
    let source = dir.join("dez-minutos-1080p.mp4");
    if source.exists() {
        return Ok(source);
    }
    fs::create_dir_all(&dir)?;
    let part = dir.join("dez-minutos-1080p.part.mp4");
    let status = Command::new("ffmpeg")
        .args(["-hide_banner", "-v", "error", "-nostdin", "-y"])
        .args(["-f", "lavfi", "-i", "testsrc2=size=1920x1080:rate=30"])
        .args(["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"])
        .args(["-t", "600", "-c:v", "libx264", "-preset", "ultrafast"])
        .args(["-crf", "23", "-pix_fmt", "yuv420p", "-g", "60"])
        .args(["-c:a", "aac", "-b:a", "128k"])
        .arg(&part)
        .status()
        .context("failed to start ffmpeg")?;
    if !status.success() {
        bail!("could not generate the 10 minute source");
    }
    fs::rename(&part, &source)?;
    Ok(source)
}

/// S1-A3, second half: the proxy of a 10 minute 1080p file against the goal
/// of section 12 of the specification.
fn proxy_speed(ae: &Path, root: &Path, work: &Path) -> Result<Metric> {
    let source = long_source(root)?;
    let encoders: Vec<String> = serde_json::from_str(run_ae(ae, &["encoders"])?.trim())?;
    let hardware = encoders
        .first()
        .is_some_and(|name| ["h264_nvenc", "h264_qsv", "h264_amf"].contains(&name.as_str()));
    let limit = if hardware { 0.5 } else { 1.5 };

    let proxy = work.join("dez-minutos-proxy.mp4");
    let started = Instant::now();
    run_ae(
        ae,
        &[OsString::from("proxy"), source.into(), proxy.clone().into()],
    )?;
    let seconds = started.elapsed().as_secs_f64();
    let ratio = seconds / LONG_SOURCE_SECONDS;
    let size = fs::metadata(&proxy)?.len();
    Ok(Metric {
        id: "S1-A3-proxy".into(),
        description: "time to make the proxy of 10 min of 1080p30, as a fraction of its duration"
            .into(),
        value: ratio,
        unit: "x".into(),
        target: format!("<= {limit}"),
        pass: ratio <= limit,
        note: Some(format!(
            "{seconds:.0} s with {} ({}), encoder detection included; proxy of {:.0} MB; \
             synthetic source (testsrc2)",
            encoders.first().map_or("no encoder", String::as_str),
            if hardware {
                "hardware"
            } else {
                "no hardware encoder"
            },
            size as f64 / 1_048_576.0
        )),
    })
}

/// S1-A4: every fixture is exported without edits. `ae export` only succeeds
/// when the file passed the validation (streams, duration within one frame,
/// five decoded points) and was put in place.
fn export_validation(
    ae: &Path,
    fixtures: &Path,
    work: &Path,
    manifest: &Manifest,
) -> Result<Metric> {
    let mut failed = Vec::new();
    let mut validated = 0usize;
    for fixture in &manifest.files {
        let output = work.join(format!("export-{}.mp4", fixture.id));
        let args = [
            OsString::from("export"),
            fixtures.join(&fixture.path).into(),
            output.clone().into(),
        ];
        match run_ae(ae, &args) {
            Ok(_) if output.is_file() => validated += 1,
            Ok(_) => failed.push(format!("{}: no file was written", fixture.id)),
            Err(error) => failed.push(format!("{}: {error:#}", fixture.id)),
        }
    }
    let total = manifest.files.len();
    Ok(Metric {
        id: "S1-A4".into(),
        description: "fixtures exported without edits that passed the validation".into(),
        value: validated as f64,
        unit: format!("of {total}"),
        target: format!("= {total}"),
        pass: validated == total && total > 0,
        note: Some(if failed.is_empty() {
            "streams, duration within 1 frame and 5 decoded points".into()
        } else {
            failed.join("; ")
        }),
    })
}

#[derive(Deserialize)]
pub(crate) struct FlowStep {
    pub(crate) name: String,
    pub(crate) ok: bool,
    pub(crate) detail: String,
}

/// Steps of the flow probe of the app (`flowProbe.ts`) that belong to this
/// sprint; later sprints append their own.
const FLOW_STEPS: [&str; 9] = [
    "create project",
    "import",
    "proxy and thumbnails",
    "play through stream://",
    "refuse to export over the source",
    "export",
    "export diagnostics",
    "close and reopen",
    "second project reuses the cache",
];

/// The backbone of the sprint in the real app: the window is opened and the
/// webview creates a project, imports the fixture of the folder with accents,
/// waits for the proxy, plays it through `stream://`, exports, and reopens
/// the project, all through the commands the interface uses. What the app
/// left on disk is then checked from the outside.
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
    let steps: Vec<FlowStep> = steps
        .into_iter()
        .filter(|step| FLOW_STEPS.contains(&step.name.as_str()))
        .collect();
    let mut problems: Vec<String> = steps
        .iter()
        .filter(|step| !step.ok)
        .map(|step| format!("{}: {}", step.name, step.detail))
        .collect();
    let done = steps.iter().filter(|step| step.ok).count();

    // From the outside: the exported file, the project files, the cache and the report.
    let exported = dir.join("exportado.mp4");
    match run_ae(ae, &[OsString::from("probe"), exported.into()]) {
        Ok(line) => {
            let probed: Value = serde_json::from_str(line.trim())?;
            let codec = probed.pointer("/info/video/codec").and_then(Value::as_str);
            let audio = probed
                .pointer("/info/audio")
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            // The source: 44.34 s in all, 44.33 s of picture.
            let close = |pointer: &str, expected: i64| {
                probed
                    .pointer(pointer)
                    .and_then(Value::as_i64)
                    .is_some_and(|us| (us - expected).abs() < 50_000)
            };
            if codec != Some("h264")
                || audio != 1
                || !close("/info/duration", 44_340_958)
                || !close("/info/video/duration", 44_333_333)
            {
                problems.push(format!(
                    "exported file: codec {codec:?}, {audio} audio tracks, durations {:?} and {:?}",
                    probed.pointer("/info/duration"),
                    probed.pointer("/info/video/duration")
                ));
            }
        }
        Err(error) => problems.push(format!("exported file: {error:#}")),
    }
    // The first project had its proxy generated; the second found it in the cache.
    for name in ["projeto da sonda.autoedit", "segundo projeto.autoedit"] {
        match run_ae(ae, &[OsString::from("list"), dir.join(name).into()]) {
            Ok(listed) => {
                let assets: Vec<Value> = listed
                    .lines()
                    .map(serde_json::from_str)
                    .collect::<Result<_, _>>()?;
                let with_proxy = assets
                    .iter()
                    .filter(|asset| {
                        asset
                            .pointer("/proxy/cache_key")
                            .is_some_and(Value::is_string)
                    })
                    .count();
                if assets.len() != 1 || with_proxy != 1 {
                    problems.push(format!(
                        "{name}: {} assets, {with_proxy} with a proxy",
                        assets.len()
                    ));
                }
            }
            Err(error) => problems.push(format!("{name}: {error:#}")),
        }
    }
    // The data folder started empty, so the one proxy in it was made by this run.
    let proxies = crate::sprint00::count_files(&data.join("Local/ParecerEdit/cache/proxy"));
    if proxies != 1 {
        problems.push(format!("{proxies} proxies in the cache, expected 1"));
    }
    let diagnostics = fs::metadata(dir.join("diagnóstico.txt")).map_or(0, |data| data.len());
    if diagnostics == 0 {
        problems.push("the diagnostics report is missing or empty".into());
    }

    Ok(Metric {
        id: "S1-app-fluxo".into(),
        description: "steps of create, import, proxy, play, export and reopen done by the \
                      built app"
            .into(),
        value: done as f64,
        unit: format!("of {}", FLOW_STEPS.len()),
        target: format!("= {}", FLOW_STEPS.len()),
        pass: done == FLOW_STEPS.len() && problems.is_empty(),
        note: Some(if problems.is_empty() {
            steps
                .iter()
                .map(|step| format!("{}: {}", step.name, step.detail))
                .collect::<Vec<_>>()
                .join("; ")
        } else {
            problems.join("; ")
        }),
    })
}

const IDLE_WAIT: Duration = Duration::from_secs(20);
const IDLE_LIMIT_MB: f64 = 300.0;

/// S1-A5, first half: private working set of the app and of the WebView2
/// processes it started, with the window open and nothing to do.
fn idle_memory(root: &Path, data: &Path) -> Result<Metric> {
    let mut app = crate::sprint00::app_command(root, data)?
        .spawn()
        .context("failed to start the app")?;
    thread::sleep(IDLE_WAIT);
    let still_running = app.try_wait()?.is_none();
    let script = format!(
        "$all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId; \
         $ids = @({pid}); \
         do {{ $before = $ids.Count; \
              $ids += @($all | Where-Object {{ ($ids -contains $_.ParentProcessId) -and \
                  ($ids -notcontains $_.ProcessId) }} | ForEach-Object {{ $_.ProcessId }}) \
         }} while ($ids.Count -ne $before); \
         $sum = (Get-CimInstance Win32_PerfRawData_PerfProc_Process | \
                 Where-Object {{ $ids -contains $_.IDProcess }} | \
                 Measure-Object WorkingSetPrivate -Sum).Sum; \
         Write-Output \"$sum $($ids.Count)\"",
        pid = app.id()
    );
    let measured = crate::util::powershell(&script);
    let _ = app.kill();
    let _ = app.wait();
    if !still_running {
        bail!("the app closed by itself before the memory was measured");
    }

    let measured = measured?;
    let mut parts = measured.split_whitespace();
    let bytes: f64 = parts
        .next()
        .and_then(|text| text.parse().ok())
        .with_context(|| format!("could not read the memory of the app: `{measured}`"))?;
    let processes = parts.next().unwrap_or("?");
    let megabytes = bytes / 1_048_576.0;
    Ok(Metric {
        id: "S1-A5-ram".into(),
        description: "private working set of the idle app, WebView2 processes included".into(),
        value: megabytes,
        unit: "MB".into(),
        target: format!("< {IDLE_LIMIT_MB}"),
        pass: megabytes > 0.0 && megabytes < IDLE_LIMIT_MB,
        note: Some(format!(
            "{processes} processes, {} s after start, debug build, no project open",
            IDLE_WAIT.as_secs()
        )),
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LongTaskReport {
    events: u32,
    seconds: f64,
    long_tasks: Vec<f64>,
    /// Longest task seen while the test blocked the thread for 120 ms on purpose.
    control_ms: f64,
}

/// S1-A5, second half: long tasks on the main thread while the interface
/// follows a proxy being generated. Measured by Playwright in Edge (the engine
/// of WebView2) on the web build, with the Rust side simulated.
fn long_tasks(root: &Path, work: &Path) -> Result<Metric> {
    let report = work.join("long-tasks.json");
    let log = fs::File::create(root.join("logs/accept-playwright.log"))?;
    let status = crate::util::shim("pnpm")
        .args(["-C", "apps/desktop", "exec", "playwright", "test"])
        .arg("e2e/proxy-progress.spec.ts")
        .env("PARECEREDIT_LONGTASK_REPORT", &report)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .status()
        .context("failed to start pnpm")?;
    let text = fs::read_to_string(&report).with_context(|| {
        format!("the browser test wrote no report (exit {status}): see logs/accept-playwright.log")
    })?;
    let report: LongTaskReport = serde_json::from_str(&text)?;
    let worst = report.long_tasks.iter().copied().fold(0.0, f64::max);
    Ok(Metric {
        id: "S1-A5-longtasks".into(),
        description: "longest main-thread task while a proxy reports progress".into(),
        value: worst,
        unit: "ms".into(),
        target: "<= 50 (no long task)".into(),
        pass: status.success()
            && report.long_tasks.is_empty()
            && report.events > 0
            && report.control_ms >= 100.0,
        note: Some(format!(
            "{} progress events in {:.1} s ({:.0} per second), {} long tasks; control block of 120 ms seen as {:.0} ms; Edge with simulated IPC",
            report.events,
            report.seconds,
            f64::from(report.events) / report.seconds,
            report.long_tasks.len(),
            report.control_ms
        )),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{differences, Expected};

    fn expected() -> Expected {
        Expected {
            vfr: false,
            hdr: Some("hlg".into()),
            rotation: 270,
            audio_tracks: 2,
            width: 1280,
            height: 720,
        }
    }

    #[test]
    fn an_asset_like_the_answer_key_has_no_differences() {
        let asset = json!({
            "flags": { "vfr": false, "hdr": "hlg", "rotation": 270, "multi_audio": true },
            "probe": { "audio": [{}, {}], "video": { "width": 1280, "height": 720 } },
        });
        assert!(differences(&asset, &expected()).is_empty());
    }

    #[test]
    fn every_wrong_field_is_named() {
        let asset = json!({
            "flags": { "vfr": true, "hdr": null, "rotation": 0, "multi_audio": false },
            "probe": { "audio": [{}], "video": { "width": 720, "height": 1280 } },
        });
        assert_eq!(
            differences(&asset, &expected()),
            [
                "vfr",
                "hdr",
                "rotation",
                "audio tracks",
                "multi_audio flag",
                "width",
                "height"
            ]
        );
    }
}
