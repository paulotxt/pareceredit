//! `cargo xtask doctor`: prints the environment and hardware profile and
//! writes it to docs/ambiente.md. The acceptance metrics are measured on the
//! machine described by this file.

use std::fmt::Write as _;
use std::fs;
use std::process::Command;

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::util::{capture, first_line, powershell, repo_root, shim};

const ENCODERS: &[&str] = &[
    "h264_nvenc",
    "h264_qsv",
    "h264_amf",
    "h264_mf",
    "hevc_nvenc",
    "hevc_qsv",
    "hevc_amf",
    "hevc_mf",
    "libopenh264",
    "libx264",
    "libx265",
];

const FILTERS: &[&str] = &[
    "zscale",
    "tonemap",
    "libplacebo",
    "scdet",
    "ebur128",
    "loudnorm",
];

const SYSTEM_QUERY: &str = r#"
$os = Get-CimInstance Win32_OperatingSystem
$cpu = Get-CimInstance Win32_Processor | Select-Object -First 1
$gpus = @(Get-CimInstance Win32_VideoController | ForEach-Object {
    @{ name = $_.Name; adapter_ram_gb = [math]::Round($_.AdapterRAM / 1GB, 1); driver = $_.DriverVersion }
})
$disks = @(Get-PSDrive -PSProvider FileSystem | Where-Object { $_.Free -ne $null } | ForEach-Object {
    @{ name = $_.Name; free_gb = [math]::Round($_.Free / 1GB, 1); total_gb = [math]::Round(($_.Free + $_.Used) / 1GB, 1) }
})
Add-Type -AssemblyName System.Speech
$sapi = @((New-Object System.Speech.Synthesis.SpeechSynthesizer).GetInstalledVoices() | ForEach-Object {
    "$($_.VoiceInfo.Name) ($($_.VoiceInfo.Culture))"
})
$onecore = @(Get-ChildItem 'HKLM:\SOFTWARE\Microsoft\Speech_OneCore\Voices\Tokens' | ForEach-Object { $_.PSChildName })
$vsWhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$msvc = if (Test-Path $vsWhere) {
    (& $vsWhere -all -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property displayName | Select-Object -First 1)
} else { $null }
@{
    os = "$($os.Caption) $($os.Version)"
    cpu = $cpu.Name.Trim()
    cores = $cpu.NumberOfCores
    threads = $cpu.NumberOfLogicalProcessors
    ram_gb = [math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB, 1)
    gpus = $gpus
    disks = $disks
    onedrive = $env:OneDrive
    documents = [Environment]::GetFolderPath('MyDocuments')
    videos = [Environment]::GetFolderPath('MyVideos')
    sapi_voices = $sapi
    onecore_voices = $onecore
    msvc = $msvc
    vulkan_sdk = [Environment]::GetEnvironmentVariable('VULKAN_SDK', 'Machine')
    vulkan_runtime = (Test-Path "$env:WINDIR\System32\vulkan-1.dll")
    libclang = (Test-Path 'C:\Program Files\LLVM\bin\libclang.dll')
    long_paths = ((Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\FileSystem').LongPathsEnabled -eq 1)
    webview2 = (Get-ItemProperty 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}').pv
} | ConvertTo-Json -Depth 4 -Compress
"#;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Gpu {
    name: String,
    adapter_ram_gb: f64,
    driver: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Disk {
    name: String,
    free_gb: f64,
    total_gb: f64,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct System {
    os: String,
    cpu: String,
    cores: u32,
    threads: u32,
    ram_gb: f64,
    gpus: Vec<Gpu>,
    disks: Vec<Disk>,
    onedrive: Option<String>,
    documents: String,
    videos: String,
    sapi_voices: Vec<String>,
    onecore_voices: Vec<String>,
    msvc: Option<String>,
    vulkan_sdk: Option<String>,
    vulkan_runtime: bool,
    libclang: bool,
    long_paths: bool,
    webview2: Option<String>,
}

fn tool(program: &str, args: &[&str]) -> String {
    first_line(program, args).unwrap_or_else(|| "AUSENTE".to_owned())
}

fn shim_tool(program: &str) -> String {
    let mut command = shim(program);
    command.arg("--version");
    capture(command)
        .and_then(|text| {
            text.lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "AUSENTE".to_owned())
}

/// Names from `wanted` that appear as a whole token in an ffmpeg listing.
fn present<'a>(listing: &str, wanted: &[&'a str]) -> (Vec<&'a str>, Vec<&'a str>) {
    let tokens: Vec<&str> = listing.split_whitespace().collect();
    wanted.iter().partition(|name| tokens.contains(name))
}

fn ffmpeg_listing(flag: &str) -> String {
    let mut command = Command::new("ffmpeg");
    command.args(["-hide_banner", flag]);
    capture(command).unwrap_or_default()
}

fn yes_no(value: bool) -> &'static str {
    if value {
        "sim"
    } else {
        "não"
    }
}

fn is_inside(path: &str, parent: Option<&str>) -> bool {
    match parent {
        Some(parent) if !parent.is_empty() => {
            path.to_lowercase().starts_with(&parent.to_lowercase())
        }
        _ => false,
    }
}

/// Transcription model profile from ESPECIFICACAO §9.2. Integrated GPUs share
/// system memory, so only a dedicated adapter with 6 GB or more counts as a
/// large GPU.
fn transcription_profile(system: &System) -> &'static str {
    let dedicated_vram = system
        .gpus
        .iter()
        .filter(|gpu| {
            let name = gpu.name.to_lowercase();
            name.contains("nvidia") || name.contains("radeon rx") || name.contains("arc")
        })
        .map(|gpu| gpu.adapter_ram_gb)
        .fold(0.0, f64::max);
    if dedicated_vram >= 3.9 {
        "GPU dedicada: large-v3-turbo q5_0"
    } else if system.cores >= 8 {
        "CPU forte: medium ou small quantizado"
    } else {
        "CPU comum: small quantizado (large-v3-turbo opcional, mais lento)"
    }
}

