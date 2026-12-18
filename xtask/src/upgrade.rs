//! S11-A2: the v2 installer installs over the v1 and keeps the projects and
//! the settings (ADR 0023, items 13 to 18, with the note on item 17). The
//! same test, from the 2.0, measures the 2.1 (ADR 0026, item 4).
//!
//! The v1 installation and project are made by the v1 itself: its installer
//! (kept from Sprint 6 in `target/accept/v1-installer/`), its CLI and its
//! app, under fake `%APPDATA%` and `%LOCALAPPDATA%` folders. The v1 app only
//! writes `settings.json` when the user changes a preference, so the test
//! writes that file in the v1 format (ADR 0023, note on item 15). Then the
//! v2 installer goes over it in the same folder, and the v2 CLI and app use
//! what was left.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use serde_json::Value;

use crate::accept::Metric;
use crate::sprint06::{
    build_installer, duration_seconds, installed, key_exists, wait_until, INSTALL_TIMEOUT,
    PRODUCT_KEY,
};

/// A version installed before this one, by its own installer.
pub struct Old {
    /// The installer, set aside under `target/accept/`.
    installer: &'static str,
    /// Its SHA-256, taken when it was set aside.
    sha256: &'static str,
    /// What `ae version` of that installation says, after `ae `.
    version: &'static str,
    /// Its name in the lines of the metric.
    label: &'static str,
    id: &'static str,
    description: &'static str,
    rule: &'static str,
}

/// The v1 installer as Sprint 6 built and tested it
/// (`logs/s11-v1-installer.sha256`).
pub const V1: Old = Old {
    installer: "target/accept/v1-installer/ParecerEdit_1.0.0_x64-setup.exe",
    sha256: "c2ec26288facdd45dfe8da4a7bdeda18015e814ed17ab5937b9ff9bdcf47dc84",
    version: "1.0.0",
    label: "v1",
    id: "S11-A2",
    description: "o instalador da v2 instala sobre a v1 preservando projetos e configurações",
    rule: "regra do ADR 0023, itens 13 a 18, com a nota do item 17",
};

/// The 2.0.0 installer of Sprint 11, 29 minutes before the tag; the only
/// commit of code between them (8de1f88) touches shortcuts and settings
/// (ADR 0026, item 4; `logs/r21-v2.0-installer.sha256`).
pub const V2_0: Old = Old {
    installer: "target/accept/v2.0-installer/ParecerEdit_2.0.0_x64-setup.exe",
    sha256: "8cac3d08f49ec534b2bf366fca049ea52bc0eaabb65df4fc9326c503084f6549",
    version: "2.0.0",
    label: "2.0",
    id: "R21-A1",
    description: "o instalador desta versão instala sobre a 2.0 preservando projetos e \
                  configurações",
    rule: "regra do ADR 0026, item 4 (a do S11-A2, a partir da 2.0)",
};

