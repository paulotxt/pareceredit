//! Sprint 13 acceptance (rules of docs/adr/0025-decisoes-da-sprint-13.md,
//! items 19 to 24, fixed before measuring):
//!
//! - S13-A5: the v2.0.0 CLI, built from its tag in a worktree under
//!   `target/`, against projects of the new version: a project of the v2.0
//!   opens the same in the new version; the v2.0 reads a project in which
//!   the new version only edited cuts; once a sequence is assembled, the
//!   v2.0 refuses the project with a message and a non-zero exit; after
//!   "Desfazer a sequência" it reads it again, as it was before.
//! - S13-A1: the player of the sequence in the app, over 51 clips that
//!   alternate the proxies of a 30 and a 25 fps video: every passage from
//!   one video to the other, by the probe of the app (item 19), and the
//!   same probe with nothing waiting on the next clip as the control.
//! - S13-A4: the timeline of a sequence of 20 clips of three videos, two
//!   hours and 3000 accepted cuts, by the report of `sequence-fps.spec.ts`,
//!   right after the ceiling of the machine (ADR 0023, item 7).

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{bail, Context, Result};
use serde_json::Value;

use crate::accept::Metric;

const OLD_TAG: &str = "v2.0.0";

/// Builds the CLI of `OLD_TAG` in its own worktree and target folder, both
/// under `target/`, and returns the path of its executable.
pub(crate) fn old_cli(root: &Path) -> Result<PathBuf> {
    let source = root.join("target").join(format!("{OLD_TAG}-src"));
    let tagged = git(root, &["rev-parse", &format!("{OLD_TAG}^{{commit}}")])?;
    if !source.join(".git").exists() {
        let status = Command::new("git")
            .args(["worktree", "add", "--detach"])
            .arg(&source)
            .arg(OLD_TAG)
            .current_dir(root)
            .stdin(Stdio::null())
            .status()
            .context("failed to start git")?;
        if !status.success() {
            bail!("git worktree add {OLD_TAG} failed");
        }
    }
    let head = git(&source, &["rev-parse", "HEAD"])?;
    if head != tagged {
        bail!(
            "{} is at {head}, not at {OLD_TAG} ({tagged})",
            source.display()
        );
    }
    let target = root.join("target").join(format!("{OLD_TAG}-build"));
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let status = Command::new(cargo)
        .args(["build", "--quiet", "-p", "ae-cli"])
        .env("CARGO_TARGET_DIR", &target)
        .current_dir(&source)
        .stdin(Stdio::null())
        .status()
        .context("failed to start cargo")?;
    if !status.success() {
        bail!("the {OLD_TAG} ae-cli build failed");
    }
    Ok(target
        .join("debug")
        .join(format!("ae{}", std::env::consts::EXE_SUFFIX)))
}

