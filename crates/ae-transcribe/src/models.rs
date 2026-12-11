//! The whisper models: which exist, which are on this machine, how one gets
//! there and which one suits the machine (docs/ESPECIFICACAO.md section 9.2).
//!
//! A model is a file of hundreds of megabytes, fetched on first use. The
//! download can stop at any moment (the network, the app being closed) and
//! goes on from where it stopped. A file only gets its final name after its
//! size and SHA-256 matched the manifest, so a model that is installed is
//! always whole. A file obtained some other way can be imported instead,
//! with the same check, on machines without network.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use ae_tasks::CancelToken;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

/// The models this version knows, as shipped with it.
const MANIFEST: &str = include_str!("../models.json");

/// Bytes read or written at a time.
const CHUNK: usize = 64 * 1024;
/// Requests in a row that bring nothing before a download gives up.
const ATTEMPTS: u32 = 3;
/// Times a download may throw away what it had and start over.
const RESTARTS: u32 = 3;
/// A connection that sends nothing for this long is taken as dead.
const READ_TIMEOUT: Duration = Duration::from_secs(30);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);

/// Which alignment heads of a model give the time of each token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DtwPreset {
    Base,
    Small,
    LargeV3Turbo,
}

impl DtwPreset {
    /// The same preset as whisper-rs names it.
    pub fn whisper(self) -> whisper_rs::DtwModelPreset {
        match self {
            Self::Base => whisper_rs::DtwModelPreset::Base,
            Self::Small => whisper_rs::DtwModelPreset::Small,
            Self::LargeV3Turbo => whisper_rs::DtwModelPreset::LargeV3Turbo,
        }
    }
}

/// One entry of the manifest. The name shown to the user comes from the
/// interface catalogue, by `id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelSpec {
    /// Stable name used in settings and cache keys, for example `small-q5_1`.
    pub id: String,
    /// File name inside the models folder.
    pub file: String,
    pub url: String,
    /// SHA-256 of the file, in hexadecimal.
    pub sha256: String,
    pub size_bytes: u64,
    pub license: String,
    /// Memory the machine should have to run it on the CPU.
    pub min_ram_gb: u32,
    /// Video memory a dedicated GPU should have to run it.
    pub min_vram_gb: u32,
    pub dtw: DtwPreset,
}

#[derive(Debug, Error)]
pub enum ModelError {
    #[error("i/o error: {0}")]
    Io(#[from] io::Error),
    #[error("the download failed: {0}")]
    Network(String),
    #[error("the file is not the model {model}: {reason}")]
    WrongFile { model: String, reason: String },
    #[error("the address of the model is not an https address: {0}")]
    InsecureUrl(String),
    #[error("the list of models of this version is damaged: {0}")]
    Manifest(String),
    #[error("there is no model {0}")]
    UnknownModel(String),
    #[error("cancelled")]
    Cancelled,
}

/// The manifest shipped with this version.
pub fn manifest() -> Result<&'static [ModelSpec], ModelError> {
    static PARSED: OnceLock<Result<Vec<ModelSpec>, String>> = OnceLock::new();
    PARSED
        .get_or_init(|| serde_json::from_str(MANIFEST).map_err(|error| error.to_string()))
        .as_deref()
        .map_err(|error| ModelError::Manifest(error.clone()))
}

/// The model with this id in the manifest.
pub fn model(id: &str) -> Result<&'static ModelSpec, ModelError> {
    manifest()?
        .iter()
        .find(|spec| spec.id == id)
        .ok_or_else(|| ModelError::UnknownModel(id.to_owned()))
}

/// The model of the manifest that a file on disk could be, judged by its
/// size: a quick way to tell the user which model a chosen file is. The
/// SHA-256 is checked when the file is imported.
pub fn identify(file: &Path) -> Result<Option<&'static ModelSpec>, ModelError> {
    let size = fs::metadata(file)?.len();
    Ok(manifest()?.iter().find(|spec| spec.size_bytes == size))
}