/// Settings a user could change in v1, in the v1 format (the four fields of
/// its `Settings`).
fn v1_settings() -> [(&'static str, Value); 3] {
    [
        ("transcription_model", Value::from("base-q5_1")),
        ("cache_limit_gb", Value::from(7)),
        ("encoder", Value::from("libx264")),
    ]
}

/// The folders of one installation and the data folders it runs with.
struct Setup {
    target: PathBuf,
    data: PathBuf,
}

impl Setup {
    fn app(&self) -> PathBuf {
        self.target.join("pareceredit.exe")
    }

    fn ae(&self) -> PathBuf {
        self.target.join("ae.exe")
    }

    fn settings(&self) -> PathBuf {
        self.data.join("Roaming/ParecerEdit/settings.json")
    }

    fn with_data(&self, command: &mut Command) {
        command
            .env("LOCALAPPDATA", self.data.join("Local"))
            .env("APPDATA", self.data.join("Roaming"))
            .stdin(Stdio::null());
    }
}

/// Runs a CLI with the data folders of the test; Ok with its stdout, or the
/// stderr as the error.
fn run(setup: &Setup, ae: &Path, args: &[OsString]) -> Result<String> {
    let mut command = Command::new(ae);
    command.args(args);
    setup.with_data(&mut command);
    let output = command
        .output()
        .with_context(|| format!("failed to start {}", ae.display()))?;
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

fn install(setup_exe: &Path, target: &Path) -> Result<()> {
    // `/D=` must come last and unquoted (NSIS).
    let status = Command::new(setup_exe)
        .args(["/S", "/NS"])
        .arg(format!(
            "/D={}",
            target.display().to_string().replace('/', "\\")
        ))
        .stdin(Stdio::null())
        .status()
        .with_context(|| format!("failed to start {}", setup_exe.display()))?;
    if !status.success() {
        bail!("{} exited with {:?}", setup_exe.display(), status.code());
    }
    Ok(())
}

/// Opens the installed app once and waits for the line it logs on start
/// with `version`; true if it opened and kept running. The time of the log
/// file is no proof: Windows updates it only when the app closes the file.
fn open_app(setup: &Setup, version: &str) -> Result<bool> {
    let mut command = Command::new(setup.app());
    setup.with_data(&mut command);
    let mut child = command
        .spawn()
        .context("failed to start the installed app")?;
    let logs = setup.data.join("Local/ParecerEdit/logs");
    let line = format!("starting version=\"{version}\"");
    let opened = wait_until(Duration::from_secs(60), || {
        let Ok(entries) = fs::read_dir(&logs) else {
            return Ok(false);
        };
        Ok(entries
            .filter_map(Result::ok)
            .any(|entry| fs::read_to_string(entry.path()).is_ok_and(|text| text.contains(&line))))
    })?;
    let alive = child.try_wait()?.is_none();
    child.kill().ok();
    child.wait()?;
    Ok(opened && alive)
}

/// The SQLite header keeps `user_version` at byte 60, big-endian.
fn user_version(project: &Path) -> Result<u32> {
    let bytes = fs::read(project)?;
    let field = bytes
        .get(60..64)
        .context("the project file is shorter than a SQLite header")?;
    Ok(u32::from_be_bytes([field[0], field[1], field[2], field[3]]))
}

/// What must not change in the project: its operations, its revision and
/// its undo history, as the v2 library reads them.
fn snapshot(project: &Path) -> Result<String> {
    let store = ae_store::ProjectStore::open(project)?;
    Ok(format!(
        "{}\n{}\n{:?}\n{:?}",
        serde_json::to_string(&store.operations(None)?)?,
        store.revision()?,
        store.history(10_000)?,
        store.undo_state()?
    ))
}

fn sha256(path: &Path) -> Result<String> {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(fs::read(path)?);
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

/// The whole sequence, from `old`; `checks` gets one line per step, in
/// order.
fn sequence(root: &Path, dir: &Path, old: &Old, checks: &mut Vec<String>) -> Result<bool> {
    let mut pass = true;
    let mut check = |ok: bool, line: String, checks: &mut Vec<String>| {
        pass &= ok;
        checks.push(format!("{}{line}", if ok { "" } else { "FALHOU: " }));
    };

    let v1_installer = root.join(old.installer);
    let found = sha256(&v1_installer)
        .with_context(|| format!("the {} installer is not at {}", old.label, old.installer))?;
    if found != old.sha256 {
        bail!(
            "{} is not the {} installer set aside (SHA-256 {found})",
            old.installer,
            old.label
        );
    }
    let label = old.label;
    let new = env!("CARGO_PKG_VERSION");
    // Built before the v1 runs: a build failure leaves nothing installed.
    let v2_installer = build_installer(root)?;

    let setup = Setup {
        target: dir.join("instalado/ParecerEdit"),
        data: crate::sprint00::fresh_app_data(dir)?,
    };
    fs::create_dir_all(dir.join("instalado"))?;

    // 1. The v1, by the v1.
    install(&v1_installer, &setup.target)?;
    let version = run(&setup, &setup.ae(), &["version".into()])?;
    let first = version.lines().next().unwrap_or_default().trim().to_owned();
    check(
        first == format!("ae {}", old.version),
        format!("{label} instalada: {first}"),
        checks,
    );
    // Kept to try the project with the v1 after the v2 changed it.
    let v1_cli = dir.join("v1-cli/ae.exe");
    fs::create_dir_all(dir.join("v1-cli"))?;
    fs::copy(setup.ae(), &v1_cli)?;

    let opened = open_app(&setup, old.version)?;
    check(opened, format!("app da {label} abriu: {opened}"), checks);
    // The v1 app writes no settings on its own (measured: false); the file
    // in its format comes from the test (ADR 0023, note on item 15).
    let written_by_v1 = setup.settings().is_file();
    let mut settings: serde_json::Map<String, Value> = if written_by_v1 {
        serde_json::from_slice(&fs::read(setup.settings())?)?
    } else {
        serde_json::Map::new()
    };
    for (key, value) in v1_settings() {
        settings.insert(key.into(), value);
    }
    fs::create_dir_all(setup.settings().parent().context("settings folder")?)?;
    fs::write(setup.settings(), serde_json::to_vec_pretty(&settings)?)?;

    let media = dir.join("trabalho");
    fs::create_dir_all(&media)?;
    let input = media.join("fala-base.mp4");
    fs::copy(root.join("tests/fixtures/fala-base.mp4"), &input)?;
    let project = media.join(format!("projeto da {label}.autoedit"));
    run(
        &setup,
        &setup.ae(),
        &["import".into(), project.clone().into(), input.into()],
    )?;
    run(
        &setup,
        &setup.ae(),
        &[
            "process".into(),
            project.clone().into(),
            "--cuts".into(),
            "balanced".into(),
        ],
    )?;
    let v1_version = user_version(&project)?;
    // Compared on a copy: the live project is only opened by the v2 programs.
    let copy = dir.join("projeto-v1-copia.autoedit");
    fs::copy(&project, &copy)?;
    let before = snapshot(&copy)?;
    let v1_operations = before.lines().next().map_or(0, |line| {
        serde_json::from_str::<Vec<Value>>(line).map_or(0, |list| list.len())
    });
    check(
        v1_operations > 0,
        format!("projeto da {label} com {v1_operations} operações, user_version {v1_version}"),
        checks,
    );

    // 2. The v2 over it, in the same folder.
    install(&v2_installer, &setup.target)?;
    let version = run(&setup, &setup.ae(), &["version".into()])?;
    let first = version.lines().next().unwrap_or_default().trim().to_owned();
    check(
        first == format!("ae {new}") && first != format!("ae {}", old.version),
        format!("{new} instalada por cima: {first}"),
        checks,
    );
    let listed = run(
        &setup,
        &setup.ae(),
        &["operations".into(), project.clone().into()],
    )?;
    let listed = listed.lines().filter(|line| line.starts_with('{')).count();
    check(
        listed == v1_operations,
        format!("CLI da {new} abriu e listou {listed} operações"),
        checks,
    );
    let after = snapshot(&project)?;
    check(
        after == before,
        format!("operações, revisão e histórico de desfazer iguais aos da {label}"),
        checks,
    );
    let v2_version = user_version(&project)?;
    check(
        v2_version == ae_store::SCHEMA_VERSION && v1_version <= v2_version,
        format!(
            "user_version {v2_version}, o da {new} é {} (o schema não mudou: nota do item 17)",
            ae_store::SCHEMA_VERSION
        ),
        checks,
    );

    let opened = open_app(&setup, env!("CARGO_PKG_VERSION"))?;
    check(
        opened,
        format!("app da {new} abriu com as mesmas pastas: {opened}"),
        checks,
    );
    let kept: serde_json::Map<String, Value> =
        serde_json::from_slice(&fs::read(setup.settings())?)?;
    let same = v1_settings()
        .iter()
        .all(|(key, value)| kept.get(*key) == Some(value));
    let damaged = setup.settings().with_extension("json.damaged").exists();
    check(
        same && !damaged,
        format!(
            "configurações da {label} preservadas e lidas sem cópia .damaged: {} (arquivo \
             gravado pela {label} ao abrir: {written_by_v1})",
            same && !damaged
        ),
        checks,
    );

    // 3. The v2 uses the project: a v2-only operation, then an export.
    let exports = media.join("editados");
    run(
        &setup,
        &setup.ae(),
        &[
            "process".into(),
            project.clone().into(),
            "--reframe".into(),
            "9:16".into(),
            "--export".into(),
            exports.clone().into(),
            "--export-preset".into(),
            "quick_test".into(),
        ],
    )?;
    let exported = fs::read_dir(&exports)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| path.extension().is_some_and(|ext| ext == "mp4"));
    let seconds = match &exported {
        Some(path) => duration_seconds(path)?,
        None => 0.0,
    };
    check(
        seconds > 1.0,
        format!("projeto reenquadrado 9:16 e exportado pela {new}: {seconds:.1} s"),
        checks,
    );
    let operations = run(
        &setup,
        &setup.ae(),
        &["operations".into(), project.clone().into()],
    )?;
    let reframed = operations.contains("\"reframe\"");
    check(
        reframed,
        format!("reenquadramento da {new} no projeto: {reframed}"),
        checks,
    );

    // 4. Back to the v1 (note on item 17). The reframing kind was already in
    // the v1 list, so the v1 still opens that project. A kind the v1 does not
    // know, such as the brand kit, makes it refuse the project with a
    // message; the v2 still opens it.
    let v1_operations = |project: &Path| -> Result<std::process::Output> {
        let mut cli = Command::new(&v1_cli);
        cli.args([OsString::from("operations"), project.into()]);
        setup.with_data(&mut cli);
        cli.output().context("failed to start the old CLI")
    };
    let reframed_in_v1 = v1_operations(&project)?.status.success();
    checks.push(format!(
        "a {label} abre o projeto só com o reenquadramento: {reframed_in_v1}"
    ));
    // A kind the old version does not know: the brand kit for the v1, the
    // clips of a sequence for the 2.0 (ADR 0025, item 23).
    let (newer, kind) = if old.version == V1.version {
        let brands = setup.data.join("Roaming/ParecerEdit/brands");
        let kit = ae_brand::Kits::new(&brands).create("Kit da atualização")?;
        run(
            &setup,
            &setup.ae(),
            &[
                "brand".into(),
                "apply".into(),
                project.clone().into(),
                "1".into(),
                kit.id.clone().into(),
                "--brands".into(),
                brands.into(),
            ],
        )?;
        ("o kit de marca", "\"brand\"")
    } else {
        run(
            &setup,
            &setup.ae(),
            &["sequence".into(), project.clone().into(), "assemble".into()],
        )?;
        ("uma sequência", "\"clip\"")
    };
    let with_kit = run(
        &setup,
        &setup.ae(),
        &["operations".into(), project.clone().into()],
    )?;
    let refused = v1_operations(&project)?;
    let message = String::from_utf8_lossy(&refused.stderr).trim().to_owned();
    let still = run(
        &setup,
        &setup.ae(),
        &["operations".into(), project.clone().into()],
    )?;
    check(
        with_kit.contains(kind)
            && !refused.status.success()
            && !message.is_empty()
            && still == with_kit,
        format!(
            "com {newer}, a {label} recusa o projeto com a mensagem \"{}\" e a {new} \
             continua abrindo",
            message.lines().last().unwrap_or_default()
        ),
        checks,
    );

    // 5. Away, through its own uninstaller only.
    let app = setup.app();
    let status = Command::new(setup.target.join("uninstall.exe"))
        .arg("/S")
        .stdin(Stdio::null())
        .status()
        .context("failed to start the uninstaller")?;
    let removed = wait_until(INSTALL_TIMEOUT, || {
        Ok(!installed()? && !app.exists() && !key_exists(PRODUCT_KEY)?)
    })?;
    check(
        status.success() && removed,
        format!("desinstalado: {removed}"),
        checks,
    );
    Ok(pass)
}

/// The upgrade from `old` as a metric (S11-A2 from the v1, R21-A1 from the
/// 2.0). Refuses to run where ParecerEdit is really installed (ADR 0023,
/// item 18): the test would replace that installation.
pub fn metric(root: &Path, old: &Old) -> Result<Metric> {
    if installed()? {
        bail!("ParecerEdit is installed on this machine: the test would replace that installation");
    }
    let dir = if old.id == V1.id {
        root.join("target/accept/sprint11/atualizacao")
    } else {
        root.join(format!("target/accept/atualizacao-{}", old.label))
    };
    if dir.exists() {
        fs::remove_dir_all(&dir)?;
    }
    fs::create_dir_all(&dir)?;
    let mut checks = Vec::new();
    let result = sequence(root, &dir, old, &mut checks);
    // Whatever failed, nothing stays installed.
    let uninstaller = dir.join("instalado/ParecerEdit/uninstall.exe");
    if installed()? && uninstaller.is_file() {
        Command::new(&uninstaller)
            .arg("/S")
            .stdin(Stdio::null())
            .status()
            .ok();
        wait_until(INSTALL_TIMEOUT, || Ok(!installed()?))?;
    }
    let pass = match result {
        Ok(pass) => pass,
        Err(error) => {
            checks.push(format!("erro: {error:#}"));
            false
        }
    };
    Ok(Metric {
        id: old.id.into(),
        description: old.description.into(),
        value: if pass { 1.0 } else { 0.0 },
        unit: "pass".into(),
        target: "= 1".into(),
        pass,
        note: Some(format!(
            "{}; instalador da {} SHA-256 {}; {}",
            old.rule,
            old.label,
            old.sha256,
            checks.join("; ")
        )),
    })
}

/// `cargo xtask upgrade --from 2.0`: the upgrade from the 2.0 to this
/// version, outside any sprint (ADR 0026, item 4). Prints the metric and
/// fails when it does not pass.
pub fn run_from(root: &Path, from: &str) -> Result<()> {
    let old = match from {
        "1.0" => &V1,
        "2.0" => &V2_0,
        other => bail!("unknown version to upgrade from: {other} (1.0 or 2.0)"),
    };
    let metric = metric(root, old)?;
    println!(
        "[{}] {}: {}",
        if metric.pass { "ok  " } else { "FAIL" },
        metric.id,
        metric.note.as_deref().unwrap_or_default()
    );
    if !metric.pass {
        bail!("the upgrade from {from} failed");
    }
    Ok(())
}
