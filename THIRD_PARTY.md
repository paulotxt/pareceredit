# Componentes de terceiros

Este arquivo lista as dependências diretas e os assets do ParecerEdit, com a licença de cada um. As dependências transitivas são verificadas a cada `cargo xtask verify`:

- Rust: `cargo deny check`, com a lista de licenças aceitas em `deny.toml`;
- npm: `apps/desktop/scripts/check-licenses.mjs`, para as dependências de produção.

O produto será vendido, então só entram licenças compatíveis com distribuição comercial (`docs/DECISOES.md`, resposta 1).

## Rust

| Componente | Uso | Licença |
|---|---|---|
| Tauri, tauri-build | shell desktop | MIT ou Apache-2.0 |
| tauri-specta, specta, specta-typescript | bindings TypeScript dos comandos | MIT |
| whisper-rs | bindings do whisper.cpp | Unlicense |
| whisper.cpp, ggml (compilados pelo whisper-rs-sys) | transcrição | MIT |
| cosmic-text (com HarfRust, swash, fontdb) | shaping, layout e rasterização das legendas | MIT ou Apache-2.0 |
| serde, serde_json, thiserror, anyhow | serialização e erros | MIT ou Apache-2.0 |
| windows-sys, windows | Job Object do Windows; memória e GPU da máquina, para escolher o modelo de transcrição | MIT ou Apache-2.0 |
| ureq (com native-tls e schannel) | download dos modelos, pelo TLS do Windows | MIT ou Apache-2.0 |
| sha2 | conferência do SHA-256 dos modelos baixados ou importados | MIT ou Apache-2.0 |
| blake3 | hash das fixtures (só no `xtask`) | CC0-1.0 ou Apache-2.0 |
| tract-onnx | inferência ONNX em Rust puro, para o VAD | MIT ou Apache-2.0 |
| rusqlite (com SQLite embutido) | arquivo de projeto | MIT; SQLite em domínio público |
| proptest | testes (só em desenvolvimento) | MIT ou Apache-2.0 |

## JavaScript

| Componente | Uso | Licença |
|---|---|---|
| React, React DOM | interface | MIT |
| Zustand | estado da interface | MIT |
| i18next, react-i18next | textos | MIT |
| Tailwind CSS | estilos | MIT |
| Radix UI (`@radix-ui/react-slot`), class-variance-authority, clsx, tailwind-merge | base dos componentes no padrão shadcn/ui | MIT e Apache-2.0 |
| Lucide | ícones | ISC |
| `@tauri-apps/api` | ponte com o Rust | MIT ou Apache-2.0 |
| Inter (`@fontsource-variable/inter`) | fonte da interface | OFL-1.1 |
| JetBrains Mono (`@fontsource-variable/jetbrains-mono`) | fonte de timecodes | OFL-1.1 |

## Assets

| Asset | Origem | Licença |
|---|---|---|
| `assets/fonts/Poppins-{Regular,SemiBold,Bold,ExtraBold}.ttf` | github.com/google/fonts, `ofl/poppins` | OFL-1.1 (texto em `assets/fonts/Poppins-OFL.txt`) |
| `assets/fonts/Anton-Regular.ttf` | github.com/google/fonts, `ofl/anton` | OFL-1.1 (texto em `assets/fonts/Anton-OFL.txt`) |
| `assets/fonts/DMSerifDisplay-Regular.ttf` | github.com/google/fonts, `ofl/dmserifdisplay` | OFL-1.1 (texto em `assets/fonts/DMSerifDisplay-OFL.txt`) |
| Ícone do app (`apps/desktop/app-icon.png` e derivados) | gerado neste projeto | próprio |

## Modelos de IA

Os modelos do Whisper são baixados sob demanda e não ficam no repositório; a lista com URL e SHA-256 está em `crates/ae-transcribe/models.json`. Os modelos do VAD e da redução de ruído vão embutidos. `crates/ae-audio/src/denoise.rs` é um porte de `libDF/src/tract.rs` do DeepFilterNet 0.5.6 (Hendrik Schröter, MIT ou Apache-2.0) para o tract 0.23.

| Modelo | Origem | Licença |
|---|---|---|
| Whisper `small`, `base` e `large-v3-turbo` quantizados (formato ggml) | huggingface.co/ggerganov/whisper.cpp | MIT |
| Silero VAD v5, exportação de 16 kHz (`crates/ae-analysis/models/silero_vad_16k_op15.onnx`), embutido no binário e versionado no repositório (ADR 0011) | github.com/snakers4/silero-vad | MIT |
| DeepFilterNet3 (`crates/ae-audio/models/deepfilternet3/`: `enc.onnx`, `erb_dec.onnx`, `df_dec.onnx`, `config.ini`), extraído de `models/DeepFilterNet3_onnx.tar.gz` no commit 978576a (SHA-256 do arquivo `c94d91f70911001c946e0fabb4aa9adc37045f45a03b56008cb0c8244cb63616`; dos extraídos, em `SHA256SUMS`), embutido no binário e versionado no repositório (ADR 0015) | github.com/Rikorose/DeepFilterNet | MIT ou Apache-2.0 |

## FFmpeg

- **Desenvolvimento:** FFmpeg 9.1 "full build" (gyan.dev), que é **GPL** e inclui x264 e x265. É usado só na máquina de desenvolvimento e **não pode ser distribuído com o produto**.
- **Distribuição:** o instalador levará um build **LGPL** (sem x264 e x265), usando os codificadores do sistema e de hardware. A troca acontece na Sprint 6.

## Pendências e riscos

- **SnowUI Design System** (referência da identidade visual): a licença para uso em produto vendido não foi conferida. Bloqueio B2 em `docs/BLOQUEIOS.md`. O produto não inclui arquivos do SnowUI; usa as cores e proporções como referência.
- **Patentes de H.264, HEVC e AAC:** a codificação nesses formatos pode exigir licenças de patente, conforme o país e o volume de vendas. Consulte um advogado antes de vender.