/// What the machine offers to run a model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hardware {
    pub ram_gb: f64,
    /// Memory of the largest dedicated GPU; `None` without one (an
    /// integrated GPU shares the system memory and does not count).
    pub dedicated_vram_gb: Option<f64>,
    /// Whether this build can run a model on the GPU at all.
    pub gpu_build: bool,
}

/// The model and the place to run it that suit a machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    pub model: &'static ModelSpec,
    pub use_gpu: bool,
}

/// The profiles of the specification (section 9.2): a dedicated GPU with
/// 6 GB or more runs `large-v3-turbo`; a smaller one, or the CPU, runs
/// `small`. A GPU is used only when the build can (docs/adr/0006: an
/// integrated GPU was slower than the CPU, so only a dedicated one with 4 GB
/// or more is used). A machine with little memory gets `base`.
pub fn recommended(hardware: &Hardware) -> Result<Choice, ModelError> {
    let vram = hardware
        .dedicated_vram_gb
        .filter(|_| hardware.gpu_build)
        .unwrap_or(0.0);
    let (id, use_gpu) = if vram >= 6.0 {
        ("large-v3-turbo-q5_0", true)
    } else if vram >= 4.0 {
        ("small-q5_1", true)
    } else if hardware.ram_gb >= f64::from(model("small-q5_1")?.min_ram_gb) - 0.5 {
        ("small-q5_1", false)
    } else {
        ("base-q5_1", false)
    };
    Ok(Choice {
        model: model(id)?,
        use_gpu,
    })
}

/// The folder where the models of this machine are kept.
#[derive(Debug, Clone)]
pub struct ModelStore {
    dir: PathBuf,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn length(path: &Path) -> u64 {
    fs::metadata(path).map_or(0, |metadata| metadata.len())
}

/// SHA-256 of a file, read in chunks.
fn sha256_of(path: &Path, cancel: &CancelToken) -> Result<String, ModelError> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; CHUNK];
    loop {
        if cancel.is_cancelled() {
            return Err(ModelError::Cancelled);
        }
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex(&hasher.finalize()))
}

/// Only https, except for the machine itself, which the tests serve from.
fn check_url(url: &str) -> Result<(), ModelError> {
    let local = ["http://127.0.0.1:", "http://localhost:"]
        .iter()
        .any(|prefix| url.starts_with(prefix));
    if url.starts_with("https://") || local {
        Ok(())
    } else {
        Err(ModelError::InsecureUrl(url.to_owned()))
    }
}

fn agent() -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    // The TLS of the system, with the certificates the system trusts.
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .user_agent(concat!("ParecerEdit/", env!("CARGO_PKG_VERSION")))
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_recv_response(Some(READ_TIMEOUT))
        .timeout_per_read(Some(READ_TIMEOUT))
        // The status is looked at here: 206 and 416 have meanings of their own.
        .http_status_as_error(false)
        .build()
        .into()
}

/// First byte and total size of a `Content-Range` header: `bytes 100-299/300`
/// gives `(Some(100), Some(300))`, `bytes */300` gives `(None, Some(300))`.
fn content_range(header: Option<&str>) -> (Option<u64>, Option<u64>) {
    let Some(rest) = header.and_then(|text| text.trim().strip_prefix("bytes ")) else {
        return (None, None);
    };
    let (range, total) = rest.split_once('/').unwrap_or((rest, ""));
    let start = range
        .split('-')
        .next()
        .and_then(|start| start.trim().parse().ok());
    (start, total.trim().parse().ok())
}