fn render(system: &System) -> Result<String> {
    let root = repo_root();
    let root_text = root.to_string_lossy().into_owned();
    let encoders = ffmpeg_listing("-encoders");
    let filters = ffmpeg_listing("-filters");
    let (enc_ok, enc_missing) = present(&encoders, ENCODERS);
    let (fil_ok, fil_missing) = present(&filters, FILTERS);
    let targets = capture({
        let mut command = Command::new("rustup");
        command.args(["target", "list", "--installed"]);
        command
    })
    .map(|text| text.split_whitespace().collect::<Vec<_>>().join(", "))
    .unwrap_or_else(|| "AUSENTE".to_owned());
    let gh_auth = Command::new("gh")
        .args(["auth", "status"])
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false);

    let mut md = String::new();
    writeln!(md, "# Ambiente de desenvolvimento\n")?;
    writeln!(
        md,
        "> Gerado por `cargo xtask doctor`. Não edite à mão: rode o comando de novo.\n"
    )?;
    writeln!(md, "## Ferramentas\n")?;
    writeln!(md, "| Item | Valor |\n|---|---|")?;
    let rows = [
        ("Windows", system.os.clone()),
        ("Claude Code", shim_tool("claude")),
        ("Git", tool("git", &["--version"])),
        ("rustup", tool("rustup", &["--version"])),
        ("rustc", tool("rustc", &["--version"])),
        ("cargo", tool("cargo", &["--version"])),
        ("Targets Rust", targets),
        ("cargo-deny", tool("cargo-deny", &["--version"])),
        (
            "MSVC Build Tools",
            system.msvc.clone().unwrap_or_else(|| "AUSENTE".to_owned()),
        ),
        ("Node", tool("node", &["--version"])),
        ("pnpm", shim_tool("pnpm")),
        ("CMake", tool("cmake", &["--version"])),
        (
            "libclang (C:\\Program Files\\LLVM\\bin)",
            yes_no(system.libclang).to_owned(),
        ),
        ("Vulkan runtime", yes_no(system.vulkan_runtime).to_owned()),
        (
            "Vulkan SDK",
            system
                .vulkan_sdk
                .clone()
                .unwrap_or_else(|| "AUSENTE".to_owned()),
        ),
        (
            "WebView2",
            system
                .webview2
                .clone()
                .unwrap_or_else(|| "AUSENTE".to_owned()),
        ),
        ("Caminhos longos", yes_no(system.long_paths).to_owned()),
        ("GitHub CLI", tool("gh", &["--version"])),
        ("GitHub CLI autenticado", yes_no(gh_auth).to_owned()),
    ];
    for (name, value) in rows {
        writeln!(md, "| {name} | {value} |")?;
    }

    writeln!(md, "\n## FFmpeg\n")?;
    writeln!(md, "- ffmpeg: {}", tool("ffmpeg", &["-version"]))?;
    writeln!(md, "- ffprobe: {}", tool("ffprobe", &["-version"]))?;
    writeln!(md, "- Encoders presentes no build: {}", enc_ok.join(", "))?;
    writeln!(md, "- Encoders ausentes: {}", enc_missing.join(", "))?;
    writeln!(md, "- Filtros presentes: {}", fil_ok.join(", "))?;
    writeln!(md, "- Filtros ausentes: {}", fil_missing.join(", "))?;
    writeln!(
        md,
        "- Um encoder presente no build só funciona se houver o hardware correspondente."
    )?;

    writeln!(md, "\n## Hardware\n")?;
    writeln!(md, "| Item | Valor |\n|---|---|")?;
    writeln!(
        md,
        "| CPU | {} ({} núcleos / {} threads) |",
        system.cpu, system.cores, system.threads
    )?;
    writeln!(md, "| RAM | {} GB |", system.ram_gb)?;
    for gpu in &system.gpus {
        writeln!(
            md,
            "| GPU | {} (AdapterRAM {} GB, driver {}) |",
            gpu.name,
            gpu.adapter_ram_gb,
            gpu.driver.as_deref().unwrap_or("?")
        )?;
    }
    for disk in &system.disks {
        writeln!(
            md,
            "| Disco {}: | {} GB livres de {} GB |",
            disk.name, disk.free_gb, disk.total_gb
        )?;
    }
    writeln!(
        md,
        "| Perfil de transcrição | {} |",
        transcription_profile(system)
    )?;

    writeln!(md, "\n## Pastas\n")?;
    writeln!(md, "- Projeto: `{root_text}`")?;
    writeln!(
        md,
        "- Projeto dentro do OneDrive: {}",
        yes_no(is_inside(&root_text, system.onedrive.as_deref()))
    )?;
    writeln!(
        md,
        "- OneDrive: `{}`",
        system.onedrive.as_deref().unwrap_or("não configurado")
    )?;
    writeln!(
        md,
        "- Documentos: `{}` (no OneDrive: {})",
        system.documents,
        yes_no(is_inside(&system.documents, system.onedrive.as_deref()))
    )?;
    writeln!(
        md,
        "- Vídeos: `{}` (no OneDrive: {})",
        system.videos,
        yes_no(is_inside(&system.videos, system.onedrive.as_deref()))
    )?;

    writeln!(md, "\n## Vozes de TTS\n")?;
    writeln!(md, "- System.Speech: {}", system.sapi_voices.join(", "))?;
    writeln!(
        md,
        "- Windows.Media.SpeechSynthesis: {}",
        system.onecore_voices.join(", ")
    )?;
    Ok(md)
}

