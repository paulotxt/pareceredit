# Sprint 0 — Fundação e provas técnicas

- **Período:** 2026-12-09
- **Branch:** `sprint/00-fundacao`
- **Resultado:** todos os critérios cumpridos, sem ressalvas.

## O que foi feito

1. **Workspace Cargo** com os 12 crates `ae-*`, o `xtask` e o shell Tauri. Lints comuns proíbem `unwrap`, `expect`, `todo!` e `dbg!` fora dos testes. Rust fixado em 1.100.1.
2. **App Tauri 2** (`apps/desktop`) com React, Vite, TypeScript strict, Tailwind 4, componentes no padrão shadcn/ui, Zustand e i18next. Layout base: sidebar, barra superior, área central, painel direito e área da timeline, com todos os textos em `pt-BR.json`. Os tokens de cor seguem a especificação e a paleta do SnowUI (ADR 0009).
3. **Bindings TypeScript** gerados pelo `tauri-specta`, com um teste que falha se estiverem desatualizados.
4. **`xtask`** com `doctor`, `verify [--quick]`, `accept --sprint NN` e `fixtures`.
5. **Ferramentas:** rustfmt, clippy, `cargo deny`, ESLint, Prettier, Vitest, Playwright, checagem de licenças do npm e CI no GitHub Actions.
6. **Fixtures sintéticas** com gabarito: fala pt-BR do TTS do Windows com a fronteira de cada palavra, silêncios de duração conhecida, respirações, vícios de linguagem e um take abandonado. Variantes: pasta com acento e espaço, ruído a 10 dB de SNR, VFR, HEVC 10 bits HLG, rotação de 90°, duas faixas de áudio e 4K.
7. **Tipos de tempo** `Micros`, `Rational` e `FrameRate`, com proptest.
8. **Cinco provas técnicas**, todas aprovadas, sem recorrer a plano B:
   - **P1 (prévia com pulos):** protocolo `stream://` com Range e player de dois `<video>`. ADR 0004.
   - **P2 (legendas nativo + WASM):** motor em `cosmic-text` com compositor em aritmética inteira; bytes idênticos nos dois alvos. ADR 0005.
   - **P3 (transcrição):** `whisper-rs` recebendo o modelo e o áudio em memória. ADR 0006.
   - **P4 (FFmpeg externo):** progresso, cancelamento, Job Object e classificação de erros. ADR 0007.
   - **P5 (exportação com 300 cortes):** grafo em arquivo, áudio sem deriva, fades. ADR 0008.
9. **ADRs** 0001 a 0009 e `THIRD_PARTY.md`.

## Arquivos criados e alterados

135 arquivos em relação ao `main`. Lista completa: `git diff --name-status main..sprint/00-fundacao`.

| Área | Arquivos |
|---|---|
| `(raiz)` | 12 |
| `.cargo` | 1 |
| `.github` | 1 |
| `apps/desktop` | 56 |
| `assets` | 2 |
| `crates/ae-analysis` | 2 |
| `crates/ae-audio` | 2 |
| `crates/ae-cli` | 2 |
| `crates/ae-core` | 3 |
| `crates/ae-cuts` | 2 |
| `crates/ae-effects` | 2 |
| `crates/ae-export` | 3 |
| `crates/ae-media` | 8 |
| `crates/ae-store` | 2 |
| `crates/ae-subtitles` | 6 |
| `crates/ae-tasks` | 3 |
| `crates/ae-transcribe` | 4 |
| `docs` | 13 |
| `xtask` | 11 |

Principais:

- `crates/ae-core/src/time.rs` — tipos de tempo.
- `crates/ae-tasks/src/cancel.rs` — `CancelToken`.
- `crates/ae-media/src/{ffmpeg,decode,error}.rs` e `platform/windows.rs` — FFmpeg externo, PCM e Job Object.
- `crates/ae-export/src/cut_graph.rs` — grafo de cortes.
- `crates/ae-transcribe/src/whisper.rs` e `models.json` — transcrição e manifesto de modelos.
- `crates/ae-subtitles/src/{engine,wasm,demo}.rs` — motor de legendas.
- `apps/desktop/src-tauri/src/{lib,stream,probe}.rs` — shell, protocolo de mídia e sonda da prévia.
- `apps/desktop/src/player/cutPlayer.ts` — player com pulos.
- `xtask/src/{doctor,verify,accept,fixtures,sprint00,wer,util}.rs` — automação e medições.

## Resultados

### `cargo xtask verify`

Exit code 0. Dez etapas: rustfmt, clippy com `-D warnings`, `cargo test` (46 testes Rust), ESLint, typecheck, Prettier, Vitest (4 testes), Playwright (1 teste), licenças do npm e `cargo deny`.

### `cargo xtask accept --sprint 0`

Exit code 0. Fixtures inalteradas: true. Máquina: i7-1165G7, 15,7 GB de RAM, Intel Iris Xe, Windows 10.

