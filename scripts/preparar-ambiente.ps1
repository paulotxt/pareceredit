#Requires -RunAsAdministrator
<#
  AutoEdit Studio - preparo do ambiente Windows (rode UMA vez, antes da Fase 0)

  Como usar:
    1. Abra o PowerShell como Administrador (com o MESMO usuario que vai usar o Claude Code).
    2. Libere scripts so nesta janela:
         Set-ExecutionPolicy -Scope Process -ExecutionPolicy RemoteSigned
    3. Rode:
         .\scripts\preparar-ambiente.ps1
    4. Feche e abra o terminal de novo para o PATH atualizar.

  O que ele instala (via winget): Git, rustup, Visual Studio 2022 Build Tools (C++),
  Node.js LTS, pnpm, CMake, LLVM (libclang), FFmpeg (build completo, so para desenvolvimento),
  GitHub CLI e, opcionalmente, o Vulkan SDK.
  O que ele configura: toolchain Rust MSVC + target wasm32, caminhos longos no Windows e no Git,
  e a politica de execucao de scripts do seu usuario (RemoteSigned).
#>

param(
    [switch]$SemVulkan   # use -SemVulkan se nao quiser transcricao na GPU via Vulkan
)

$ErrorActionPreference = 'Continue'

function Instalar([string]$Id, [string[]]$Extra = @()) {
    Write-Host "`n==> $Id" -ForegroundColor Cyan
    $wingetArgs = @('install', '--id', $Id, '--exact', '--silent',
              '--accept-source-agreements', '--accept-package-agreements') + $Extra
    & winget @wingetArgs
    if ($LASTEXITCODE -ne 0) {
        Write-Host "    (winget retornou $LASTEXITCODE - pode ser que ja esteja instalado; confira acima)" -ForegroundColor Yellow
    }
}

if (-not (Get-Command winget -ErrorAction SilentlyContinue)) {
    Write-Error 'winget nao encontrado. Instale o "App Installer" pela Microsoft Store e rode de novo.'
    exit 1
}

Instalar 'Git.Git'
Instalar 'Rustlang.Rustup'
Instalar 'Microsoft.VisualStudio.2022.BuildTools' @('--override', '--wait --quiet --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended')
Instalar 'OpenJS.NodeJS.LTS'
Instalar 'Kitware.CMake'
Instalar 'LLVM.LLVM'
Instalar 'Gyan.FFmpeg'
Instalar 'GitHub.cli'
if (-not $SemVulkan) { Instalar 'KhronosGroup.VulkanSDK' }

# Atualiza o PATH desta janela
$env:Path = [Environment]::GetEnvironmentVariable('Path', 'Machine') + ';' + [Environment]::GetEnvironmentVariable('Path', 'User')

Write-Host "`n==> Rust: toolchain MSVC e target wasm32" -ForegroundColor Cyan
& rustup default stable-x86_64-pc-windows-msvc
& rustup target add wasm32-unknown-unknown
& rustup component add rustfmt clippy

Write-Host "`n==> pnpm" -ForegroundColor Cyan
& npm install -g pnpm

Write-Host "`n==> Caminhos longos (Windows e Git)" -ForegroundColor Cyan
New-ItemProperty -Path 'HKLM:\SYSTEM\CurrentControlSet\Control\FileSystem' -Name 'LongPathsEnabled' -Value 1 -PropertyType DWORD -Force | Out-Null
& git config --system core.longpaths true

Write-Host "`n==> Politica de scripts do seu usuario: RemoteSigned" -ForegroundColor Cyan
Set-ExecutionPolicy -Scope CurrentUser -ExecutionPolicy RemoteSigned -Force

Write-Host "`n==> Versoes instaladas" -ForegroundColor Cyan
foreach ($c in @('git --version', 'rustc --version', 'cargo --version', 'node --version', 'pnpm --version',
                 'cmake --version', 'clang --version', 'ffmpeg -version', 'gh --version')) {
    try { Write-Host ("  " + (Invoke-Expression $c | Select-Object -First 1)) } catch { Write-Host "  FALTANDO: $c" -ForegroundColor Red }
}

Write-Host @"

Pronto. Ainda falta fazer a mao:
  1. Voz pt-BR para as fixtures de teste:
     Configuracoes > Hora e idioma > Fala > Gerenciar vozes > Adicionar vozes > Portugues (Brasil).
  2. Se quiser GitHub: rode 'gh auth login' num terminal normal.
  3. Desative a suspensao do computador enquanto o agente trabalha:
     Configuracoes > Sistema > Energia > Tela e suspensao > Nunca (na tomada).
  4. Feche este terminal e abra outro antes de iniciar o Claude Code.
"@ -ForegroundColor Green