/// Queries this machine and renders the profile as Markdown.
fn report() -> Result<String> {
    let json = powershell(SYSTEM_QUERY)?;
    let system: System =
        serde_json::from_str(json.trim()).context("failed to parse the system query output")?;
    render(&system)
}

pub fn run() -> Result<()> {
    let markdown = report()?;
    print!("{markdown}");
    let path = repo_root().join("docs/ambiente.md");
    fs::write(&path, &markdown).with_context(|| format!("failed to write {}", path.display()))?;
    println!("\nperfil gravado em {}", path.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::report;

    /// Criterion S0-A1: the profile covers tools, FFmpeg, hardware, folders
    /// and TTS voices of the machine it runs on.
    #[test]
    fn report_covers_environment_and_hardware() {
        let markdown = report().unwrap();
        for section in [
            "## Ferramentas",
            "## FFmpeg",
            "## Hardware",
            "## Pastas",
            "## Vozes de TTS",
        ] {
            assert!(markdown.contains(section), "missing section {section}");
        }
        for row in [
            "| rustc |",
            "| Node |",
            "| CPU |",
            "| RAM |",
            "| GPU |",
            "Perfil de transcrição",
        ] {
            assert!(markdown.contains(row), "missing row {row}");
        }
        assert!(
            markdown.contains("| rustc | rustc "),
            "rustc version was not detected"
        );
    }
}
