//! `cargo xtask fixtures`: synthetic test media with ground truth
//! (docs/ESPECIFICACAO.md section 13).
//!
//! Speech comes from the Windows pt-BR TTS, which reports where each word
//! starts. The utterances are laid out on a timeline with gaps of known
//! length, so the manifest knows every word, silence, breath, filler word and
//! abandoned take exactly. FFmpeg then wraps that audio in video variants
//! (noise, VFR, HDR, rotation, two audio tracks, 4K, accented folder).

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};

use crate::util::repo_root;

/// Bump when the generated content changes, so existing fixtures are rebuilt.
const GENERATOR_VERSION: u32 = 2;
const SAMPLE_RATE: usize = 48_000;
/// Samples louder than this count as speech when trimming TTS output.
const LOUD: u16 = 96;
const TTS_VOICE_MISSING_EXIT: i32 = 3;

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Speech,
    Filler,
    AbandonedTake,
}

enum Item {
    Speech {
        id: &'static str,
        text: &'static str,
        kind: Kind,
    },
    Gap {
        millis: usize,
        breath: bool,
    },
}

const fn say(id: &'static str, text: &'static str) -> Item {
    Item::Speech {
        id,
        text,
        kind: Kind::Speech,
    }
}

const fn gap(millis: usize) -> Item {
    Item::Gap {
        millis,
        breath: false,
    }
}

const fn breath(millis: usize) -> Item {
    Item::Gap {
        millis,
        breath: true,
    }
}

/// The spoken timeline. `u2a` is a take the speaker abandons and repeats as `u2`.
const TIMELINE: &[Item] = &[
    gap(1000),
    say("u1", "Olá, pessoal, sejam bem-vindos ao canal."),
    gap(400),
    Item::Speech {
        id: "u2a",
        text: "Hoje vamos falar sobre",
        kind: Kind::AbandonedTake,
    },
    gap(900),
    say("u2", "Hoje vamos falar sobre edição de vídeo."),
    breath(1500),
    say("u3", "A primeira dica é gravar em um lugar silencioso."),
    gap(300),
    Item::Speech {
        id: "f1",
        text: "é",
        kind: Kind::Filler,
    },
    gap(250),
    say(
        "u4",
        "A segunda dica é falar com calma e olhar para a câmera.",
    ),
    gap(2500),
    say(
        "u5",
        "Depois da gravação, o programa remove as pausas longas.",
    ),
    breath(700),
    Item::Speech {
        id: "f2",
        text: "tipo",
        kind: Kind::Filler,
    },
    gap(200),
    say("u6", "As legendas aparecem na tela, palavra por palavra."),
    gap(1200),
    say(
        "u7",
        "No final, você exporta o vídeo e publica nas redes sociais.",
    ),
    gap(500),
    say("u8", "Obrigado por assistir e até a próxima."),
    gap(1000),
];

#[derive(Serialize)]
struct Utterance<'a> {
    id: &'a str,
    text: &'a str,
}

#[derive(Deserialize)]
struct TtsOutput {
    voice: String,
    utterances: Vec<TtsUtterance>,
}

#[derive(Deserialize)]
struct TtsUtterance {
    id: String,
    words: Vec<TtsWord>,
}

#[derive(Deserialize)]
struct TtsWord {
    text: String,
    /// Word start in 100 ns units from the start of the utterance audio.
    start_ticks: u64,
}

#[derive(Serialize)]
struct Word {
    text: String,
    start_us: u64,
    end_us: u64,
    kind: Kind,
    utterance: String,
}

#[derive(Serialize)]
struct Span {
    start_us: u64,
    end_us: u64,
}

#[derive(Serialize)]
struct Silence {
    start_us: u64,
    end_us: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    breath: Option<Span>,
}

#[derive(Serialize)]
struct Take {
    abandoned: Span,
    kept: Span,
}

#[derive(Serialize)]
struct Transcript {
    /// Everything that is spoken, in order, including fillers and the abandoned take.
    text: String,
    words: Vec<Word>,
    /// Gaps inserted between utterances. Pauses inside a sentence are not listed.
    silences: Vec<Silence>,
    takes: Vec<Take>,
}

