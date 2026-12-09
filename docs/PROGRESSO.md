# Progresso

> Atualizado pelo agente a cada tarefa. É a fonte da verdade para retomar o trabalho depois de uma interrupção ou compactação de contexto.

- **Fase 0 (entrevista):** CONCLUÍDA (2026-12-09)
- **Escopo:** v1 + v2, Sprints 0 a 11
- **Sprint atual:** 1
- **Tarefa atual:** — (Sprint 1 ainda não iniciada)
- **Última verificação completa:** 2026-12-09, `verify` e `accept --sprint 0` com exit code 0 (commit e8f57c5)

## Sprints

Status possíveis: `PENDENTE`, `EM ANDAMENTO`, `EM AUDITORIA`, `CONCLUÍDA`, `CONCLUÍDA COM RESSALVAS`, `BLOQUEADA`, `FORA DO ESCOPO`.

| Sprint | Nome | Status | Início | Fim | Auditor | Relatório | Tag |
|---|---|---|---|---|---|---|---|
| 0 | Fundação e provas técnicas | CONCLUÍDA | 2026-12-09 | 2026-12-09 | APROVADA (2ª auditoria) | [sprint-00.md](sprints/sprint-00.md) | sprint-00 |
| 1 | Esqueleto ponta a ponta | PENDENTE | | | | | |
| 2 | Análise, cortes e timeline básica | PENDENTE | | | | | |
| 3 | Transcrição e edição pelo texto | PENDENTE | | | | | |
| 4 | Legendas | PENDENTE | | | | | |
| 5 | Áudio essencial, receitas e lote | PENDENTE | | | | | |
| 6 | Estabilidade e distribuição da v1 | PENDENTE | | | | | |
| 7 | Sound effects (v2) | PENDENTE | | | | | |
| 8 | Música, ducking e timeline multipista (v2) | PENDENTE | | | | | |
| 9 | Reenquadramento, zoom e cor (v2) | PENDENTE | | | | | |
| 10 | Kit de marca e interoperabilidade (v2) | PENDENTE | | | | | |
| 11 | Estabilidade da v2 e release 2.0 | PENDENTE | | | | | |

## Tarefas da sprint atual

(O agente lista aqui as tarefas da sprint em andamento: `- [ ]` pendente, `- [x]` feita com o hash do commit.)

- [x] T01 (8c73b23) — Workspace Cargo com os 12 crates `ae-*` vazios, `rustfmt.toml`, `clippy.toml`, `deny.toml`
- [x] T02 (1625e47) — `xtask`: `doctor` (grava `docs/ambiente.md`), `verify [--quick]`, esqueleto de `accept` e `fixtures`
- [x] T03 (05571b7) — App Tauri 2 + React/Vite/TS/Tailwind/shadcn/Zustand/i18n, layout base, `tauri-specta` e teste de bindings
- [x] T04 (05571b7 ferramentas, 2d9d5e0 CI) — ESLint, Prettier, Vitest, Playwright e CI no GitHub Actions
- [x] T05 (f045607) — Gerador de fixtures sintéticas com gabarito (TTS pt-BR, silêncios, variantes)
- [x] T06 (2d9d5e0) — ADRs 0001 (stack), 0002 (tempo), 0003 (crates) e tipos `Micros`/`Rational` com proptest
- [x] T07 (68e730e) — P4: FFmpeg externo (progresso, cancelamento, Job Object, classificação do stderr) + ADR 0007
- [x] T08 (db414eb) — P5: exportação com 300 cortes (grafo em arquivo, fades, duração) + ADR 0008
- [x] T09 (9f09167) — P3: transcrição com `whisper-rs` (PCM, pasta com acento, WER, VAD/DTW) + ADR 0006
- [x] T10 (ce24e89) — P2: motor de legendas nativo + WASM (diferença de pixels, tempo por quadro, sobreposição) + ADR 0005
- [x] T11 (9647035) — P1: prévia com pulos (`stream://` com Range, dois `<video>`, rVFC) + ADR 0004
- [x] T12 (45fd649, e8f57c5) — `accept --sprint 00` completo, relatório `docs/sprints/sprint-00.md`, auditoria, merge e tag

## Diário

(Entradas curtas, a mais recente primeiro: data, sprint, o que foi feito, próximo passo.)

- 2026-12-09 — Sprint 0 CONCLUÍDA: segunda auditoria APROVADA; merge em `main` e tag `sprint-00`. Melhorias não bloqueantes do auditor a tratar na Sprint 1: vigiar todo o `%LOCALAPPDATA%` na métrica de dados; erro claro sem `LOCALAPPDATA`; conferir a barra superior na sonda de layout. Próximo passo: Sprint 1.
- 2026-12-09 — Sprint 0: primeira auditoria REPROVADA (dados do WebView2 fora de `ParecerEdit`; S0-A2 sem teste da janela real). Nove pontos corrigidos; segunda auditoria pedida.
- 2026-12-09 — Sprint 0: T01 a T11 feitas; T12 em andamento; `verify` e `accept --sprint 0` com exit code 0; relatório escrito. Próximo passo: auditoria, merge em `main` e tag `sprint-00`.
- 2026-12-09 — Fase 0: diagnóstico, entrevista (14 respostas em `DECISOES.md`), ambiente instalado (`ambiente.md`), repositório criado. Próximo passo: Sprint 0, numa sessão aberta em `C:\dev\pareceredit`.