impl ModelStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// Where `spec` is, once installed.
    pub fn path(&self, spec: &ModelSpec) -> PathBuf {
        self.dir.join(&spec.file)
    }

    /// Where a download of `spec` is kept until it is whole and checked.
    fn part_path(&self, spec: &ModelSpec) -> PathBuf {
        self.dir.join(format!("{}.part", spec.file))
    }

    /// A file under its final name was checked when it got there; the size
    /// is looked at again in case something else wrote to the folder.
    pub fn is_installed(&self, spec: &ModelSpec) -> bool {
        fs::metadata(self.path(spec))
            .is_ok_and(|file| file.is_file() && file.len() == spec.size_bytes)
    }

    /// Bytes of an unfinished download of `spec` kept on disk.
    pub fn downloaded(&self, spec: &ModelSpec) -> u64 {
        length(&self.part_path(spec))
    }

    /// The whole model, to hand to whisper as bytes.
    pub fn read(&self, spec: &ModelSpec) -> Result<Vec<u8>, ModelError> {
        Ok(fs::read(self.path(spec))?)
    }

    /// Removes a model and any unfinished download of it. Returns whether
    /// there was anything to remove.
    pub fn remove(&self, spec: &ModelSpec) -> Result<bool, ModelError> {
        let mut removed = false;
        for path in [self.path(spec), self.part_path(spec)] {
            match fs::remove_file(&path) {
                Ok(()) => removed = true,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(removed)
    }

    /// Gives `checked` its final name if it is exactly `spec`; removes it
    /// otherwise. Nothing ever sits under a final name without this check.
    fn install(
        &self,
        spec: &ModelSpec,
        checked: &Path,
        cancel: &CancelToken,
    ) -> Result<(), ModelError> {
        let wrong = |reason: String| ModelError::WrongFile {
            model: spec.id.clone(),
            reason,
        };
        let outcome = (|| {
            let size = length(checked);
            if size != spec.size_bytes {
                return Err(wrong(format!(
                    "it has {size} bytes, the model has {}",
                    spec.size_bytes
                )));
            }
            let found = sha256_of(checked, cancel)?;
            if !found.eq_ignore_ascii_case(&spec.sha256) {
                return Err(wrong(format!(
                    "its SHA-256 is {found}, the model has {}",
                    spec.sha256
                )));
            }
            let target = self.path(spec);
            match fs::remove_file(&target) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
                _ => {}
            }
            fs::rename(checked, target)?;
            Ok(())
        })();
        // A cancelled check keeps the file: it may be a download to go on with.
        if matches!(outcome, Err(ModelError::WrongFile { .. })) {
            ae_media::remove_leftover(checked);
        }
        outcome
    }

    /// Installs `spec` from a file the user already has. The file is copied,
    /// never moved or changed, and refused if it is not exactly the model.
    pub fn import(
        &self,
        spec: &ModelSpec,
        source: &Path,
        cancel: &CancelToken,
        mut on_progress: impl FnMut(u64, u64),
    ) -> Result<(), ModelError> {
        let size = fs::metadata(source)?.len();
        if size != spec.size_bytes {
            // Refused before copying hundreds of megabytes.
            return Err(ModelError::WrongFile {
                model: spec.id.clone(),
                reason: format!("it has {size} bytes, the model has {}", spec.size_bytes),
            });
        }
        fs::create_dir_all(&self.dir)?;
        let copy = self.dir.join(format!("{}.import", spec.file));
        let copied = (|| {
            let mut input = File::open(source)?;
            let mut output = File::create(&copy)?;
            let mut buffer = vec![0u8; CHUNK];
            let mut done = 0u64;
            loop {
                if cancel.is_cancelled() {
                    return Err(ModelError::Cancelled);
                }
                let read = input.read(&mut buffer)?;
                if read == 0 {
                    break;
                }
                output.write_all(&buffer[..read])?;
                done += read as u64;
                on_progress(done, spec.size_bytes);
            }
            output.sync_all()?;
            Ok(())
        })();
        let installed = copied.and_then(|()| self.install(spec, &copy, cancel));
        if installed.is_err() {
            ae_media::remove_leftover(&copy);
        }
        installed
    }

    /// One request for what is still missing of `spec`, written to `part`.
    /// Returns when the server has nothing more to send.
    fn fetch(
        &self,
        agent: &ureq::Agent,
        spec: &ModelSpec,
        part: &Path,
        cancel: &CancelToken,
        on_progress: &mut impl FnMut(u64, u64),
    ) -> Result<(), ModelError> {
        let network = |error: &dyn std::fmt::Display| ModelError::Network(error.to_string());
        let wrong_size = |total: u64| ModelError::WrongFile {
            model: spec.id.clone(),
            reason: format!(
                "the server has a file of {total} bytes, the model has {}",
                spec.size_bytes
            ),
        };
        let have = length(part);
        let mut request = agent.get(&spec.url);
        if have > 0 {
            request = request.header("Range", format!("bytes={have}-"));
        }
        let response = request.call().map_err(|error| network(&error))?;
        let status = response.status().as_u16();
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned)
        };
        let (start, total) = content_range(header("content-range").as_deref());
        let length_header: Option<u64> =
            header("content-length").and_then(|value| value.trim().parse().ok());
        // A server whose file has another size does not have this model:
        // nothing it sends is kept.
        let announced = if status == 200 { length_header } else { total };
        if let Some(total) = announced.filter(|&total| total != spec.size_bytes) {
            ae_media::remove_leftover(part);
            return Err(wrong_size(total));
        }
        let mut file = match status {
            206 if start == Some(have) => OpenOptions::new().append(true).open(part)?,
            // The whole file from the start: a first request, or a server
            // that does not do ranges.
            200 => File::create(part)?,
            206 => {
                return Err(ModelError::Network(
                    "the server answered with a part that was not asked for".into(),
                ))
            }
            416 => {
                // What is on disk is not a prefix of what the server has.
                ae_media::remove_leftover(part);
                return Err(ModelError::Network(
                    "the server refused to continue the download".into(),
                ));
            }
            other => return Err(ModelError::Network(format!("the server answered {other}"))),
        };
        let mut done = if status == 206 { have } else { 0 };
        let mut body = response.into_body().into_reader();
        let mut buffer = vec![0u8; CHUNK];
        loop {
            if cancel.is_cancelled() {
                return Err(ModelError::Cancelled);
            }
            let read = match body.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(network(&error)),
            };
            done += read as u64;
            if done > spec.size_bytes {
                drop(file);
                ae_media::remove_leftover(part);
                return Err(wrong_size(done));
            }
            file.write_all(&buffer[..read])?;
            on_progress(done, spec.size_bytes);
        }
        file.sync_all()?;
        Ok(())
    }

    /// Downloads `spec`, going on from an unfinished download if there is
    /// one, and installs it once its size and SHA-256 match.
    ///
    /// A connection that drops is picked up again by itself; the call fails
    /// after several requests in a row bring nothing, or when the server's
    /// file is not the model. What was downloaded stays on disk for the next
    /// call, also after a cancellation. `on_progress` receives the bytes on
    /// disk and the size of the model.
    pub fn download(
        &self,
        spec: &ModelSpec,
        cancel: &CancelToken,
        mut on_progress: impl FnMut(u64, u64),
    ) -> Result<(), ModelError> {
        check_url(&spec.url)?;
        fs::create_dir_all(&self.dir)?;
        let part = self.part_path(spec);
        let agent = agent();
        let (mut empty, mut restarts) = (0, 0);
        loop {
            if cancel.is_cancelled() {
                return Err(ModelError::Cancelled);
            }
            let before = length(&part);
            if before >= spec.size_bytes {
                break;
            }
            on_progress(before, spec.size_bytes);
            let outcome = self.fetch(&agent, spec, &part, cancel, &mut on_progress);
            let after = length(&part);
            if after < before {
                // What was on disk was thrown away.
                restarts += 1;
                if restarts > RESTARTS {
                    return Err(outcome.err().unwrap_or_else(|| {
                        ModelError::Network("the download kept starting over".into())
                    }));
                }
            }
            match outcome {
                Err(ModelError::Network(_)) | Ok(()) if after > before => empty = 0,
                Err(ModelError::Network(reason)) => {
                    empty += 1;
                    if empty >= ATTEMPTS {
                        return Err(ModelError::Network(reason));
                    }
                    // A short wait before trying again, still cancellable.
                    for _ in 0..empty * 10 {
                        if cancel.is_cancelled() {
                            return Err(ModelError::Cancelled);
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
                Ok(()) => {
                    empty += 1;
                    if empty >= ATTEMPTS {
                        return Err(ModelError::Network(
                            "the server closed the connection without sending the file".into(),
                        ));
                    }
                }
                Err(other) => return Err(other),
            }
        }
        self.install(spec, &part, cancel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_manifest_is_valid_and_complete() {
        let models = manifest().unwrap();
        assert_eq!(models.len(), 3);
        for spec in models {
            assert!(spec
                .url
                .starts_with("https://huggingface.co/ggerganov/whisper.cpp/"));
            assert!(spec.url.ends_with(&spec.file), "{}", spec.url);
            assert_eq!(spec.sha256.len(), 64, "{}", spec.id);
            assert!(spec.sha256.bytes().all(|byte| byte.is_ascii_hexdigit()));
            assert!(spec.size_bytes > 10_000_000);
            assert_eq!(spec.license, "MIT");
            assert!(spec.min_ram_gb > 0 && spec.min_vram_gb > 0);
            check_url(&spec.url).unwrap();
        }
        // Ids, files and sizes tell the models apart.
        for (index, spec) in models.iter().enumerate() {
            for other in &models[index + 1..] {
                assert_ne!(spec.id, other.id);
                assert_ne!(spec.file, other.file);
                assert_ne!(spec.size_bytes, other.size_bytes);
            }
        }
        assert_eq!(model("small-q5_1").unwrap().dtw, DtwPreset::Small);
        assert!(matches!(
            model("no-such-model"),
            Err(ModelError::UnknownModel(_))
        ));
    }

    #[test]
    fn the_model_follows_the_hardware_profile() {
        let machine = |ram_gb, vram: Option<f64>, gpu_build| Hardware {
            ram_gb,
            dedicated_vram_gb: vram,
            gpu_build,
        };
        let pick = |hardware: Hardware| {
            let choice = recommended(&hardware).unwrap();
            (choice.model.id.as_str(), choice.use_gpu)
        };
        // This machine: 16 GB, an integrated GPU only.
        assert_eq!(pick(machine(15.7, None, true)), ("small-q5_1", false));
        assert_eq!(
            pick(machine(32.0, Some(8.0), true)),
            ("large-v3-turbo-q5_0", true)
        );
        assert_eq!(pick(machine(32.0, Some(4.0), true)), ("small-q5_1", true));
        assert_eq!(pick(machine(32.0, Some(2.0), true)), ("small-q5_1", false));
        // A build without GPU inference runs on the CPU, whatever the card.
        assert_eq!(
            pick(machine(32.0, Some(12.0), false)),
            ("small-q5_1", false)
        );
        // Little memory: the smallest model.
        assert_eq!(pick(machine(3.0, None, true)), ("base-q5_1", false));
        // A machine sold as 4 GB reports a little less.
        assert_eq!(pick(machine(3.8, None, false)), ("small-q5_1", false));
    }

    #[test]
    fn only_https_and_the_machine_itself_are_accepted() {
        assert!(check_url("https://huggingface.co/x.bin").is_ok());
        assert!(check_url("http://127.0.0.1:8080/x.bin").is_ok());
        assert!(matches!(
            check_url("http://huggingface.co/x.bin"),
            Err(ModelError::InsecureUrl(_))
        ));
        assert!(check_url("ftp://example.org/x.bin").is_err());
        // Not the machine itself, whatever the name starts with.
        assert!(check_url("http://127.0.0.1.example.org/x.bin").is_err());
    }

    #[test]
    fn a_content_range_header_is_read() {
        assert_eq!(
            content_range(Some("bytes 100-299/300")),
            (Some(100), Some(300))
        );
        assert_eq!(content_range(Some(" bytes 0-9/10 ")), (Some(0), Some(10)));
        assert_eq!(content_range(Some("bytes */300")), (None, Some(300)));
        assert_eq!(content_range(Some("bytes 5-9/*")), (Some(5), None));
        assert_eq!(content_range(Some("items 1-2/3")), (None, None));
        assert_eq!(content_range(None), (None, None));
    }
}