#[derive(Serialize)]
struct FixtureFile {
    id: &'static str,
    path: String,
    description: &'static str,
    duration_us: u64,
    /// Whether the first audio track is the full speech timeline, aligned at zero.
    full_transcript: bool,
    expected: Expected,
    /// Mean luma of the SDR picture an HDR fixture was made from: what a
    /// correct tone mapping should get back to.
    #[serde(skip_serializing_if = "Option::is_none")]
    sdr_reference_luma: Option<f64>,
}

#[derive(Serialize)]
struct Manifest {
    generator_version: u32,
    voice: String,
    sample_rate: usize,
    transcript: Transcript,
    files: Vec<FixtureFile>,
}

fn micros(samples: usize) -> u64 {
    (samples as u64) * 1_000_000 / SAMPLE_RATE as u64
}

fn is_loud(sample: i16) -> bool {
    sample.unsigned_abs() > LOUD
}

/// Deterministic noise source, so the fixtures are reproducible.
struct Noise(u64);

impl Noise {
    /// Uniform in [-1, 1).
    fn next(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 40) as f32 / (1u64 << 23) as f32) - 1.0
    }
}

fn add_sample(target: &mut i16, value: f32) {
    *target = (f32::from(*target) + value).clamp(-32_768.0, 32_767.0) as i16;
}