fn git(dir: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .context("failed to start git")?;
    if !output.status.success() {
        bail!(
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// What one run of `ae` gave: exit, stdout and stderr.
struct Ran {
    ok: bool,
    out: String,
    err: String,
}

fn ae(exe: &Path, args: &[OsString]) -> Result<Ran> {
    let output = Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .with_context(|| format!("failed to start {}", exe.display()))?;
    Ok(Ran {
        ok: output.status.success(),
        out: String::from_utf8_lossy(&output.stdout).into_owned(),
        err: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
    })
}

fn ok(exe: &Path, args: &[OsString]) -> Result<String> {
    let ran = ae(exe, args)?;
    if !ran.ok {
        bail!(
            "`{} {}` failed: {}",
            exe.display(),
            args.iter()
                .map(|arg| arg.to_string_lossy())
                .collect::<Vec<_>>()
                .join(" "),
            ran.err
        );
    }
    Ok(ran.out)
}

fn lines(text: &str) -> Result<Vec<Value>> {
    text.lines()
        .filter(|line| line.starts_with('{'))
        .map(|line| serde_json::from_str(line).context("a line of `ae` is not JSON"))
        .collect()
}

/// Whether every field `old` has is in `new` with the same value: the new
/// version may add fields, never change or drop one.
fn same_fields(old: &Value, new: &Value) -> bool {
    match (old, new) {
        (Value::Object(old), Value::Object(new)) => old
            .iter()
            .all(|(key, value)| new.get(key).is_some_and(|other| same_fields(value, other))),
        _ => old == new,
    }
}

fn sha256(path: &Path) -> Result<String> {
    use sha2::{Digest, Sha256};
    let bytes = fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    Ok(Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

/// S13-A5. Every step leaves one line in `checks`; the metric passes when
/// all of them pass.
pub(crate) fn compat_metric(root: &Path) -> Result<Metric> {
    let fixture = root.join("tests/fixtures/fala-base.mp4");
    if !fixture.is_file() {
        bail!("tests/fixtures is missing: run `cargo xtask fixtures`");
    }
    let fixture_hash = sha256(&fixture)?;
    let old = old_cli(root)?;
    let new = crate::sprint01::build_cli(root)?;
    let work = root.join("target/accept/s13-compat");
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work)?;
    let media = work.join("fala base.mp4");
    fs::copy(&fixture, &media)?;
    let media_hash = sha256(&media)?;
    let project = work.join("compat.autoedit");
    let cache = work.join("cache");
    let p = || -> OsString { project.clone().into() };
    let args = |list: &[&str]| -> Vec<OsString> {
        let mut all = Vec::with_capacity(list.len() + 1);
        if let Some((first, rest)) = list.split_first() {
            all.push(OsString::from(first));
            all.push(p());
            all.extend(rest.iter().map(OsString::from));
        }
        all
    };
    let mut checks: Vec<(String, bool)> = Vec::new();

    // Control: the two binaries are not the same program.
    let old_knows = ae(&old, &args(&["sequence"]))?;
    checks.push((
        format!(
            "control: the {OLD_TAG} CLI has no `sequence` command ({})",
            if old_knows.ok { "it has" } else { "refused" }
        ),
        !old_knows.ok,
    ));

    let process = |exe: &Path, intensity: &str| -> Result<String> {
        ok(
            exe,
            &[
                "process".into(),
                p(),
                "--cuts".into(),
                intensity.into(),
                "--cache".into(),
                cache.clone().into(),
            ],
        )
    };

    // 1. A project of the v2.0 (imported, cuts processed) opens the same in
    // the new version: the same media fields and the same operations.
    ok(&old, &["import".into(), p(), media.clone().into()])?;
    process(&old, "balanced")?;
    let old_list = lines(&ok(&old, &args(&["list"]))?)?;
    let new_list = lines(&ok(&new, &args(&["list"]))?)?;
    let same_list = old_list.len() == new_list.len()
        && old_list
            .iter()
            .zip(&new_list)
            .all(|(a, b)| same_fields(a, b));
    let ops_by_old = ok(&old, &args(&["operations"]))?;
    let ops_by_new = ok(&new, &args(&["operations"]))?;
    let old_count = lines(&ops_by_old)?.len();
    checks.push((
        format!(
            "{OLD_TAG} project read by the new version: {} media with the same fields, \
             {old_count} operations, same text: {}",
            new_list.len(),
            ops_by_old == ops_by_new
        ),
        same_list && !new_list.is_empty() && old_count > 0 && ops_by_old == ops_by_new,
    ));

    // 2. The new version edits only cuts (another intensity); the v2.0
    // reads them.
    process(&new, "dynamic")?;
    let cuts_new = ok(&new, &args(&["operations"]))?;
    let cuts_old = ae(&old, &args(&["operations"]))?;
    let count = lines(&cuts_new)?.len();
    checks.push((
        format!(
            "cuts edited by the new version read by {OLD_TAG}: {count} operations, \
             changed: {}, same text: {}",
            cuts_new != ops_by_old,
            cuts_old.out == cuts_new
        ),
        cuts_old.ok && cuts_old.out == cuts_new && count > 0 && cuts_new != ops_by_old,
    ));

    // 3. A sequence: the v2.0 refuses the project, with a message.
    ok(&new, &args(&["sequence", "assemble"]))?;
    let clips = lines(&ok(&new, &args(&["sequence"]))?)?.len();
    // Music of the whole sequence too, so that "Desfazer" has to take it
    // away (ADR 0025, item 7). Written with the store of the new version
    // until the music of the sequence has its own command (S13-T07).
    {
        use ae_core::ops::{Anchor, OpId, OpKind, OpState, Operation, Origin, SourceRange};
        use ae_core::time::Micros;
        let mut store = ae_store::ProjectStore::open(&project)?;
        let music = Operation {
            id: OpId(0),
            kind: OpKind::Music,
            anchor: Anchor::Sequence {
                at: Micros::from_secs(1),
            },
            range: SourceRange::new(Micros::from_secs(1), Micros::from_secs(3)),
            params: serde_json::json!({}),
            origin: Origin::Manual,
            state: OpState::Accepted,
            pinned: true,
            confidence: None,
            revision: 0,
        };
        store.apply("accept.music", vec![ae_store::Change::Insert { op: music }])?;
    }
    let refused = ae(&old, &args(&["operations"]))?;
    checks.push((
        format!(
            "{OLD_TAG} with a sequence of {clips} clips: exit {}, message `{}`",
            if refused.ok { "0" } else { "non-zero" },
            refused.err
        ),
        !refused.ok && refused.err.contains("`clip`") && clips == 1,
    ));

    // 4. "Desfazer a sequência": the v2.0 reads it again, as before.
    ok(&new, &args(&["sequence", "clear"]))?;
    let again = ae(&old, &args(&["operations"]))?;
    checks.push((
        format!(
            "{OLD_TAG} after \"Desfazer a sequência\": exit {}, same operations as before: {}",
            if again.ok { "0" } else { "non-zero" },
            again.out == cuts_new
        ),
        again.ok && again.out == cuts_new,
    ));

    // 5. The media is never touched.
    let untouched = sha256(&media)? == media_hash && sha256(&fixture)? == fixture_hash;
    checks.push(("sources unchanged (SHA-256)".into(), untouched));

    let passed = checks.iter().filter(|(_, pass)| *pass).count();
    let note = checks
        .iter()
        .map(|(text, pass)| format!("[{}] {text}", if *pass { "ok" } else { "FAIL" }))
        .collect::<Vec<_>>()
        .join("; ");
    Ok(Metric {
        id: "S13-A5".into(),
        description: format!(
            "compatibility with the {OLD_TAG} CLI built from its tag: open, cuts, \
             refusal of a sequence and reading after it is taken apart"
        ),
        value: passed as f64,
        unit: "checks".into(),
        target: format!("{} of {}", checks.len(), checks.len()),
        pass: passed == checks.len(),
        note: Some(note),
    })
}

/// The measurements of Sprint 13 that exist so far.
/// S13-A4: `sequence-fps.spec.ts`, by its own report.
fn fps_metric(root: &Path, work: &Path) -> Result<Metric> {
    let report = work.join("sequence-timeline-fps.json");
    let log = fs::File::create(root.join("logs/accept-s13-timeline-fps.log"))?;
    let status = crate::util::shim("pnpm")
        .args(["-C", "apps/desktop", "exec", "playwright", "test"])
        .arg("e2e/sequence-fps.spec.ts")
        .env("PARECEREDIT_SEQUENCE_TIMELINE_REPORT", &report)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .status()
        .context("failed to start pnpm")?;
    let text = fs::read_to_string(&report).with_context(|| {
        format!(
            "the browser test wrote no report (exit {status}): see \
             logs/accept-s13-timeline-fps.log"
        )
    })?;
    let report: crate::sprint02::TimelineReport = serde_json::from_str(&text)?;
    let slow_allowed = report.frames.div_ceil(20);
    Ok(Metric {
        id: "S13-A4".into(),
        description: "quadros por segundo da timeline de sequência: 20 clipes de 3 vídeos, \
                      2 h, 3000 cortes aceitos fechados dentro dos clipes"
            .into(),
        value: report.fps,
        unit: "fps".into(),
        target: ">= 58, no máximo 5% dos quadros acima de 25 ms".into(),
        pass: status.success()
            && report.fps >= 58.0
            && report.picture_changed
            && report.slow_frames <= slow_allowed,
        note: Some(format!(
            "{} quadros; 95% em até {:.1} ms, pior {:.1} ms, {} acima de 25 ms; miniaturas de \
             cada vídeo, 3000 emendas, canvas de {} pixels do dispositivo (janela de 1920x1080 \
             a 150%); zoom e rolagem a cada quadro; Edge com IPC simulado",
            report.frames, report.p95_ms, report.worst_ms, report.slow_frames, report.canvas_width
        )),
    })
}

/// Clips of the probe of S13-A1: 51, alternating the two videos, of 10, 15
/// and 20 frames of their own rate, from places 1 to 39 s into each video.
fn probe_clips(rates: [f64; 2]) -> Vec<Value> {
    let lengths = [10.0, 15.0, 20.0];
    (0..51u32)
        .map(|index| {
            let video = index % 2;
            let fps = rates[video as usize];
            let second = 1.0 + (f64::from(index) * 7.3) % 38.0;
            let first = (second * fps).round();
            let last = first + lengths[index as usize % 3];
            serde_json::json!({
                "video": video,
                "startUs": (first / fps * 1e6).round() as u64,
                "endUs": (last / fps * 1e6).round() as u64,
            })
        })
        .collect()
}

/// Frames per second and length in milliseconds of the first video stream.
fn rate_and_length(media: &Path) -> Result<((u32, u32), u64)> {
    let output = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0"])
        .args(["-show_entries", "stream=r_frame_rate:format=duration"])
        .args(["-of", "default=noprint_wrappers=1"])
        .arg(media)
        .output()
        .context("failed to run ffprobe")?;
    let text = String::from_utf8_lossy(&output.stdout);
    let value = |key: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(&format!("{key}=")))
            .map(str::trim)
            .with_context(|| format!("ffprobe gave no {key} for {}", media.display()))
    };
    let (num, den) = value("r_frame_rate")?
        .split_once('/')
        .context("unexpected r_frame_rate")?;
    let seconds: f64 = value("duration")?.parse()?;
    Ok(((num.parse()?, den.parse()?), (seconds * 1000.0) as u64))
}

/// What the rule of item 19 counts in one run of the probe.
#[derive(Debug)]
struct Passages {
    total: usize,
    on_time: usize,
    wrong: usize,
    not_found: usize,
    earliest: f64,
    latest: f64,
}

fn judge_passages(report: &Value) -> Result<Passages> {
    let seams = report
        .get("seams")
        .and_then(Value::as_array)
        .context("the probe reported no passages")?;
    let mut judged = Passages {
        total: seams.len(),
        on_time: 0,
        wrong: 0,
        not_found: 0,
        earliest: f64::MAX,
        latest: f64::MIN,
    };
    for seam in seams {
        let found = seam.get("found").and_then(Value::as_bool) == Some(true);
        if !found {
            judged.not_found += 1;
            judged.wrong += 1;
            continue;
        }
        let delay = seam
            .get("delayFrames")
            .and_then(Value::as_f64)
            .context("a passage without its delay")?;
        let right = seam.get("rightFrame").and_then(Value::as_bool) == Some(true);
        let extra = seam.get("wrongFrames").and_then(Value::as_u64).unwrap_or(0);
        judged.earliest = judged.earliest.min(delay);
        judged.latest = judged.latest.max(delay);
        let wrong = !right || extra > 0;
        judged.wrong += usize::from(wrong);
        judged.on_time += usize::from(!wrong && delay.abs() <= 1.0);
    }
    Ok(judged)
}

/// S13-A1: the probe of the player of the sequence, with the clips waiting
/// (the criterion) and without (the control, recorded only).
fn preview_metrics(root: &Path, work: &Path) -> Result<Vec<Metric>> {
    let source = root.join("tests/fixtures/fala-base.mp4");
    if !source.is_file() {
        bail!(
            "{} is missing: run `cargo xtask fixtures` first",
            source.display()
        );
    }
    // The same fixture at 25 fps, then the proxies the app plays.
    let source25 = work.join("fala-25.mp4");
    let status = Command::new("ffmpeg")
        .args(["-hide_banner", "-v", "error", "-nostdin", "-y", "-i"])
        .arg(&source)
        .args(["-vf", "fps=25", "-c:v", "libx264", "-preset", "veryfast"])
        .args(["-crf", "23", "-pix_fmt", "yuv420p", "-c:a", "copy"])
        .arg(&source25)
        .stdin(Stdio::null())
        .status()
        .context("failed to start ffmpeg")?;
    if !status.success() {
        bail!("ffmpeg could not make the 25 fps copy of the fixture");
    }
    let ae = crate::sprint01::build_cli(root)?;
    let mut videos = Vec::new();
    let mut rates = [0.0; 2];
    for (index, (from, name)) in [(&source, "proxy-30.mp4"), (&source25, "proxy-25.mp4")]
        .into_iter()
        .enumerate()
    {
        let proxy = work.join(name);
        crate::sprint01::run_ae(
            &ae,
            &[OsString::from("proxy"), from.into(), proxy.clone().into()],
        )?;
        let (rate, length) = rate_and_length(&proxy)?;
        rates[index] = f64::from(rate.0) / f64::from(rate.1);
        videos.push(serde_json::json!({
            "path": proxy.to_string_lossy(),
            "frameRate": [rate.0, rate.1],
            "durationMs": length,
        }));
    }
    if (rates[0] - 30.0).abs() > 0.01 || (rates[1] - 25.0).abs() > 0.01 {
        bail!("the proxies play at {rates:?} fps, not 30 and 25");
    }
    let clips = probe_clips(rates);

    crate::sprint00::build_app(root)?;
    let run = |standby: bool| -> Result<(Value, Passages)> {
        let name = if standby { "com-espera" } else { "controle" };
        let config = work.join(format!("sonda-sequencia-{name}.json"));
        fs::write(
            &config,
            serde_json::to_string_pretty(&serde_json::json!({
                "videos": videos,
                "clips": clips,
                "standby": standby,
            }))?,
        )?;
        let data = crate::sprint00::fresh_app_data(&work.join(name))?;
        let report = work.join(format!("sonda-sequencia-{name}-resultado.json"));
        let text = crate::sprint00::run_probe_with(
            root,
            &data,
            &report,
            &[("PARECEREDIT_PROBE_SEQUENCE", config.as_os_str())],
        )?;
        let value: Value = serde_json::from_str(&text)
            .with_context(|| format!("the probe report is not the sequence one: {text:.200}"))?;
        let judged = judge_passages(&value)?;
        Ok((value, judged))
    };
    let (report, judged) = run(true)?;
    let (_, control) = run(false)?;
    let finished = report.get("finished").and_then(Value::as_bool) == Some(true);
    let needed = (judged.total as f64 * 0.95).ceil() as usize;
    Ok(vec![
        Metric {
            id: "S13-A1".into(),
            description: "passagens entre vídeos na prévia da sequência em dia (|atraso| <= 1 \
                          quadro), no quadro certo; 51 clipes que alternam proxies de 30 e 25 \
                          fps, com 10, 15 e 20 quadros"
                .into(),
            value: judged.on_time as f64,
            unit: format!("de {}", judged.total),
            target: format!(">= {needed} e 0 quadros errados"),
            pass: finished && judged.total >= 50 && judged.wrong == 0 && judged.on_time >= needed,
            note: Some(format!(
                "atraso de {:.2} a {:.2} quadro; {} errados ({} sem os quadros da regra); \
                 sonda do app (WebView2, proxies servidos por stream://)",
                judged.earliest, judged.latest, judged.wrong, judged.not_found
            )),
        },
        Metric {
            id: "S13-A1-controle".into(),
            description: "controle: a mesma sonda sem espera (o segundo vídeo só se posiciona \
                          na hora da emenda); registrado, não reprova"
                .into(),
            value: control.on_time as f64,
            unit: format!("de {}", control.total),
            target: "registrado (ADR 0025, item 19)".into(),
            pass: true,
            note: Some(format!(
                "atraso de {:.2} a {:.2} quadro; {} errados; {} que com a espera",
                control.earliest,
                control.latest,
                control.wrong,
                if control.on_time < judged.on_time {
                    "menos passagens em dia"
                } else {
                    "NÃO menos passagens em dia"
                }
            )),
        },
    ])
}

pub fn measure(root: &Path) -> Result<Vec<Metric>> {
    let work = root.join("target/accept/sprint13");
    if work.exists() {
        fs::remove_dir_all(&work)?;
    }
    fs::create_dir_all(&work)?;
    fs::create_dir_all(root.join("logs"))?;
    let mut metrics = vec![compat_metric(root)?];
    metrics.extend(preview_metrics(root, &work)?);
    // The ceiling of the machine right before the timeline (ADR 0023, item 7).
    metrics.push(crate::sprint11::ceiling(root, "S13-teto-fps")?);
    metrics.push(fps_metric(root, &work)?);
    Ok(metrics)
}
