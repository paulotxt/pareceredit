//! The full list of third-party packages that ship with the app, in
//! `THIRD_PARTY.md` (S6-A4). `cargo xtask licenses` writes it from the
//! dependency graph; `--check` fails when the file does not list every one
//! of them with its licence, so the list cannot go stale.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{bail, Context, Result};
use serde_json::Value;

const START: &str = "<!-- dependencias:inicio -->";
const END: &str = "<!-- dependencias:fim -->";
/// The crates whose builds ship: the app and the command line.
const SHIPPED: [&str; 2] = ["pareceredit-desktop", "ae-cli"];
const TARGET: &str = "x86_64-pc-windows-msvc";

/// A package that ships, as `name version` with its licence.
type Packages = BTreeMap<(String, String), String>;

/// The crates linked into the shipped binaries (normal dependencies only:
/// build scripts and tests do not ship), without the crates of this
/// workspace.
fn rust_packages(root: &Path) -> Result<Packages> {
    let mut command = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    command.args([
        "tree", "--quiet", "-e", "normal", "--prefix", "none", "--target", TARGET,
    ]);
    for package in SHIPPED {
        command.args(["-p", package]);
    }
    let output = command
        .args(["-f", "{p}|{l}"])
        .current_dir(root)
        .stdin(Stdio::null())
        .output()
        .context("failed to run cargo tree")?;
    if !output.status.success() {
        bail!(
            "cargo tree: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    let mut packages = Packages::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let Some((package, license)) = line.split_once('|') else {
            continue;
        };
        // "name v1.2.3", "name v1.2.3 (C:\...)" for this workspace, and a
        // trailing "(*)" for a package already listed above.
        let package = package.trim_end_matches(" (*)");
        let mut parts = package.split_whitespace();
        let (Some(name), Some(version)) = (parts.next(), parts.next()) else {
            continue;
        };
        let local = parts.next().is_some_and(|rest| rest.starts_with('('));
        if local {
            continue;
        }
        let license = license.trim_end_matches(" (*)").trim();
        packages.insert(
            (name.to_owned(), version.trim_start_matches('v').to_owned()),
            if license.is_empty() {
                "ver o arquivo de licença do pacote".to_owned()
            } else {
                license.to_owned()
            },
        );
    }
    if packages.is_empty() {
        bail!("cargo tree listed no package");
    }
    Ok(packages)
}

/// The production npm packages of the interface, direct and transitive.
fn npm_packages(root: &Path) -> Result<Packages> {
    let output = crate::util::shim("pnpm")
        .args(["-C", "apps/desktop", "licenses", "list", "--prod", "--json"])
        .current_dir(root)
        .stdin(Stdio::null())
        .output()
        .context("failed to run pnpm")?;
    if !output.status.success() {
        bail!(
            "pnpm licenses: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    let by_license: BTreeMap<String, Vec<Value>> =
        serde_json::from_slice(&output.stdout).context("the output of pnpm licenses list")?;
    let mut packages = Packages::new();
    for (license, list) in by_license {
        for package in list {
            let name = package["name"]
                .as_str()
                .context("a package without a name")?;
            let versions = package["versions"]
                .as_array()
                .context("a package without versions")?;
            for version in versions {
                let version = version.as_str().context("a version that is not text")?;
                packages.insert((name.to_owned(), version.to_owned()), license.clone());
            }
        }
    }
    if packages.is_empty() {
        bail!("pnpm listed no production package");
    }
    Ok(packages)
}

fn table(packages: &Packages) -> String {
    let mut text = String::from("| Pacote | Versão | Licença |\n|---|---|---|\n");
    for ((name, version), license) in packages {
        text.push_str(&format!("| {name} | {version} | {license} |\n"));
    }
    text
}

/// The generated block, markers included.
fn block(rust: &Packages, npm: &Packages) -> String {
    format!(
        "{START}\n\
         Gerado por `cargo xtask licenses` a partir do grafo de dependências; o \
         `cargo xtask verify` falha se esta lista não cobrir todos os pacotes.\n\n\
         ### Crates Rust ({} pacotes, alvo {TARGET}, só o que entra nos binários)\n\n{}\n\
         ### Pacotes npm de produção ({} pacotes)\n\n{}{END}",
        rust.len(),
        table(rust),
        npm.len(),
        table(npm)
    )
}

/// Packages in the graph and how many of them `THIRD_PARTY.md` lists with
/// the same licence.
pub(crate) struct Coverage {
    pub(crate) total: usize,
    pub(crate) listed: usize,
    pub(crate) missing: Vec<String>,
}

pub(crate) fn coverage(root: &Path) -> Result<Coverage> {
    let file = fs::read_to_string(root.join("THIRD_PARTY.md"))?;
    let mut total = 0;
    let mut missing = Vec::new();
    for packages in [rust_packages(root)?, npm_packages(root)?] {
        for ((name, version), license) in &packages {
            total += 1;
            if !file.contains(&format!("| {name} | {version} | {license} |")) {
                missing.push(format!("{name} {version} ({license})"));
            }
        }
    }
    Ok(Coverage {
        total,
        listed: total - missing.len(),
        missing,
    })
}

/// `cargo xtask licenses [--check]`.
pub fn run(root: &Path, check: bool) -> Result<()> {
    if check {
        let coverage = coverage(root)?;
        if !coverage.missing.is_empty() {
            bail!(
                "THIRD_PARTY.md lists {} of {} packages; run `cargo xtask licenses`. Missing: {}",
                coverage.listed,
                coverage.total,
                coverage.missing.join(", ")
            );
        }
        println!("THIRD_PARTY.md lists all {} packages", coverage.total);
        return Ok(());
    }
    let path = root.join("THIRD_PARTY.md");
    let file = fs::read_to_string(&path)?;
    let generated = block(&rust_packages(root)?, &npm_packages(root)?);
    let updated = match (file.find(START), file.find(END)) {
        (Some(start), Some(end)) if start < end => {
            format!("{}{generated}{}", &file[..start], &file[end + END.len()..])
        }
        _ => format!(
            "{}\n\n## Lista completa dos pacotes\n\n{generated}\n",
            file.trim_end()
        ),
    };
    fs::write(&path, updated)?;
    println!("THIRD_PARTY.md updated");
    Ok(())
}
