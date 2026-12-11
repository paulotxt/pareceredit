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

## Lista completa dos pacotes

<!-- dependencias:inicio -->
Gerado por `cargo xtask licenses` a partir do grafo de dependências; o `cargo xtask verify` falha se esta lista não cobrir todos os pacotes.

### Crates Rust (334 pacotes, alvo x86_64-pc-windows-msvc, só o que entra nos binários)

| Pacote | Versão | Licença |
|---|---|---|
| adler2 | 2.0.1 | 0BSD OR MIT OR Apache-2.0 |
| aho-corasick | 1.1.5 | Unlicense OR MIT |
| alloc-no-stdlib | 3.0.0 | BSD-3-Clause |
| alloc-stdlib | 0.3.0 | BSD-3-Clause |
| anyhow | 1.0.105 | MIT OR Apache-2.0 |
| anymap3 | 1.1.0 | BlueOak-1.0.0 OR MIT OR Apache-2.0 |
| arrayvec | 0.7.9 | MIT OR Apache-2.0 |
| atomic-waker | 1.1.2 | Apache-2.0 OR MIT |
| base64 | 0.23.1 | MIT OR Apache-2.0 |
| base64ct | 1.8.3 | Apache-2.0 OR MIT |
| bit-set | 0.11.1 | Apache-2.0 OR MIT |
| bit-vec | 0.10.2 | Apache-2.0 OR MIT |
| bitflags | 2.13.2 | MIT OR Apache-2.0 |
| blake3 | 1.8.9 | CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception |
| block-buffer | 0.12.2 | MIT OR Apache-2.0 |
| brotli | 9.1.5 | BSD-3-Clause AND MIT |
| brotli-decompressor | 6.4.2 | BSD-3-Clause/MIT |
| bytemuck | 1.25.2 | Zlib OR Apache-2.0 OR MIT |
| byteorder | 1.5.1 | Unlicense OR MIT |
| bytes | 1.12.2 | MIT |
| camino | 1.2.6 | MIT OR Apache-2.0 |
| cargo-platform | 0.3.3 | MIT OR Apache-2.0 |
| cargo_metadata | 0.23.1 | MIT |
| cfb | 0.14.0 | MIT |
| cfg-if | 1.0.5 | MIT OR Apache-2.0 |
| chacha20 | 0.10.2 | MIT OR Apache-2.0 |
| const-oid | 0.10.3 | Apache-2.0 OR MIT |
| constant_time_eq | 0.6.2 | CC0-1.0 OR MIT-0 OR Apache-2.0 |
| cookie | 0.18.3 | MIT OR Apache-2.0 |
| core_maths | 0.1.1 | MIT |
| cosmic-text | 0.17.2 | MIT OR Apache-2.0 |
| cpufeatures | 0.3.1 | MIT OR Apache-2.0 |
| crc32fast | 1.5.6 | MIT OR Apache-2.0 |
| crossbeam-channel | 0.5.17 | MIT OR Apache-2.0 |
| crossbeam-deque | 0.8.8 | MIT OR Apache-2.0 |
| crossbeam-epoch | 0.9.21 | MIT OR Apache-2.0 |
| crossbeam-utils | 0.8.23 | MIT OR Apache-2.0 |
| crypto-common | 0.2.2 | MIT OR Apache-2.0 |
| cssparser | 0.38.0 | MPL-2.0 |
| ctor | 1.0.14 | Apache-2.0 OR MIT |
| darling | 0.24.1 | MIT |
| darling_core | 0.24.1 | MIT |
| der | 0.8.3 | Apache-2.0 OR MIT |
| deranged | 0.5.9 | MIT OR Apache-2.0 |
| derive_more | 2.1.1 | MIT |
| digest | 0.11.3 | MIT OR Apache-2.0 |
| dirs | 7.0.0 | MIT OR Apache-2.0 |
| dirs-sys | 0.5.0 | MIT OR Apache-2.0 |
| dom_query | 0.30.0 | MIT |
| downcast-rs | 2.0.2 | MIT OR Apache-2.0 |
| dpi | 0.1.2 | Apache-2.0 AND MIT |
| dtoa | 1.0.11 | MIT OR Apache-2.0 |
| dtoa-short | 0.3.5 | MPL-2.0 |
| dunce | 1.0.5 | CC0-1.0 OR MIT-0 OR Apache-2.0 |
| dyn-clone | 1.0.20 | MIT OR Apache-2.0 |
| dyn-hash | 1.0.0 | MIT OR Apache-2.0 |
| either | 1.19.0 | MIT OR Apache-2.0 |
| equivalent | 1.0.3 | Apache-2.0 OR MIT |
| erased-serde | 0.4.11 | MIT OR Apache-2.0 |
| fallible-iterator | 0.3.0 | MIT/Apache-2.0 |
| fallible-streaming-iterator | 0.1.9 | MIT/Apache-2.0 |
| fastrand | 2.5.0 | Apache-2.0 OR MIT |
| fdeflate | 0.3.7 | MIT OR Apache-2.0 |
| filetime | 0.2.30 | MIT/Apache-2.0 |
| flate2 | 1.1.11 | MIT OR Apache-2.0 |
| float-ord | 0.3.2 | MIT / Apache-2.0 |
| fnv | 1.0.7 | Apache-2.0 / MIT |
| foldhash | 0.2.0 | Zlib |
| font-types | 0.11.3 | MIT OR Apache-2.0 |
| font-types | 0.12.7 | MIT OR Apache-2.0 |
| fontdb | 0.23.0 | MIT |
| form_urlencoded | 1.2.3 | MIT OR Apache-2.0 |
| futures-channel | 0.3.34 | MIT OR Apache-2.0 |
| futures-core | 0.3.34 | MIT OR Apache-2.0 |
| futures-sink | 0.3.34 | MIT OR Apache-2.0 |
| futures-task | 0.3.34 | MIT OR Apache-2.0 |
| futures-util | 0.3.34 | MIT OR Apache-2.0 |
| getrandom | 0.3.4 | MIT OR Apache-2.0 |
| getrandom | 0.4.4 | MIT OR Apache-2.0 |
| glob | 0.3.4 | MIT OR Apache-2.0 |
| half | 2.7.1 | MIT OR Apache-2.0 |
| harfrust | 0.5.2 | MIT |
| hashbrown | 0.12.3 | MIT OR Apache-2.0 |
| hashbrown | 0.16.1 | MIT OR Apache-2.0 |
| hashbrown | 0.17.2 | MIT OR Apache-2.0 |
| hashlink | 0.12.3 | MIT OR Apache-2.0 |
| heck | 0.5.0 | MIT OR Apache-2.0 |
| html5ever | 0.40.1 | MIT OR Apache-2.0 |
| http | 1.6.0 | MIT OR Apache-2.0 |
| http-body | 1.1.0 | MIT |
| http-body-util | 0.1.5 | MIT |
| httparse | 1.10.1 | MIT OR Apache-2.0 |
| hybrid-array | 0.4.15 | MIT OR Apache-2.0 |
| hyper | 1.13.1 | MIT |
| hyper-tls | 0.6.0 | MIT/Apache-2.0 |
| hyper-util | 0.1.21 | MIT |
| ico | 0.6.0 | MIT |
| icu_collections | 2.4.0 | Unicode-3.0 |
| icu_locale_core | 2.4.0 | Unicode-3.0 |
| icu_normalizer | 2.4.0 | Unicode-3.0 |
| icu_normalizer_data | 2.4.0 | Unicode-3.0 |
| icu_properties | 2.4.0 | Unicode-3.0 |
| icu_properties_data | 2.4.0 | Unicode-3.0 |
| icu_provider | 2.4.0 | Unicode-3.0 |
| ident_case | 1.0.1 | MIT/Apache-2.0 |
| idna | 1.1.0 | MIT OR Apache-2.0 |
| idna_adapter | 1.2.2 | Apache-2.0 OR MIT |
| indexmap | 1.9.3 | Apache-2.0 OR MIT |
| indexmap | 2.14.2 | Apache-2.0 OR MIT |
| infer | 0.22.0 | MIT |
| inventory | 0.3.25 | MIT OR Apache-2.0 |
| ipnet | 2.12.3 | MIT OR Apache-2.0 |
| itertools | 0.10.5 | MIT/Apache-2.0 |
| itertools | 0.15.0 | MIT OR Apache-2.0 |
| itoa | 1.0.19 | MIT OR Apache-2.0 |
| json-patch | 5.0.0 | MIT/Apache-2.0 |
| jsonptr | 0.8.2 | MIT OR Apache-2.0 |
| keyboard-types | 0.8.3 | MIT OR Apache-2.0 |
| lazy_static | 1.5.1 | MIT OR Apache-2.0 |
| libc | 0.2.191 | MIT OR Apache-2.0 |
| libm | 0.2.16 | MIT |
| libsqlite3-sys | 0.40.0 | MIT |
| linebender_resource_handle | 0.1.1 | Apache-2.0 OR MIT |
| litemap | 0.8.3 | Unicode-3.0 |
| lock_api | 0.4.14 | MIT OR Apache-2.0 |
| log | 0.4.35 | MIT OR Apache-2.0 |
| maplit | 1.0.2 | MIT/Apache-2.0 |
| markup5ever | 0.40.0 | MIT OR Apache-2.0 |
| matrixmultiply | 0.3.11 | MIT/Apache-2.0 |
| memchr | 2.8.4 | Unlicense OR MIT |
| memmap2 | 0.9.12 | MIT OR Apache-2.0 |
| metrics | 0.24.6 | MIT |
| mime | 0.3.18 | MIT OR Apache-2.0 |
| minisign-verify | 0.3.2 | MIT |
| miniz_oxide | 0.8.9 | MIT OR Zlib OR Apache-2.0 |
| miniz_oxide | 0.9.1 | MIT OR Zlib OR Apache-2.0 |
| mio | 1.2.5 | MIT |
| muda | 0.22.2 | Apache-2.0 OR MIT |
| native-tls | 0.2.18 | MIT OR Apache-2.0 |
| ndarray | 0.17.2 | MIT OR Apache-2.0 |
| new_debug_unreachable | 1.0.6 | MIT |
| nom | 8.0.0 | MIT |
| nom-language | 0.1.0 | MIT |
| nu-ansi-term | 0.50.3 | MIT |
| num-bigint | 0.4.8 | MIT OR Apache-2.0 |
| num-complex | 0.4.6 | MIT OR Apache-2.0 |
| num-conv | 0.2.2 | MIT OR Apache-2.0 |
| num-integer | 0.1.47 | MIT OR Apache-2.0 |
| num-rational | 0.4.2 | MIT OR Apache-2.0 |
| num-traits | 0.2.19 | MIT OR Apache-2.0 |
| once_cell | 1.21.4 | MIT OR Apache-2.0 |
| option-ext | 0.2.0 | MPL-2.0 |
| parking_lot | 0.12.5 | MIT OR Apache-2.0 |
| parking_lot_core | 0.9.12 | MIT OR Apache-2.0 |
| pem-rfc7468 | 1.0.0 | Apache-2.0 OR MIT |
| percent-encoding | 2.3.2 | MIT OR Apache-2.0 |
| phf | 0.14.0 | MIT |
| phf_generator | 0.14.0 | MIT |
| phf_shared | 0.14.0 | MIT |
| pin-project-lite | 0.2.19 | Apache-2.0 OR MIT |
| plist | 1.10.5 | MIT |
| png | 0.18.1 | MIT OR Apache-2.0 |
| potential_utf | 0.1.6 | Unicode-3.0 |
| powerfmt | 0.2.1 | MIT OR Apache-2.0 |
| precomputed-hash | 0.1.1 | MIT |
| primal-check | 0.3.4 | MIT OR Apache-2.0 |
| proc-macro2 | 1.0.107 | MIT OR Apache-2.0 |
| prost | 0.14.6 | Apache-2.0 |
| quick-xml | 0.42.0 | MIT |
| quote | 1.0.47 | MIT OR Apache-2.0 |
| rand | 0.10.4 | MIT OR Apache-2.0 |
| rand_core | 0.10.1 | MIT OR Apache-2.0 |
| rand_distr | 0.6.0 | MIT OR Apache-2.0 |
| rangemap | 1.9.0 | MIT/Apache-2.0 |
| rapidhash | 4.5.1 | MIT OR Apache-2.0 |
| raw-window-handle | 0.6.2 | MIT OR Apache-2.0 OR Zlib |
| rawpointer | 0.2.1 | MIT/Apache-2.0 |
| rayon | 1.12.0 | MIT OR Apache-2.0 |
| rayon-core | 1.13.0 | MIT OR Apache-2.0 |
| read-fonts | 0.37.0 | MIT OR Apache-2.0 |
| read-fonts | 0.41.0 | MIT OR Apache-2.0 |
| realfft | 3.5.1 | MIT |
| regex | 1.13.2 | MIT OR Apache-2.0 |
| regex-automata | 0.4.19 | MIT OR Apache-2.0 |
| regex-syntax | 0.8.12 | MIT OR Apache-2.0 |
| reqwest | 0.13.5 | MIT OR Apache-2.0 |
| rfd | 0.18.0 | MIT |
| rusqlite | 0.43.0 | MIT |
| rustc-hash | 2.1.4 | Apache-2.0 OR MIT |
| rustfft | 6.4.1 | MIT OR Apache-2.0 |
| rustls-pki-types | 1.16.0 | MIT OR Apache-2.0 |
| same-file | 1.0.6 | Unlicense/MIT |
| schannel | 0.1.31 | MIT |
| schemars | 0.8.22 | MIT |
| scopeguard | 1.2.0 | MIT OR Apache-2.0 |
| selectors | 0.41.0 | MPL-2.0 |
| self_cell | 1.3.0 | Apache-2.0 OR GPL-2.0-only |
| semver | 1.0.28 | MIT OR Apache-2.0 |
| serde | 1.0.230 | MIT OR Apache-2.0 |
| serde-untagged | 0.1.9 | MIT OR Apache-2.0 |
| serde_core | 1.0.230 | MIT OR Apache-2.0 |
| serde_derive_internals | 0.29.1 | MIT OR Apache-2.0 |
| serde_json | 1.0.157 | MIT OR Apache-2.0 |
| serde_spanned | 1.1.3 | MIT OR Apache-2.0 |
| serde_with | 3.25.0 | MIT OR Apache-2.0 |
| serialize-to-javascript | 0.1.2 | MIT OR Apache-2.0 |
| servo_arc | 0.5.0 | MIT OR Apache-2.0 |
| sha2 | 0.11.3 | MIT OR Apache-2.0 |
| sharded-slab | 0.1.7 | MIT |
| simd-adler32 | 0.3.10 | MIT |
| siphasher | 1.0.4 | MIT OR Apache-2.0 |
| skrifa | 0.40.0 | MIT OR Apache-2.0 |
| skrifa | 0.44.0 | MIT OR Apache-2.0 |
| slab | 0.4.12 | MIT |
| slotmap | 1.1.1 | Zlib |
| smallvec | 1.16.6 | MIT OR Apache-2.0 |
| smol_str | 0.3.7 | MIT OR Apache-2.0 |
| socket2 | 0.6.5 | MIT OR Apache-2.0 |
| softbuffer | 0.4.8 | MIT OR Apache-2.0 |
| specta | 2.0.0-rc.29 | MIT |
| specta-serde | 0.0.16 | MIT |
| specta-typescript | 0.0.16 | MIT |
| stable_deref_trait | 1.2.1 | MIT OR Apache-2.0 |
| strength_reduce | 0.2.4 | MIT OR Apache-2.0 |
| string-interner | 0.20.0 | MIT/Apache-2.0 |
| string_cache | 0.11.0 | MIT OR Apache-2.0 |
| strsim | 0.11.1 | MIT |
| swash | 0.2.10 | Apache-2.0 OR MIT |
| symlink | 0.1.0 | MIT/Apache-2.0 |
| syn | 2.0.119 | MIT OR Apache-2.0 |
| syn | 3.0.10 | MIT OR Apache-2.0 |
| sync_wrapper | 1.0.3 | Apache-2.0 |
| synstructure | 0.14.0 | MIT |
| sys-locale | 0.3.2 | MIT OR Apache-2.0 |
| tao | 0.38.0 | Apache-2.0 |
| tar | 0.4.46 | MIT OR Apache-2.0 |
| tauri | 2.13.0 | Apache-2.0 OR MIT |
| tauri-codegen | 2.8.0 | Apache-2.0 OR MIT |
| tauri-plugin-dialog | 2.9.0 | Apache-2.0 OR MIT |
| tauri-plugin-fs | 2.8.0 | Apache-2.0 OR MIT |
| tauri-plugin-updater | 2.14.1 | Apache-2.0 OR MIT |
| tauri-runtime | 2.13.0 | Apache-2.0 OR MIT |
| tauri-runtime-wry | 2.13.0 | Apache-2.0 OR MIT |
| tauri-specta | 2.0.0-rc.30 | MIT |
| tauri-specta-pin | 0.1.1 | MIT |
| tauri-utils | 2.11.0 | Apache-2.0 OR MIT |
| tempfile | 3.27.0 | MIT OR Apache-2.0 |
| tendril | 0.5.1 | MIT OR Apache-2.0 |
| thiserror | 2.0.21 | MIT OR Apache-2.0 |
| thread_local | 1.1.10 | MIT OR Apache-2.0 |
| time | 0.3.55 | MIT OR Apache-2.0 |
| time-core | 0.1.9 | MIT OR Apache-2.0 |
| tinystr | 0.8.5 | Unicode-3.0 |
| tinyvec | 1.13.3 | Zlib OR Apache-2.0 OR MIT |
| tokio | 1.54.1 | MIT |
| tokio-native-tls | 0.3.1 | MIT |
| tokio-util | 0.7.20 | MIT |
| toml | 1.2.3+spec-1.1.0 | MIT OR Apache-2.0 |
| toml_datetime | 1.1.3+spec-1.1.0 | MIT OR Apache-2.0 |
| toml_parser | 1.1.7+spec-1.1.0 | MIT OR Apache-2.0 |
| toml_writer | 1.2.0+spec-1.1.0 | MIT OR Apache-2.0 |
| tower | 0.5.3 | MIT |
| tower-http | 0.6.11 | MIT |
| tower-layer | 0.3.3 | MIT |
| tower-service | 0.3.3 | MIT |
| tracing | 0.1.44 | MIT |
| tracing-appender | 0.2.5 | MIT |
| tracing-core | 0.1.36 | MIT |
| tracing-log | 0.2.0 | MIT |
| tracing-subscriber | 0.3.23 | MIT |
| tract-core | 0.23.11 | MIT OR Apache-2.0 |
| tract-data | 0.23.11 | MIT OR Apache-2.0 |
| tract-extra | 0.23.11 | MIT OR Apache-2.0 |
| tract-hir | 0.23.11 | MIT OR Apache-2.0 |
| tract-linalg | 0.23.11 | MIT OR Apache-2.0 |
| tract-nnef | 0.23.11 | MIT OR Apache-2.0 |
| tract-onnx | 0.23.11 | MIT OR Apache-2.0 |
| tract-onnx-opl | 0.23.11 | MIT OR Apache-2.0 |
| tract-pulse | 0.23.11 | MIT OR Apache-2.0 |
| tract-pulse-opl | 0.23.11 | MIT OR Apache-2.0 |
| tract-transformers | 0.23.11 | MIT OR Apache-2.0 |
| transpose | 0.2.3 | MIT OR Apache-2.0 |
| try-lock | 0.2.5 | MIT |
| ttf-parser | 0.25.1 | MIT OR Apache-2.0 |
| typeid | 1.0.3 | MIT OR Apache-2.0 |
| typenum | 1.20.1 | MIT OR Apache-2.0 |
| unicode-bidi | 0.3.18 | MIT OR Apache-2.0 |
| unicode-ident | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 |
| unicode-linebreak | 0.1.5 | Apache-2.0 |
| unicode-script | 0.5.9 | MIT OR Apache-2.0 |
| unicode-segmentation | 1.14.0 | MIT OR Apache-2.0 |
| ureq | 3.6.0 | MIT OR Apache-2.0 |
| ureq-proto | 0.7.2 | MIT OR Apache-2.0 |
| url | 2.5.9 | MIT OR Apache-2.0 |
| urlpattern | 0.6.0 | MIT |
| utf8-zero | 0.8.1 | MIT OR Apache-2.0 |
| utf8_iter | 1.1.0 | Apache-2.0 OR MIT |
| utf_types | 1.0.0 | Apache-2.0 OR MIT |
| uuid | 1.29.3 | Apache-2.0 OR MIT |
| walkdir | 2.5.1 | Unlicense/MIT |
| want | 0.3.2 | MIT |
| web-time | 1.1.0 | MIT OR Apache-2.0 |
| web_atoms | 0.3.0 | MIT OR Apache-2.0 |
| webview2-com | 0.39.1 | MIT |
| webview2-com-sys | 0.39.1 | MIT |
| whisper-rs | 0.16.0 | Unlicense |
| whisper-rs-sys | 0.15.0 | Unlicense |
| winapi-util | 0.1.11 | Unlicense OR MIT |
| window-vibrancy | 0.8.1 | Apache-2.0 OR MIT |
| windows | 0.62.2 | MIT OR Apache-2.0 |
| windows-collections | 0.3.2 | MIT OR Apache-2.0 |
| windows-core | 0.62.2 | MIT OR Apache-2.0 |
| windows-future | 0.3.2 | MIT OR Apache-2.0 |
| windows-link | 0.101.0 | MIT OR Apache-2.0 |
| windows-link | 0.2.1 | MIT OR Apache-2.0 |
| windows-numerics | 0.3.1 | MIT OR Apache-2.0 |
| windows-result | 0.4.1 | MIT OR Apache-2.0 |
| windows-strings | 0.5.1 | MIT OR Apache-2.0 |
| windows-sys | 0.101.0 | MIT OR Apache-2.0 |
| windows-sys | 0.61.2 | MIT OR Apache-2.0 |
| windows-threading | 0.2.1 | MIT OR Apache-2.0 |
| windows-version | 0.1.7 | MIT OR Apache-2.0 |
| winnow | 1.0.5 | MIT |
| writeable | 0.6.4 | Unicode-3.0 |
| wry | 0.58.2 | Apache-2.0 OR MIT |
| yazi | 0.2.2 | Apache-2.0 OR MIT |
| yoke | 0.8.4 | Unicode-3.0 |
| zeno | 0.3.3 | Apache-2.0 OR MIT |
| zerocopy | 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT |
| zerofrom | 0.1.8 | Unicode-3.0 |
| zeroize | 1.9.2 | Apache-2.0 OR MIT |
| zerotrie | 0.2.5 | Unicode-3.0 |
| zerovec | 0.11.9 | Unicode-3.0 |
| zmij | 1.0.23 | MIT |

### Pacotes npm de produção (18 pacotes)

| Pacote | Versão | Licença |
|---|---|---|
| @fontsource-variable/inter | 5.3.1 | OFL-1.1 |
| @fontsource-variable/jetbrains-mono | 5.3.1 | OFL-1.1 |
| @radix-ui/react-compose-refs | 1.1.7 | MIT |
| @radix-ui/react-slot | 1.5.3 | MIT |
| @radix-ui/utils | 0.0.5 | MIT |
| @tauri-apps/api | 2.13.0 | Apache-2.0 OR MIT |
| @tauri-apps/plugin-dialog | 2.9.0 | MIT OR Apache-2.0 |
| class-variance-authority | 0.7.1 | Apache-2.0 |
| clsx | 2.1.1 | MIT |
| html-parse-stringify | 4.0.1 | MIT |
| i18next | 27.2.11 | MIT |
| lucide-react | 1.89.0 | ISC |
| react | 19.3.1 | MIT |
| react-dom | 19.3.1 | MIT |
| react-i18next | 18.0.3 | MIT |
| scheduler | 0.28.0 | MIT |
| tailwind-merge | 3.7.3 | MIT |
| zustand | 5.1.0 | MIT |
<!-- dependencias:fim -->
