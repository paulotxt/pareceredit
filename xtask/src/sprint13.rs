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
//! - S13-A2: the export of a sequence of three fixtures (16:9 in a folder
//!   with accents, 9:16 by rotation, 25 fps), each clip with an accepted
//!   cut inside, by the CLI: its length, the frame on each side of each
//!   seam against the sources, its loudness and the sources untouched
//!   (item 20).
//! - S13-A3: the `METRIC s13a3` lines of `ae-interop --test roundtrip`:
//!   a sequence of three sources in the three formats, read back by the
//!   independent parser of S10-A1, at three rates, with its controls; the
//!   same run keeps S10-A1 passing; and the real-file test of
//!   `ae-batch --test sequence` (item 21).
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
    compat(root, false, false)
}

/// S16-A7 (ADR 0030, item 19): the same steps, the sequence split in two
/// clips with a dissolve between them before the v2.0 is asked to read it.
pub(crate) fn compat_with_transition(root: &Path) -> Result<Metric> {
    compat(root, true, false)
}

/// S17-A5 (ADR 0031, item 25): the check of S16-A7 with a picture and a
/// text of the sequence beside the music of the sequence.
pub(crate) fn compat_with_overlays(root: &Path) -> Result<Metric> {
    compat(root, true, true)
}

fn compat(root: &Path, transition: bool, overlays: bool) -> Result<Metric> {
    let fixture = root.join("tests/fixtures/fala-base.mp4");
    if !fixture.is_file() {
        bail!("tests/fixtures is missing: run `cargo xtask fixtures`");
    }
    let fixture_hash = sha256(&fixture)?;
    let old = old_cli(root)?;
    let new = crate::sprint01::build_cli(root)?;
    let work = root.join(if overlays {
        "target/accept/s17-compat"
    } else if transition {
        "target/accept/s16-compat"
    } else {
        "target/accept/s13-compat"
    });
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

    // 2b. The tracks of a video, written by the new version (ADR 0029,
    // item 15): a piece of music and an overlay on the video that goes in
    // the clip. The v2.0 reads them, the same text.
    let lavfi = |source: &str, extra: &[&str], output: &Path| -> Result<()> {
        let status = Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", source])
            .args(extra)
            .arg(output)
            .status()
            .context("failed to run ffmpeg")?;
        if !status.success() {
            bail!("ffmpeg could not write {}", output.display());
        }
        Ok(())
    };
    let video_song = work.join("trilha do vídeo.wav");
    lavfi(
        "sine=frequency=330:sample_rate=48000:duration=2",
        &[],
        &video_song,
    )?;
    let picture = work.join("logo.png");
    lavfi("color=c=red:size=64x64", &["-frames:v", "1"], &picture)?;
    {
        let mut store = ae_store::ProjectStore::open(&project)?;
        let asset = store
            .assets()?
            .into_iter()
            .next()
            .context("the project has no media")?;
        let song = ae_tracks::probe_file(Path::new("ffprobe"), &video_song)?.file;
        ae_tracks::music::add_music(&mut store, &asset, song, None, 2_000_000)?;
        let logo = ae_tracks::probe_file(Path::new("ffprobe"), &picture)?.file;
        ae_tracks::overlay::add_overlay(&mut store, &asset, logo, 1_000_000)?;
    }
    let tracks_new = ok(&new, &args(&["operations"]))?;
    let tracks_old = ae(&old, &args(&["operations"]))?;
    let tracks_count = lines(&tracks_new)?.len();
    checks.push((
        format!(
            "music and overlay of a video written by the new version read by {OLD_TAG}: \
             {tracks_count} operations, same text: {}",
            tracks_old.out == tracks_new
        ),
        tracks_old.ok && tracks_old.out == tracks_new && tracks_count == count + 2,
    ));

    // 3. A sequence: the v2.0 refuses the project, with a message.
    ok(&new, &args(&["sequence", "assemble"]))?;
    let mut entries = 0;
    if transition {
        // The clip split at 2 s, and a dissolve of 0.5 s into the second half.
        let listed = lines(&ok(&new, &args(&["sequence"]))?)?;
        let first = listed
            .first()
            .and_then(|line| line.get("clip"))
            .and_then(Value::as_i64)
            .context("the sequence has no clip")?
            .to_string();
        ok(&new, &args(&["sequence", "split", &first, "2000"]))?;
        let listed = lines(&ok(&new, &args(&["sequence"]))?)?;
        let second = listed
            .get(1)
            .and_then(|line| line.get("clip"))
            .and_then(Value::as_i64)
            .context("the split left one clip")?
            .to_string();
        ok(
            &new,
            &args(&["sequence", "transition", &second, "dissolve", "500"]),
        )?;
        entries = lines(&ok(&new, &args(&["sequence"]))?)?
            .iter()
            .filter(|line| line.get("entry").is_some())
            .count();
    }
    let clips = lines(&ok(&new, &args(&["sequence"]))?)?.len();
    // Music of the whole sequence too, so that "Desfazer" has to take it
    // away (ADR 0025, item 7), added by the command of the sequence.
    let song = work.join("trilha da sequência.wav");
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("sine=frequency=440:sample_rate=48000:duration=2")
        .arg(&song)
        .status()
        .context("failed to run ffmpeg")?;
    if !status.success() {
        bail!("ffmpeg could not write {}", song.display());
    }
    let song_arg = song.to_string_lossy().into_owned();
    ok(
        &new,
        &args(&["sequence", "music", "add", &song_arg, "1000"]),
    )?;
    // Its fades and the adjustment of a region of its ducking (ADR 0029,
    // item 15), both stored on the sequence.
    {
        use ae_tracks::{ducking, music, Track};
        let mut store = ae_store::ProjectStore::open(&project)?;
        let piece = music::clips(&ae_tracks::sequence_operations(&store)?)?
            .first()
            .map(|clip| clip.op)
            .context("the sequence has no music")?;
        music::set_music_fades(&mut store, Track::Sequence, piece, 300, 500)?;
        let asset = store
            .assets()?
            .into_iter()
            .next()
            .context("the project has no media")?;
        ducking::adjust_sequence_region(
            &mut store,
            &asset,
            1_000_000,
            Some(ducking::RegionChoice::Depth { depth_db: 20.0 }),
        )?;
    }
    // A picture and a text over the sequence (ADR 0031, item 25), stored on
    // it after its first clip in the order of reading (`start_us`, `id`).
    let mut laid = 0;
    if overlays {
        use ae_tracks::sequence_overlay;
        let sequence_picture = work.join("selo da sequência.png");
        lavfi(
            "color=c=blue:size=64x64",
            &["-frames:v", "1"],
            &sequence_picture,
        )?;
        let mut store = ae_store::ProjectStore::open(&project)?;
        let end = ae_sequence::Sequence::read(&store)?.map.duration().0;
        let file = ae_tracks::probe_file(Path::new("ffprobe"), &sequence_picture)?.file;
        sequence_overlay::add_sequence_image(&mut store, file, 500_000, end)?;
        sequence_overlay::add_sequence_text(&mut store, "Sequência ação", 1_000_000, end)?;
        laid = sequence_overlay::sequence_overlays(&ae_tracks::sequence_operations(&store)?)?.len();
    }
    let refused = ae(&old, &args(&["operations"]))?;
    let (want_clips, want_entries) = if transition { (2, 1) } else { (1, 0) };
    checks.push((
        format!(
            "{OLD_TAG} with a sequence of {clips} clips, {entries} transitions and {laid} \
             overlays: exit {}, message `{}`",
            if refused.ok { "0" } else { "non-zero" },
            refused.err
        ),
        !refused.ok
            && refused.err.contains("`clip`")
            && clips == want_clips
            && entries == want_entries
            && laid == if overlays { 2 } else { 0 },
    ));

    // 4. "Desfazer a sequência": the v2.0 reads it again, as before, the
    // tracks of the video kept and those of the sequence gone.
    ok(&new, &args(&["sequence", "clear"]))?;
    let again = ae(&old, &args(&["operations"]))?;
    checks.push((
        format!(
            "{OLD_TAG} after \"Desfazer a sequência\": exit {}, same operations as before: {}",
            if again.ok { "0" } else { "non-zero" },
            again.out == tracks_new
        ),
        again.ok && again.out == tracks_new,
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
        id: if overlays {
            "S17-A5"
        } else if transition {
            "S16-A7"
        } else {
            "S13-A5"
        }
        .into(),
        description: format!(
            "compatibility with the {OLD_TAG} CLI built from its tag: open, cuts, \
             refusal of a sequence{} and reading after it is taken apart",
            if overlays {
                " with a transition and a picture and a text over it"
            } else if transition {
                " with a transition"
            } else {
                ""
            }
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
pub(crate) fn fps_metric(root: &Path, work: &Path) -> Result<Metric> {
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
pub(crate) struct Passages {
    pub total: usize,
    pub on_time: usize,
    pub wrong: usize,
    pub not_found: usize,
    pub earliest: f64,
    pub latest: f64,
}

pub(crate) fn judge_passages(report: &Value) -> Result<Passages> {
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

/// Width and height of the frames compared at the seams (item 20).
const SEAM_SIZE: (usize, usize) = (160, 90);

/// Runs ffmpeg and returns its raw output on stdout.
fn ffmpeg_raw(args: &[OsString]) -> Result<Vec<u8>> {
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-v", "error", "-nostdin"])
        .args(args)
        .stdin(Stdio::null())
        .output()
        .context("failed to start ffmpeg")?;
    if !output.status.success() {
        bail!("ffmpeg: {}", String::from_utf8_lossy(&output.stderr).trim());
    }
    Ok(output.stdout)
}

/// Frames `first..=last` of `media` at `fps`, upright, brought to the
/// format `(width, height)` with bars, then to [`SEAM_SIZE`] in grey.
fn grey_frames(
    media: &Path,
    fps: &str,
    (width, height): (u32, u32),
    first: i64,
    last: i64,
) -> Result<Vec<Vec<u8>>> {
    let (small_w, small_h) = SEAM_SIZE;
    let filter = format!(
        "fps={fps},select='between(n\\,{first}\\,{last})',\
         scale={width}:{height}:force_original_aspect_ratio=decrease,\
         pad={width}:{height}:(ow-iw)/2:(oh-ih)/2,scale={small_w}:{small_h},format=gray"
    );
    let mut args: Vec<OsString> = vec!["-i".into(), media.into()];
    args.extend(
        [
            "-vf",
            &filter,
            "-fps_mode",
            "passthrough",
            "-an",
            "-f",
            "rawvideo",
            "-",
        ]
        .map(OsString::from),
    );
    let bytes = ffmpeg_raw(&args)?;
    let size = small_w * small_h;
    let frames: Vec<Vec<u8>> = bytes.chunks_exact(size).map(<[u8]>::to_vec).collect();
    if frames.len() as i64 != last - first + 1 {
        bail!(
            "{} gave {} frames from {first} to {last}",
            media.display(),
            frames.len()
        );
    }
    Ok(frames)
}

/// Mean absolute difference of two grey frames.
fn mad(a: &[u8], b: &[u8]) -> f64 {
    let sum: u64 = a
        .iter()
        .zip(b)
        .map(|(x, y)| u64::from(x.abs_diff(*y)))
        .sum();
    sum as f64 / a.len().max(1) as f64
}

/// One side of a seam: the exported frame against the source frames from
/// expected - 2 to expected + 2.
#[derive(Debug)]
struct SeamSide {
    label: String,
    /// Difference to each candidate, expected - 2 first.
    differences: Vec<f64>,
}

impl SeamSide {
    /// The candidate `index` (2 is the expected one) is the most similar.
    /// Only an exact tie counts with it: a frame repeated by the change of
    /// rate (25 to 30) is the same picture, decoded the same.
    fn picks(&self, index: usize) -> bool {
        let best = self.differences.iter().copied().fold(f64::MAX, f64::min);
        self.differences
            .get(index)
            .is_some_and(|&mad| mad <= best + 1e-9)
    }
}

/// S13-A2: the export of a sequence of three fixtures by the CLI.
fn export_metric(root: &Path, work: &Path) -> Result<Metric> {
    use ae_core::ops::{OpKind, OpState, SourceRange};
    use ae_core::time::{FrameRate, Micros};
    use ae_core::timemap::TimeMap;

    let fixtures = root.join("tests/fixtures");
    let sources = [
        fixtures.join("ação e vídeos/fala base.mp4"),
        fixtures.join("fala-rot90.mp4"),
        fixtures.join("fala-25.mp4"),
    ];
    for source in &sources {
        if !source.is_file() {
            bail!(
                "{} is missing: run `cargo xtask fixtures`",
                source.display()
            );
        }
    }
    let hashes_before: Vec<String> = sources.iter().map(|s| sha256(s)).collect::<Result<_>>()?;
    let ae = crate::sprint01::build_cli(root)?;
    let dir = work.join("exportação da sequência");
    fs::create_dir_all(&dir)?;
    let project = dir.join("projeto.aeproj");
    let cache = dir.join("cache");
    let run = |args: &[&dyn AsRef<std::ffi::OsStr>]| -> Result<String> {
        let args: Vec<OsString> = args.iter().map(|arg| arg.as_ref().to_os_string()).collect();
        crate::sprint01::run_ae(&ae, &args)
    };
    for source in &sources {
        run(&[&"import", &project, source])?;
    }
    run(&[
        &"process",
        &project,
        &"--cuts",
        &"balanced",
        &"--cache",
        &cache,
    ])?;
    run(&[&"sequence", &project, &"assemble"])?;
    // Each clip a window of its video with a cut inside (the fixtures share
    // their sound, so their cuts are at the same places).
    let windows = [(5_000, 15_000), (20_000, 26_000), (33_000, 40_000)];
    let clips = lines(&run(&[&"sequence", &project])?)?;
    if clips.len() != 3 {
        bail!("the sequence has {} clips, not 3", clips.len());
    }
    for (clip, (start, end)) in clips.iter().zip(windows) {
        let id = clip["clip"].as_i64().context("a clip without id")?;
        run(&[
            &"sequence",
            &project,
            &"trim",
            &id.to_string(),
            &start.to_string(),
            &end.to_string(),
        ])?;
    }
    let output = dir.join("sequência exportada.mp4");
    let exported = run(&[
        &"sequence",
        &project,
        &"export",
        &output,
        &"--cache",
        &cache,
    ])?;
    let report: Value = exported
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str(line).ok())
        .context("the export printed no report")?;
    let size = (
        report["width"].as_u64().context("no width")? as u32,
        report["height"].as_u64().context("no height")? as u32,
    );

    // The answer key: the frames each clip keeps at the rate of the
    // sequence (that of the first clip, 30), from the project itself.
    let rate = FrameRate::new(30, 1)?;
    let store = ae_store::ProjectStore::open(&project)?;
    let assets = store.assets()?;
    let clips = lines(&run(&[&"sequence", &project])?)?;
    let mut kept = Vec::new();
    let mut cut_inside = true;
    for clip in &clips {
        let media = clip["media"].as_i64().context("a clip without media")?;
        let asset = assets
            .iter()
            .find(|asset| asset.id.0 == media)
            .context("a clip of a missing media")?;
        let (entry, exit) = (
            Micros(clip["start_us"].as_i64().context("no entry")?),
            Micros(clip["end_us"].as_i64().context("no exit")?),
        );
        let duration = asset.probe.duration;
        let mut cuts: Vec<SourceRange> = store
            .operations(Some(asset.id))?
            .iter()
            .filter(|op| op.kind == OpKind::Cut && op.state == OpState::Accepted)
            .map(|op| op.range)
            .collect();
        cut_inside &= cuts.iter().any(|cut| cut.start > entry && cut.end < exit);
        cuts.push(SourceRange::new(Micros::ZERO, entry));
        cuts.push(SourceRange::new(exit, duration));
        let spans = TimeMap::from_cuts(duration, &cuts).kept_frames(rate);
        let (first, last) = match (spans.first(), spans.last()) {
            (Some(first), Some(last)) => (first.start, last.end - 1),
            _ => bail!("clip {} keeps nothing", clip["clip"]),
        };
        let frames: i64 = spans.iter().map(|span| span.end - span.start).sum();
        kept.push((media, first, last, frames));
    }
    let expected_frames: i64 = kept.iter().map(|clip| clip.3).sum();
    let counted = Command::new("ffprobe")
        .args(["-v", "error", "-count_frames", "-select_streams", "v:0"])
        .args(["-show_entries", "stream=nb_read_frames", "-of", "csv=p=0"])
        .arg(&output)
        .output()
        .context("failed to run ffprobe")?;
    let frames: i64 = String::from_utf8_lossy(&counted.stdout).trim().parse()?;

    // Each side of each seam.
    let source_of = |media: i64| -> Result<&PathBuf> {
        let index = usize::try_from(media - 1)?;
        sources.get(index).context("a media outside the three")
    };
    let mut sides = Vec::new();
    let mut at = 0i64;
    for pair in kept.windows(2) {
        let (before, after) = (pair[0], pair[1]);
        // The seam: the frames of every clip up to this one.
        at += before.3;
        let seam = at;
        for (label, media, source_frame, exported_frame) in [
            ("antes", before.0, before.2, seam - 1),
            ("depois", after.0, after.1, seam),
        ] {
            let exported = grey_frames(&output, "30", size, exported_frame, exported_frame)?;
            let candidates = grey_frames(
                source_of(media)?,
                "30",
                size,
                source_frame - 2,
                source_frame + 2,
            )?;
            sides.push(SeamSide {
                label: format!("emenda em {seam}, {label}"),
                differences: candidates.iter().map(|c| mad(&exported[0], c)).collect(),
            });
        }
    }
    let right = sides.iter().all(|side| side.picks(2));
    // The control, per side: the frame one before and the frame one after
    // the expected one must each lose on every side of every seam.
    let control_passes = sides.iter().any(|side| side.picks(1) || side.picks(3));

    let loudness = Command::new("ffmpeg")
        .args(["-hide_banner", "-nostats", "-nostdin", "-i"])
        .arg(&output)
        .args(["-af", "ebur128=peak=true", "-f", "null", "-"])
        .output()
        .context("failed to run ffmpeg")?;
    let text = String::from_utf8_lossy(&loudness.stderr);
    let integrated: f64 = text
        .lines()
        .rev()
        .find_map(|line| line.trim().strip_prefix("I:"))
        .and_then(|rest| rest.trim().trim_end_matches("LUFS").trim().parse().ok())
        .context("ebur128 gave no integrated loudness")?;
    let hashes_after: Vec<String> = sources.iter().map(|s| sha256(s)).collect::<Result<_>>()?;
    let untouched = hashes_before == hashes_after;
    let length_ok = (frames - expected_frames).abs() <= 1;
    let loud_ok = (integrated + 16.0).abs() <= 0.5;
    let worst = sides
        .iter()
        .map(|side| side.differences[2])
        .fold(0.0, f64::max);
    fs::write(
        dir.join("emendas.json"),
        serde_json::to_string_pretty(
            &sides
                .iter()
                .map(|side| serde_json::json!({"lado": side.label, "diferencas": side.differences}))
                .collect::<Vec<_>>(),
        )?,
    )?;
    let checks = [
        length_ok,
        right,
        !control_passes,
        loud_ok,
        untouched,
        cut_inside,
    ];
    Ok(Metric {
        id: "S13-A2".into(),
        description: "exportação de uma sequência de 3 fixtures (16:9 em pasta acentuada, \
                      9:16 pela rotação, 25 fps), cada clipe com um corte aceito dentro: \
                      duração, quadro de cada lado das emendas, loudness e fontes intactas"
            .into(),
        value: checks.iter().filter(|&&check| check).count() as f64,
        unit: "de 6 conferências".into(),
        target: "6 de 6".into(),
        pass: checks.iter().all(|&check| check),
        note: Some(format!(
            "{frames} quadros para {expected_frames} esperados; {} lados de emenda no quadro \
             certo: {right} (maior diferença {worst:.2}), controle deslocado de 1 quadro \
             para trás e para a frente reprovado em todos os lados: {}; {integrated:.1} LUFS; fontes intactas: {untouched}; corte aceito \
             dentro de cada clipe: {cut_inside}; {}x{} a 30 fps, {} segmentos com os \
             parâmetros conferidos pelo app antes da emenda; {}",
            sides.len(),
            !control_passes,
            size.0,
            size.1,
            report["segments"],
            dir.join("emendas.json").display()
        )),
    })
}

/// S13-A3 (item 21).
fn interchange_metric(root: &Path) -> Result<Metric> {
    let (lines, passed) = crate::sprint10::run_metric_test(root, "ae-interop", "roundtrip")?;
    let cases: Vec<_> = lines.iter().filter(|line| line.label == "s13a3").collect();
    let identical = cases
        .iter()
        .filter(|line| {
            line.number("identical") == Some(1.0)
                && line.number("control") == Some(1.0)
                && line.number("sources") == Some(3.0)
        })
        .count();
    // S10-A1 by its own rule, in the same run: every case identical with its
    // control, the real fixture included.
    let s10: Vec<_> = lines.iter().filter(|line| line.label == "s10a1").collect();
    let s10_passes = !s10.is_empty()
        && s10.iter().all(|line| {
            line.number("identical") == Some(1.0) && line.number("control") == Some(1.0)
        })
        && s10
            .iter()
            .any(|line| line.words.iter().any(|word| word.starts_with("fixture")));
    // The same through the real reading of a project: timecode, rates and
    // sizes of real files.
    let real = Command::new(env!("CARGO"))
        .current_dir(root)
        .args(["test", "-p", "ae-batch", "--test", "sequence", "--"])
        .arg("the_sequence_as_a_file_for_another_editor")
        .output()
        .context("failed to run the ae-batch sequence test")?;
    fs::write(
        root.join("logs/accept-s13-interchange-real.log"),
        [&real.stdout[..], &real.stderr[..]].concat(),
    )?;
    let real_ran = String::from_utf8_lossy(&real.stdout).contains("1 passed");
    Ok(Metric {
        id: "S13-A3".into(),
        description: "taxas em que FCPXML, EDL e XML do Premiere de uma sequência de três fontes, \
                      lidos de volta pelo parser independente do S10-A1, têm a fonte e os quadros \
                      de cada clipe iguais aos do SequenceMap"
            .into(),
        value: identical as f64,
        unit: "de 3 taxas".into(),
        target: "3 de 3, com o S10-A1 passando no mesmo teste".into(),
        pass: passed
            && cases.len() == 3
            && identical == 3
            && s10_passes
            && real.status.success()
            && real_ran,
        note: Some(format!(
            "{} casos s13a3 (30, 25 e 30000/1001 fps; 7 clipes, um todo cortado; duas fontes de \
             mesmo nome em pastas diferentes; uma sem som e com timecode); controle: clipe \
             movido de 1 quadro, entrada de fonte movida de 1 quadro e evento trocado de fonte \
             vistos nos três formatos; {} casos s10a1 no mesmo teste, pela regra do S10-A1: {}; teste com arquivos \
             reais (`ae-batch`): {}; logs em logs/accept-s10-roundtrip.log e \
             logs/accept-s13-interchange-real.log",
            cases.len(),
            s10.len(),
            if s10_passes { "passou" } else { "falhou" },
            if real.status.success() && real_ran {
                "passou"
            } else {
                "falhou"
            },
        )),
    })
}

pub fn measure(root: &Path) -> Result<Vec<Metric>> {
    let work = root.join("target/accept/sprint13");
    if work.exists() {
        fs::remove_dir_all(&work)?;
    }
    fs::create_dir_all(&work)?;
    fs::create_dir_all(root.join("logs"))?;
    let mut metrics = vec![compat_metric(root)?];
    metrics.push(interchange_metric(root)?);
    metrics.push(export_metric(root, &work)?);
    metrics.extend(preview_metrics(root, &work)?);
    // The ceiling of the machine right before the timeline (ADR 0023, item 7).
    metrics.push(crate::sprint11::ceiling(root, "S13-teto-fps")?);
    metrics.push(fps_metric(root, &work)?);
    Ok(metrics)
}