fn ffmpeg(args: Vec<OsString>) -> Result<Vec<u8>> {
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-v", "error", "-nostdin", "-y"])
        .args(&args)
        .output()
        .context("failed to start ffmpeg")?;
    if !output.status.success() {
        bail!(
            "ffmpeg {:?} failed: {}",
            args,
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(output.stdout)
}

macro_rules! args {
    ($($arg:expr),* $(,)?) => { vec![$(OsString::from($arg)),*] };
}

/// Decodes any audio file to 48 kHz mono PCM through FFmpeg.
fn decode(path: &Path) -> Result<Vec<i16>> {
    let bytes = ffmpeg(args![
        "-i",
        path,
        "-f",
        "s16le",
        "-ac",
        "1",
        "-ar",
        SAMPLE_RATE.to_string(),
        "pipe:1"
    ])?;
    Ok(bytes
        .chunks_exact(2)
        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
        .collect())
}

fn write_pcm(path: &Path, samples: &[i16]) -> Result<()> {
    let bytes: Vec<u8> = samples
        .iter()
        .flat_map(|sample| sample.to_le_bytes())
        .collect();
    fs::write(path, bytes).with_context(|| format!("failed to write {}", path.display()))
}

/// One utterance trimmed to its speech, with word bounds in samples relative
/// to the trimmed clip.
struct Clip {
    samples: Vec<i16>,
    words: Vec<(String, usize, usize)>,
}

/// Trims the silence the TTS puts around an utterance and turns the reported
/// word starts into start/end sample positions.
///
/// The engine reports a boundary inside the pause that precedes a word, so
/// each start is moved forward to the first loud sample, and each end is the
/// last loud sample before the next word.
fn trim_clip(id: &str, audio: &[i16], words: &[TtsWord]) -> Result<Clip> {
    let onset = audio.iter().position(|&s| is_loud(s));
    let last = audio.iter().rposition(|&s| is_loud(s));
    let (Some(onset), Some(last)) = (onset, last) else {
        bail!("utterance `{id}` is silent");
    };
    let end = last + 1;
    ensure!(!words.is_empty(), "utterance `{id}` has no word boundaries");

    let reported: Vec<usize> = words
        .iter()
        .map(|word| (word.start_ticks as usize * SAMPLE_RATE / 10_000_000).clamp(onset, last))
        .collect();
    let first_reported = words[0].start_ticks as usize * SAMPLE_RATE / 10_000_000;
    ensure!(
        first_reported.abs_diff(onset) < SAMPLE_RATE * 80 / 1000,
        "utterance `{id}`: the TTS word positions do not match the audio \
         (first word reported at sample {first_reported}, speech starts at {onset})"
    );

    let mut starts = Vec::with_capacity(words.len());
    for (index, &start) in reported.iter().enumerate() {
        let limit = reported
            .get(index + 1)
            .copied()
            .unwrap_or(end)
            .max(start + 1);
        let refined = audio[start..limit]
            .iter()
            .position(|&s| is_loud(s))
            .map_or(start, |i| start + i);
        starts.push(refined);
    }
    let mut bounds = Vec::with_capacity(words.len());
    for (index, word) in words.iter().enumerate() {
        let start = starts[index];
        let limit = starts.get(index + 1).copied().unwrap_or(end).max(start + 1);
        let word_end = audio[start..limit]
            .iter()
            .rposition(|&s| is_loud(s))
            .map_or(limit, |i| start + i + 1);
        bounds.push((word.text.clone(), start - onset, word_end - onset));
    }
    Ok(Clip {
        samples: audio[onset..end].to_vec(),
        words: bounds,
    })
}

/// Band-limited noise burst with a smooth envelope: a simulated breath.
fn add_breath(master: &mut [i16], start: usize, length: usize, noise: &mut Noise) {
    let (mut low, mut high) = (0.0f32, 0.0f32);
    for index in 0..length {
        let white = noise.next();
        // Two one-pole low-pass filters; their difference keeps roughly 300 Hz to 2.5 kHz.
        high += 0.28 * (white - high);
        low += 0.04 * (white - low);
        let phase = index as f32 / length as f32 * std::f32::consts::TAU;
        let envelope = 0.5 * (1.0 - phase.cos());
        add_sample(
            &mut master[start + index],
            (high - low) * envelope * 2_400.0,
        );
    }
}

struct Assembled {
    samples: Vec<i16>,
    transcript: Transcript,
}

fn assemble(clips: &[(String, Clip)]) -> Result<Assembled> {
    let mut samples: Vec<i16> = Vec::new();
    let mut words = Vec::new();
    let mut silences = Vec::new();
    let mut spans: Vec<(&str, Span)> = Vec::new();
    let mut noise = Noise(0x5EED);

    for item in TIMELINE {
        match item {
            Item::Gap { millis, breath } => {
                let start = samples.len();
                let length = millis * SAMPLE_RATE / 1000;
                samples.resize(start + length, 0);
                let breath = breath.then(|| {
                    let burst = SAMPLE_RATE * 350 / 1000;
                    let burst_start = start + (length - burst) / 2;
                    add_breath(&mut samples, burst_start, burst, &mut noise);
                    Span {
                        start_us: micros(burst_start),
                        end_us: micros(burst_start + burst),
                    }
                });
                silences.push(Silence {
                    start_us: micros(start),
                    end_us: micros(start + length),
                    breath,
                });
            }
            Item::Speech { id, kind, .. } => {
                let clip = clips
                    .iter()
                    .find(|(clip_id, _)| clip_id == id)
                    .map(|(_, clip)| clip)
                    .with_context(|| format!("the TTS returned no audio for `{id}`"))?;
                let offset = samples.len();
                samples.extend_from_slice(&clip.samples);
                for (text, start, end) in &clip.words {
                    words.push(Word {
                        text: text.clone(),
                        start_us: micros(offset + start),
                        end_us: micros(offset + end),
                        kind: *kind,
                        utterance: (*id).to_owned(),
                    });
                }
                spans.push((
                    id,
                    Span {
                        start_us: micros(offset),
                        end_us: micros(samples.len()),
                    },
                ));
            }
        }
    }

    // A faint room tone (about -63 dBFS) so silences are not digital zero.
    for sample in &mut samples {
        add_sample(sample, noise.next() * 40.0);
    }

    let mut take = |id: &str| -> Result<Span> {
        let index = spans.iter().position(|(span_id, _)| *span_id == id);
        index
            .map(|i| spans.swap_remove(i).1)
            .with_context(|| format!("missing utterance `{id}`"))
    };
    let takes = vec![Take {
        abandoned: take("u2a")?,
        kept: take("u2")?,
    }];
    let text = words
        .iter()
        .map(|word| word.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    Ok(Assembled {
        samples,
        transcript: Transcript {
            text,
            words,
            silences,
            takes,
        },
    })
}

/// Adds white noise so that speech is `snr_db` above it, measured over the words only.
fn with_noise(clean: &[i16], transcript: &Transcript, snr_db: f32) -> Vec<i16> {
    let mut energy = 0.0f64;
    let mut count = 0usize;
    for word in &transcript.words {
        let start = word.start_us as usize * SAMPLE_RATE / 1_000_000;
        let end = (word.end_us as usize * SAMPLE_RATE / 1_000_000).min(clean.len());
        for &sample in &clean[start..end] {
            energy += f64::from(sample) * f64::from(sample);
        }
        count += end - start;
    }
    let speech_rms = (energy / count.max(1) as f64).sqrt() as f32;
    // Uniform noise in [-a, a] has an RMS of a / sqrt(3).
    let amplitude = speech_rms / 10f32.powf(snr_db / 20.0) * 3f32.sqrt();
    let mut noise = Noise(0xBADC0FFEE);
    let mut noisy = clean.to_vec();
    for sample in &mut noisy {
        add_sample(sample, noise.next() * amplitude);
    }
    noisy
}

fn run_tts(root: &Path, work: &Path) -> Result<TtsOutput> {
    let utterances: Vec<Utterance> = TIMELINE
        .iter()
        .filter_map(|item| match item {
            Item::Speech { id, text, .. } => Some(Utterance { id, text }),
            Item::Gap { .. } => None,
        })
        .collect();
    let input = work.join("utterances.json");
    fs::write(&input, serde_json::to_string(&utterances)?)?;

    let status = Command::new("powershell")
        .args(["-NoProfile", "-File"])
        .arg(root.join("xtask/scripts/tts.ps1"))
        .arg("-InputJson")
        .arg(&input)
        .arg("-OutDir")
        .arg(work)
        .status()
        .context("failed to start powershell")?;
    if status.code() == Some(TTS_VOICE_MISSING_EXIT) {
        bail!("no pt-BR voice is installed for System.Speech; see docs/BLOQUEIOS.md");
    }
    ensure!(status.success(), "the TTS script failed with {status}");
    let text = fs::read_to_string(work.join("words.json"))?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).context("invalid words.json")
}

/// Duration reported by ffprobe, parsed as a decimal string (no floats).
fn probe_duration_us(path: &Path) -> Result<u64> {
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .output()
        .context("failed to start ffprobe")?;
    let text = String::from_utf8_lossy(&output.stdout);
    let text = text.trim();
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let fraction = format!("{fraction:0<6}");
    let parsed = whole
        .parse::<u64>()
        .ok()
        .zip(fraction[..6].parse::<u64>().ok());
    parsed
        .map(|(whole, fraction)| whole * 1_000_000 + fraction)
        .with_context(|| format!("ffprobe gave no duration for {}", path.display()))
}

fn is_up_to_date(manifest_path: &Path, out: &Path) -> bool {
    let Ok(text) = fs::read_to_string(manifest_path) else {
        return false;
    };
    let Ok(manifest) = serde_json::from_str::<serde_json::Value>(&text) else {
        return false;
    };
    let same_version = manifest["generator_version"] == GENERATOR_VERSION;
    let files_exist = manifest["files"].as_array().is_some_and(|files| {
        files.iter().all(|file| {
            file["path"]
                .as_str()
                .is_some_and(|path| out.join(path).is_file())
        })
    });
    same_version && files_exist
}

/// What the importer must find in a fixture: the answer key of criterion S1-A1.
#[derive(Clone, Copy, Serialize)]
struct Expected {
    vfr: bool,
    hdr: Option<&'static str>,
    /// Clockwise rotation needed to display the picture upright.
    rotation: u16,
    audio_tracks: u8,
    /// Coded size, before the rotation.
    width: u32,
    height: u32,
}

const PLAIN: Expected = Expected {
    vfr: false,
    hdr: None,
    rotation: 0,
    audio_tracks: 1,
    width: 1280,
    height: 720,
};

struct Variant {
    id: &'static str,
    path: &'static str,
    description: &'static str,
    full_transcript: bool,
    expect: Expected,
}

const VARIANTS: &[Variant] = &[
    Variant {
        id: "base",
        path: "fala-base.mp4",
        description: "720p30 H.264 + AAC, clean speech",
        full_transcript: true,
        expect: PLAIN,
    },
    Variant {
        id: "accented_path",
        path: "ação e vídeos/fala base.mp4",
        description: "copy of base inside a folder with accents and spaces",
        full_transcript: true,
        expect: PLAIN,
    },
    Variant {
        id: "noise_snr10",
        path: "fala-ruido-snr10.mp4",
        description: "speech with white noise at 10 dB SNR",
        full_transcript: true,
        expect: PLAIN,
    },
    Variant {
        id: "vfr",
        path: "fala-vfr.mp4",
        description: "variable frame rate (every fifth frame dropped)",
        full_transcript: true,
        expect: Expected { vfr: true, ..PLAIN },
    },
    Variant {
        id: "hdr_hlg",
        path: "fala-hdr-hlg.mp4",
        description: "15 s, HEVC 10-bit, converted from SDR to BT.2020 HLG",
        full_transcript: false,
        expect: Expected {
            hdr: Some("hlg"),
            ..PLAIN
        },
    },
    Variant {
        id: "rot90",
        path: "fala-rot90.mp4",
        description: "base with a 90 degree counterclockwise display matrix (270 clockwise)",
        full_transcript: true,
        expect: Expected {
            rotation: 270,
            ..PLAIN
        },
    },
    Variant {
        id: "fps25",
        path: "fala-25.mp4",
        description: "base at 25 frames per second: the picture re-encoded, the same sound \
                      (S13-A2, ADR 0025, item 20)",
        full_transcript: true,
        expect: PLAIN,
    },
    Variant {
        id: "two_audio",
        path: "fala-duas-faixas.mp4",
        description: "two audio tracks: speech and a 220 Hz tone",
        full_transcript: true,
        expect: Expected {
            audio_tracks: 2,
            ..PLAIN
        },
    },
    Variant {
        id: "uhd",
        path: "fala-4k.mp4",
        description: "10 s, 3840x2160",
        full_transcript: false,
        expect: Expected {
            width: 3840,
            height: 2160,
            ..PLAIN
        },
    },
];

/// The base at 25 frames per second, with its sound copied.
fn encode_fps25(base: &Path, output: &Path) -> Result<()> {
    ffmpeg(args![
        "-i",
        base,
        "-vf",
        "fps=25",
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-crf",
        "23",
        "-pix_fmt",
        "yuv420p",
        "-g",
        "25",
        "-c:a",
        "copy",
        "-movflags",
        "+faststart",
        output,
    ])?;
    Ok(())
}

/// Variants made from the base alone, added to fixtures that already exist
/// without making the others again (their speech comes from the TTS, and a
/// new run could change every file).
fn add_derived(out: &Path, manifest_path: &Path) -> Result<bool> {
    let mut manifest: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(manifest_path)?)?;
    let listed: Vec<String> = manifest["files"]
        .as_array()
        .map(|files| {
            files
                .iter()
                .filter_map(|file| file["path"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let missing: Vec<&Variant> = VARIANTS
        .iter()
        .filter(|variant| !listed.iter().any(|path| path == variant.path))
        .collect();
    if missing.is_empty() {
        return Ok(true);
    }
    if missing.iter().any(|variant| variant.id != "fps25") {
        return Ok(false);
    }
    let output = out.join("fala-25.mp4");
    encode_fps25(&out.join("fala-base.mp4"), &output)?;
    let variant = missing[0];
    let entry = FixtureFile {
        id: variant.id,
        path: variant.path.to_owned(),
        description: variant.description,
        duration_us: probe_duration_us(&output)?,
        full_transcript: variant.full_transcript,
        expected: variant.expect,
        sdr_reference_luma: None,
    };
    let files = manifest["files"]
        .as_array_mut()
        .context("the manifest has no list of files")?;
    files.push(serde_json::to_value(entry)?);
    fs::write(
        manifest_path,
        serde_json::to_string_pretty(&manifest)? + "\n",
    )?;
    println!("added {} to {}", variant.path, manifest_path.display());
    Ok(true)
}

fn encode_variants(out: &Path, work: &Path, seconds: &str) -> Result<()> {
    let clean = work.join("master.s16le");
    let noisy = work.join("noisy.s16le");
    let base = out.join("fala-base.mp4");
    let rate = SAMPLE_RATE.to_string();
    let file = |id: &str| -> Result<PathBuf> {
        let variant = VARIANTS
            .iter()
            .find(|v| v.id == id)
            .with_context(|| format!("unknown variant {id}"))?;
        Ok(out.join(variant.path))
    };

    ffmpeg(args![
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=1280x720:rate=30",
        "-f",
        "s16le",
        "-ar",
        &rate,
        "-ac",
        "1",
        "-i",
        &clean,
        "-t",
        seconds,
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-crf",
        "23",
        "-pix_fmt",
        "yuv420p",
        "-g",
        "30",
        "-c:a",
        "aac",
        "-b:a",
        "128k",
        "-movflags",
        "+faststart",
        &base,
    ])?;

    let accented = file("accented_path")?;
    if let Some(parent) = accented.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(&base, &accented)?;
    encode_fps25(&base, &file("fps25")?)?;

    ffmpeg(args![
        "-i",
        &base,
        "-f",
        "s16le",
        "-ar",
        &rate,
        "-ac",
        "1",
        "-i",
        &noisy,
        "-map",
        "0:v",
        "-map",
        "1:a",
        "-t",
        seconds,
        "-c:v",
        "copy",
        "-c:a",
        "aac",
        "-b:a",
        "128k",
        file("noise_snr10")?,
    ])?;
    ffmpeg(args![
        "-i",
        &base,
        "-vf",
        "select='mod(n,5)'",
        "-fps_mode",
        "vfr",
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-crf",
        "23",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "copy",
        file("vfr")?,
    ])?;
    ffmpeg(args![
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=1280x720:rate=30",
        "-f",
        "s16le",
        "-ar",
        &rate,
        "-ac",
        "1",
        "-i",
        &clean,
        "-t",
        "15",
        // A real conversion, not just tags: BT.709 SDR to BT.2020 HLG.
        "-vf",
        "zscale=pin=bt709:tin=bt709:min=bt709:rin=tv:p=bt2020:t=arib-std-b67:m=bt2020nc:r=tv:npl=203,format=yuv420p10le",
        "-c:v",
        "libx265",
        "-preset",
        "ultrafast",
        "-x265-params",
        "log-level=error:colorprim=bt2020:transfer=arib-std-b67:colormatrix=bt2020nc",
        "-pix_fmt",
        "yuv420p10le",
        "-color_primaries",
        "bt2020",
        "-color_trc",
        "arib-std-b67",
        "-colorspace",
        "bt2020nc",
        "-tag:v",
        "hvc1",
        "-c:a",
        "aac",
        "-b:a",
        "128k",
        file("hdr_hlg")?,
    ])?;
    ffmpeg(args![
        "-display_rotation",
        "90",
        "-i",
        &base,
        "-c",
        "copy",
        file("rot90")?
    ])?;
    ffmpeg(args![
        "-i",
        &base,
        "-f",
        "lavfi",
        "-i",
        format!("sine=frequency=220:sample_rate={rate}"),
        "-map",
        "0:v",
        "-map",
        "0:a",
        "-map",
        "1:a",
        "-t",
        seconds,
        "-c:v",
        "copy",
        "-c:a",
        "aac",
        "-b:a",
        "128k",
        file("two_audio")?,
    ])?;
    ffmpeg(args![
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=3840x2160:rate=30",
        "-f",
        "s16le",
        "-ar",
        &rate,
        "-ac",
        "1",
        "-i",
        &clean,
        "-t",
        "10",
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-crf",
        "28",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-b:a",
        "128k",
        file("uhd")?,
    ])?;
    Ok(())
}

pub fn run(force: bool) -> Result<()> {
    let root = repo_root();
    let out = root.join("tests/fixtures");
    let manifest_path = out.join("manifest.json");
    if !force && is_up_to_date(&manifest_path, &out) && add_derived(&out, &manifest_path)? {
        println!("fixtures are up to date ({})", out.display());
        return Ok(());
    }

    let work = root.join("target/fixtures-work");
    fs::create_dir_all(&work)?;
    fs::create_dir_all(&out)?;

    println!("synthesizing speech with the Windows TTS...");
    let tts = run_tts(&root, &work)?;
    let mut clips = Vec::new();
    for utterance in &tts.utterances {
        let audio = decode(&work.join(format!("{}.wav", utterance.id)))?;
        clips.push((
            utterance.id.clone(),
            trim_clip(&utterance.id, &audio, &utterance.words)?,
        ));
    }

    let assembled = assemble(&clips)?;
    let noisy = with_noise(&assembled.samples, &assembled.transcript, 10.0);
    write_pcm(&work.join("master.s16le"), &assembled.samples)?;
    write_pcm(&work.join("noisy.s16le"), &noisy)?;
    let total_us = micros(assembled.samples.len());
    let seconds = format!("{}.{:06}", total_us / 1_000_000, total_us % 1_000_000);

    println!(
        "encoding {} variants ({seconds} s of speech)...",
        VARIANTS.len()
    );
    encode_variants(&out, &work, &seconds)?;

    let mut files = Vec::new();
    for variant in VARIANTS {
        files.push(FixtureFile {
            id: variant.id,
            path: variant.path.to_owned(),
            description: variant.description,
            duration_us: probe_duration_us(&out.join(variant.path))?,
            full_transcript: variant.full_transcript,
            expected: variant.expect,
            sdr_reference_luma: match variant.expect.hdr {
                // The same picture the HDR fixture was converted from.
                Some(_) => Some(crate::util::mean_luma(
                    &[
                        "-f",
                        "lavfi",
                        "-t",
                        "15",
                        "-i",
                        "testsrc2=size=1280x720:rate=30",
                    ]
                    .map(OsString::from),
                )?),
                None => None,
            },
        });
    }
    let manifest = Manifest {
        generator_version: GENERATOR_VERSION,
        voice: tts.voice,
        sample_rate: SAMPLE_RATE,
        transcript: assembled.transcript,
        files,
    };
    fs::write(
        &manifest_path,
        serde_json::to_string_pretty(&manifest)? + "\n",
    )?;
    println!(
        "wrote {} fixtures and {} ({} words, {} silences)",
        manifest.files.len(),
        manifest_path.display(),
        manifest.transcript.words.len(),
        manifest.transcript.silences.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(length: usize) -> Vec<i16> {
        (0..length)
            .map(|i| if i % 2 == 0 { 8_000 } else { -8_000 })
            .collect()
    }

    #[test]
    fn trim_clip_refines_word_bounds() {
        // 0.1 s silence, 0.2 s word, 0.3 s pause, 0.2 s word, 0.1 s silence.
        let mut audio = vec![0i16; 4_800];
        audio.extend(tone(9_600));
        audio.extend(vec![0i16; 14_400]);
        audio.extend(tone(9_600));
        audio.extend(vec![0i16; 4_800]);
        // The engine reports the second word in the middle of the pause.
        let words = vec![
            TtsWord {
                text: "um".into(),
                start_ticks: 1_000_000,
            },
            TtsWord {
                text: "dois".into(),
                start_ticks: 4_500_000,
            },
        ];
        let clip = trim_clip("t", &audio, &words).unwrap();
        assert_eq!(clip.samples.len(), 9_600 + 14_400 + 9_600);
        assert_eq!(clip.words[0], ("um".to_owned(), 0, 9_600));
        assert_eq!(clip.words[1], ("dois".to_owned(), 24_000, 33_600));
    }

    #[test]
    fn trim_clip_rejects_positions_that_do_not_match_the_audio() {
        let mut audio = vec![0i16; 48_000];
        audio.extend(tone(4_800));
        let words = vec![TtsWord {
            text: "um".into(),
            start_ticks: 1_000_000,
        }];
        assert!(trim_clip("t", &audio, &words).is_err());
    }

    #[test]
    fn noise_reaches_the_requested_snr() {
        let clean = tone(48_000);
        let transcript = Transcript {
            text: String::new(),
            words: vec![Word {
                text: "x".into(),
                start_us: 0,
                end_us: 1_000_000,
                kind: Kind::Speech,
                utterance: "t".into(),
            }],
            silences: Vec::new(),
            takes: Vec::new(),
        };
        let noisy = with_noise(&clean, &transcript, 10.0);
        let noise_energy: f64 = clean
            .iter()
            .zip(&noisy)
            .map(|(&c, &n)| (f64::from(n) - f64::from(c)).powi(2))
            .sum::<f64>()
            / clean.len() as f64;
        let snr = 10.0 * (8_000.0f64.powi(2) / noise_energy).log10();
        assert!((snr - 10.0).abs() < 0.3, "snr was {snr}");
    }
}
