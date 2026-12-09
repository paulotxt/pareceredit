# Progresso

> Atualizado pelo agente a cada tarefa. É a fonte da verdade para retomar o trabalho depois de uma interrupção ou compactação de contexto.

- **Fase 0 (entrevista):** CONCLUÍDA (2026-12-09)
- **Escopo:** v1 + v2, Sprints 0 a 11
- **Sprint atual:** 2
- **Tarefa atual:** quebrar a Sprint 2 em tarefas
- **Última verificação completa:** 2026-12-09, `verify`, `accept --sprint 0` e `accept --sprint 1` com exit code 0 (commit b0540c0; `verify` e `accept --sprint 1` repetidos pelo auditor)

## Sprints

Status possíveis: `PENDENTE`, `EM ANDAMENTO`, `EM AUDITORIA`, `CONCLUÍDA`, `CONCLUÍDA COM RESSALVAS`, `BLOQUEADA`, `FORA DO ESCOPO`.

| Sprint | Nome | Status | Início | Fim | Auditor | Relatório | Tag |
|---|---|---|---|---|---|---|---|
| 0 | Fundação e provas técnicas | CONCLUÍDA | 2026-12-09 | 2026-12-09 | APROVADA (2ª auditoria) | [sprint-00.md](sprints/sprint-00.md) | sprint-00 |
| 1 | Esqueleto ponta a ponta | CONCLUÍDA | 2026-12-09 | 2026-12-09 | APROVADA (3ª auditoria) | [sprint-01.md](sprints/sprint-01.md) | sprint-01 |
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

Sprint 1 (as tarefas da Sprint 0 estão em `docs/sprints/sprint-00.md`):

- [x] S1-T01 (9e62f94) — `ae-core`: `MediaInfo`, `MediaFlags`; `ae-media`: ffprobe e classificação (VFR, HDR, rotação, faixas de áudio, OneDrive)
- [x] S1-T02 (a742fd5) — `ae-store`: projeto SQLite (WAL, migrações, backups rotativos), `fast_hash`, mídias do projeto
- [x] S1-T03 (faf73fb) — `ae-tasks`: fila com prioridade, classes de recurso, cancelamento, progresso e eventos
- [x] S1-T04 (26fb51f) — `ae-media`: proxy (CFR, GOP 0,5 s, tone mapping de HDR, encoder de hardware com fallback), escrita atômica
- [x] S1-T05 (79c4aac) — `ae-media`: miniaturas em sprite
- [x] S1-T06 (41cfaf0) — `ae-export`: exportação sem edição com validação (streams, duração, 5 pontos)
- [x] S1-T07 (55b2b0f) — logs em arquivo e "Exportar diagnóstico"
- [x] S1-T08 (55b2b0f) — shell Tauri: comandos e eventos de projeto, importação, tarefas, proxy, exportação
- [x] S1-T09 (25d4529) — interface: layout completo, tela inicial, projetos, importação (arrastar, arquivo, pasta), player, painel de informações, tarefas, exportar
- [x] S1-T10 (7ffbae4) — `ae-cli` e `accept --sprint 1` (S1-A1 a S1-A6), testes de travamento
- [x] S1-T11 (95b0d2e) — pendências da auditoria da Sprint 0 (vigiar todo o `%LOCALAPPDATA%`; erro claro sem `LOCALAPPDATA`; barra superior na sonda de layout)
- [x] S1-T12 (merge em `main`, tag `sprint-01`) — relatório, auditoria, merge e tag
## Diário

(Entradas curtas, a mais recente primeiro: data, sprint, o que foi feito, próximo passo.)

- 2026-12-09 — Sprint 1 CONCLUÍDA: terceira auditoria APROVADA, sem ressalvas; merge em `main` e tag `sprint-01`. Melhorias não bloqueantes do auditor a tratar na Sprint 2: métrica de dados não vê gravações feitas fora das variáveis de ambiente; passo "segundo projeto" da sonda confere a fila cedo demais; falta teste unitário do proxy vindo do cache. Outras pendências em `docs/sprints/sprint-01.md`. Próximo passo: Sprint 2.
- 2026-12-09 — Sprint 1: segunda auditoria REPROVADA (accept com exit 1 na máquina do auditor: proxy vindo do cache não era gravado no projeto; sondas rodavam sobre os dados reais do usuário). Corrigido: `ensure_derived` grava a referência do proxy do cache; sondas com dados isolados em `target/accept`; passo "segundo projeto" na sonda; checagens de fora mais fortes; versão do Windows no diagnóstico; fechamento do log. `accept --sprint 1` passou duas vezes seguidas; `verify` completo e `accept --sprint 0` com exit 0. Próximo passo: terceira auditoria.
- 2026-12-09 — Sprint 1: primeira auditoria REPROVADA (fluxo do app real nunca executado; dois rótulos de diálogo fora do i18n; sete ajustes menores). Corrigido: sonda de fluxo no app real (`S1-app-fluxo` 8 de 8), i18n dos diálogos, `ae list`, validação da duração do vídeo, controle no teste de long tasks, aviso nativo de falha ao iniciar, `S1-INV-dados`, ADR 0010 itens 9 a 12. Próximo passo: segunda auditoria.
- 2026-12-09 — Sprint 1: `cargo deny` reprovou o `verify` completo por RUSTSEC-2026-0459 no SQLite embutido; `rusqlite` atualizado para 0.43.0 (e689147). Relatório escrito (f2cb3f6). T11 conferida pelo `accept --sprint 0` (S0-A2 6 de 6, S0-INV-dados 0).
- 2026-12-09 — Sprint 1: T10 feita (7ffbae4): CLI `ae`, `accept --sprint 1` com os 7 itens medidos passando (S1-A1 8/8, A2 −3,2%, A3 0,10 s e 0,12x, A4 8/8, A5 122 MB e nenhuma long task), ADR 0010. T11 commitada (95b0d2e), aguardando `accept --sprint 0`. Próximo passo: `verify` completo, os dois `accept`, relatório e auditoria (T12).
- 2026-12-09 — Sprint 1: T01 a T09 feitas (interface com 28 testes Vitest; `verify --quick` exit 0 no commit 25d4529). Próximo passo: S1-T10 (`ae-cli` e `accept --sprint 1`).
- 2026-12-09 — Sprint 0 CONCLUÍDA: segunda auditoria APROVADA; merge em `main` e tag `sprint-00`. Melhorias não bloqueantes do auditor a tratar na Sprint 1: vigiar todo o `%LOCALAPPDATA%` na métrica de dados; erro claro sem `LOCALAPPDATA`; conferir a barra superior na sonda de layout. Próximo passo: Sprint 1.
- 2026-12-09 — Sprint 0: primeira auditoria REPROVADA (dados do WebView2 fora de `ParecerEdit`; S0-A2 sem teste da janela real). Nove pontos corrigidos; segunda auditoria pedida.
- 2026-12-09 — Sprint 0: T01 a T11 feitas; T12 em andamento; `verify` e `accept --sprint 0` com exit code 0; relatório escrito. Próximo passo: auditoria, merge em `main` e tag `sprint-00`.
- 2026-12-09 — Fase 0: diagnóstico, entrevista (14 respostas em `DECISOES.md`), ambiente instalado (`ambiente.md`), repositório criado. Próximo passo: Sprint 0, numa sessão aberta em `C:\dev\pareceredit`.
