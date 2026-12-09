# ADR 0003 — Estrutura de crates

- **Status:** aceito
- **Data:** 2026-12-09
- **Sprint:** 0

## Contexto

A `ESPECIFICACAO` §2.1 lista os crates do núcleo e exige que nenhum deles dependa do Tauri, para que o app e a CLI sejam camadas finas sobre o mesmo código.

## Decisão

Workspace Cargo com resolver 2 e estes membros:

| Membro | Papel | Pode depender de |
|---|---|---|
| `crates/ae-core` | tempo, modelo de dados, operações, mapa de tempo | nenhum crate do projeto |
| `crates/ae-store` | SQLite, migrações, cache por conteúdo | `ae-core` |
| `crates/ae-tasks` | fila de tarefas, classes de recurso, cancelamento | `ae-core` |
| `crates/ae-media` | ffprobe, ffmpeg, proxy, Job Object | `ae-core`, `ae-tasks` |
| `crates/ae-analysis` | waveform, VAD, cenas, loudness | `ae-core`, `ae-media` |
| `crates/ae-transcribe` | whisper, modelos, alinhamento | `ae-core`, `ae-media` |
| `crates/ae-cuts` | cortes, vícios, takes | `ae-core`, `ae-analysis`, `ae-transcribe` |
| `crates/ae-subtitles` | motor de legendas (nativo e WASM) | `ae-core` |
| `crates/ae-audio` | cadeia de áudio, presets | `ae-core`, `ae-media` |
| `crates/ae-effects` | sound effects (v2) | `ae-core` |
| `crates/ae-export` | grafo de renderização, validação | `ae-core`, `ae-media`, `ae-subtitles`, `ae-audio` |
| `crates/ae-cli` | CLI (`ae`) | todos os `ae-*` |
| `apps/desktop/src-tauri` | shell Tauri (`pareceredit-desktop`) | todos os `ae-*` |
| `xtask` | automação do projeto | nada do produto, exceto para medições do `accept` |

Regras:

- As dependências entre crates só apontam "para baixo" nesta tabela. `ae-core` não depende de nenhum outro.
- Só `apps/desktop/src-tauri` depende do Tauri. `ae-subtitles` precisa compilar para `wasm32-unknown-unknown`, então não usa threads, sistema de arquivos nem relógio.
- APIs exclusivas do Windows ficam em módulos `platform/` dentro do crate que precisa delas.
- Lints comuns em `[workspace.lints]`: `unwrap_used`, `expect_used`, `todo`, `unimplemented` e `dbg_macro` são erros fora dos testes.
- Versão, edição e licença vêm de `[workspace.package]`.

## Alternativas consideradas

- **Um crate único com módulos:** rejeitada. Não impede dependência acidental do Tauri no núcleo, e recompila tudo a cada mudança.
- **Um crate por função pequena:** rejeitada. Aumenta o tempo de link e a quantidade de manifests sem ganho de isolamento.

## Consequências

- Criar, fundir ou inverter a dependência entre crates exige um novo ADR.
- O prefixo `ae-` vem do nome de trabalho original e foi mantido: é interno e não aparece para o usuário.