| ID | Medição | Valor | Meta | Resultado | Observação |
|---|---|---|---|---|---|
| S0-A7a | worst cancel latency over 5 runs | 0.0032 s | <= 1 | OK |  |
| S0-A7b | ffmpeg died with its killed parent | 20.0 of 20 | = 20 | OK |  |
| S0-A8a | video length error with 300 cuts (900 frames, expected 900) | 0.0 frames | <= 1 | OK |  |
| S0-A8b | audio length error (1440000 samples, expected 1440000) | 0.0 frames | <= 1 | OK |  |
| S0-A8c | worst sample step at the 299 joins | 0.0026 of full scale | <= 0.01 | OK | same cuts without fades: 0.3379 |
| S0-A6a | WER on the TTS fixture (ggml-small-q5_1.bin, cpu) | 0.0 ratio | <= 0.1 | OK | 6 segments, 114 tokens with DTW time |
| S0-A6b | errors with the accented path (decode and transcribe) | 0.0 errors | = 0 | OK | C:/dev/pareceredit/tests/fixtures/aÃ§Ã£o e vÃ­deos/fala base.mp4 |
| S0-P3-speed | transcription speed (44.3 s of audio in 23.2 s, 4 threads) | 1.9117 x real time | informative | OK |  |
| S0-A5a | pixels that differ between native and wasm at 1920x1080 | 0.0 ratio | <= 0.005 | OK | 0 of 2073600 pixels differ; 49524 pixels drawn |
| S0-A5b | wasm time per 1920x1080 frame, mean of 200 | 0.9867 ms | <= 8 | OK | p95 1.17 ms; native 1.00 ms |
| S0-P2-overlay | text pixels visible after a raw RGBA pipe overlay at 1280x720 | 0.9598 ratio | >= 0.95 | OK | 150 frames written (expected 150); 204 fps including encode |
| S0-A4 | jumps resumed within 1 frame, of 50 (WebView2, stream://) | 1.0 ratio | >= 0.95 | OK | worst delay 0.00 frames; 0 jumps resumed on the wrong frame |

## Critérios de aceite

| Critério | Evidência | Resultado |
|---|---|---|
| C1 | `cargo xtask verify` com exit code 0 | OK |
| C2 | lints do workspace (`todo`, `unimplemented`, `unwrap_used` e `expect_used` como erro) e busca sem ocorrências fora dos testes | OK |
| C3 | `fixtures_unchanged: true` no arquivo de métricas (hash BLAKE3 antes e depois) | OK |
| C4 | este relatório e `docs/PROGRESSO.md` | OK |
| C5 | textos em `apps/desktop/src/i18n/locales/pt-BR.json`, com chaves tipadas em `i18next.d.ts` | OK |
| S0-A1 | teste `doctor::tests::report_covers_environment_and_hardware` (`xtask/src/doctor.rs`) e `docs/ambiente.md` | OK |
| S0-A2 | testes `AppShell.test.tsx` e `e2e/layout.spec.ts` (layout e i18n); o `accept` roda `pnpm tauri build --debug --no-bundle` e abre o app para medir S0-A4 | OK |
| S0-A3 | teste `tests::bindings_are_up_to_date` (`apps/desktop/src-tauri/src/lib.rs`) | OK |
| S0-A4 [M] | métrica S0-A4 | OK |
| S0-A5 [M] | métricas S0-A5a e S0-A5b | OK |
| S0-A6 [M] | métricas S0-A6a e S0-A6b | OK |
| S0-A7 [M] | métricas S0-A7a e S0-A7b | OK |
| S0-A8 [M] | métricas S0-A8a, S0-A8b e S0-A8c | OK |
| S0-A9 | teste `tests::sprint_zero_adrs_are_complete` (`xtask/src/main.rs`) | OK |

## Problemas encontrados

1. **Expressão `select` com 300 termos.** O FFmpeg 9.1 recusa a expressão. O vídeo passou a usar `trim` + `concat` por trecho (ADR 0008).
2. **Vulkan mais lento que a CPU na Iris Xe.** 0,78× contra 1,84× o tempo real. O backend terá de ser escolhido pelo perfil de hardware (ADR 0006).
3. **Build com Vulkan falha por tamanho de caminho.** O MSBuild dá `FTK1011` na pasta de build padrão. Com `--target-dir C:\dev\pvk` compila (ADR 0006).
4. **PATH de 14 mil caracteres sob `cargo run`.** O `whisper-rs-sys` registra mais de 120 pastas de link, e o cargo põe todas no PATH. O `cmd` e o lançador do pnpm deixavam de achar o Node. O `xtask` agora remove essas pastas do próprio PATH ao iniciar (`util::trim_path`).
5. **Tempos das palavras do TTS.** O `System.Speech` devolve as posições numa escala errada quando o formato de saída não é o nativo, de 16 kHz. O gerador sintetiza a 16 kHz.
6. **TypeScript 7.** O `typescript-eslint` ainda não aceita essa versão. Fixado em 6.0 (ADR 0001).
7. **PDFs do SnowUI.** Não puderam ser renderizados como imagem neste ambiente. As cores foram lidas dos operadores dos PDFs (ADR 0009).

## Pendências

- **Bloqueios humanos abertos** (`docs/BLOQUEIOS.md`): B1 (arquivo Figma "MCP Apps for Claude"), B2 (licença do SnowUI) e B3 (certificado de assinatura de código).
- **CI não conferida.** O workflow roda `cargo xtask verify` em `windows-latest` e instala o FFmpeg, que os testes de `ae-media` usam. O resultado da execução no GitHub não foi conferido, porque o `gh` não está autenticado nesta máquina.
- **Medições adiadas** para as sprints que entregam cada função: prévia com trechos de 1 a 2 quadros e proxies longos (Sprint 2); custo do grafo de cortes num vídeo de 2 h (Sprint 2); WER com gravações reais (Sprint 3); pipe de legendas em 4K (Sprint 4).
- A pasta `C:\dev\pvk` (build de teste com Vulkan) pode ser apagada.
