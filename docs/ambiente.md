# Ambiente de desenvolvimento

Diagnóstico da Fase 0, feito em 2026-12-09. A coluna "Antes" é a primeira medição; "Depois" é a repetição após `scripts/preparar-ambiente.ps1` (log em `logs/preparar-ambiente.log`).

## Ferramentas

| Item | Antes | Depois |
|---|---|---|
| Windows | 10 Pro 10.0.19045 | igual |
| Claude Code | 2.1.340 | igual |
| Git | 2.56.1 | igual; `core.longpaths` ligado no repositório |
| rustup | ausente | 1.29.3 |
| Rust (rustc / cargo) | ausente | 1.100.1, toolchain `stable-x86_64-pc-windows-msvc` |
| Target `wasm32-unknown-unknown` | ausente | instalado |
| rustfmt / clippy | ausentes | instalados |
| MSVC Build Tools | ausente | Ferramentas de Build do Visual Studio 2022 (workload C++) |
| Node | v26.13.1 (npm 12.2.3) | igual |
| pnpm | ausente | 12.28.0 |
| CMake | ausente | 4.4.4 |
| LLVM / libclang | ausente | `C:\Program Files\LLVM\bin\libclang.dll` presente; `clang` não está no PATH |
| Vulkan | só o runtime (`vulkan-1.dll`) | SDK 1.4.363.0 em `C:\VulkanSDK\1.4.363.0` (`VULKAN_SDK` definido) |
| WebView2 | 158.0.4370.61 | igual |
| Caminhos longos (`LongPathsEnabled`) | 0 | 1 |
| GitHub CLI | 2.106.0, não autenticado | 2.106.0, não autenticado |

Observações:

- `clang` fora do PATH: os builds que usam bindgen precisam de `LIBCLANG_PATH=C:\Program Files\LLVM\bin`. Definir na configuração do Cargo do projeto na Sprint 0.
- Um terminal aberto antes da instalação não enxerga `cargo`, `cmake` nem `pnpm` até ser reaberto.

## FFmpeg

- `ffmpeg` e `ffprobe` 9.1, full build de gyan.dev (GPL, com libx264 e libx265). Serve só para desenvolvimento; a distribuição usa um build LGPL (ESPECIFICACAO §14).
- Encoders presentes no build: `h264_nvenc`, `h264_qsv`, `h264_amf`, `h264_mf`, `hevc_nvenc`, `hevc_qsv`, `hevc_amf`, `hevc_mf`, `libx264`, `libx265`.
- Encoder ausente: `libopenh264`.
- Filtros presentes: `zscale`, `tonemap`, `libplacebo`, `scdet`, `ebur128`, `loudnorm`.
- Estar no build não significa funcionar: nesta máquina só QSV e Media Foundation têm hardware por trás. NVENC e AMF não são testáveis aqui.

## Hardware

| Item | Valor |
|---|---|
| CPU | Intel Core i7-1165G7, 2,80 GHz, 4 núcleos / 8 threads |
| RAM | 15,7 GB |
| GPU | Intel Iris Xe Graphics (integrada, memória compartilhada), driver 32.0.101.7088 |
| Disco C: | 449,1 GB livres de 951,9 GB |

Não há GPU NVIDIA nem AMD. As metas de desempenho da ESPECIFICACAO §12 que este hardware não alcançar são ajustadas por ADR com a medição real.

## Pastas

- Projeto: `C:\dev\pareceredit`, fora do OneDrive.
- OneDrive: `C:\Users\User\OneDrive`. As pastas Documentos (`C:\Users\User\Documents`) e Vídeos (`C:\Users\User\Videos`) não estão redirecionadas para ele.

## Vozes de TTS pt-BR

- System.Speech: Microsoft Maria Desktop (pt-BR).
- Windows.Media.SpeechSynthesis (OneCore): Maria e Daniel (pt-BR).
