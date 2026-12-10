# Progresso

> Atualizado pelo agente a cada tarefa. É a fonte da verdade para retomar o trabalho depois de uma interrupção ou compactação de contexto.

- **Fase 0 (entrevista):** CONCLUÍDA (2026-12-09)
- **Escopo:** v1 + v2, Sprints 0 a 11
- **Sprint atual:** 3 (a iniciar)
- **Tarefa atual:** S3-T01, apontamentos da auditoria da Sprint 2 (lista no diário e em `docs/sprints/sprint-02.md`, seção "Auditoria")
- **Última verificação completa:** 2026-12-10, `verify` e `accept --sprint 2` (duas vezes seguidas) com exit code 0, rodados pelo auditor no commit 74ce092; `accept --sprint 0` e `accept --sprint 1` com exit code 0 em 2026-12-09, no commit 044463b

## Sprints

Status possíveis: `PENDENTE`, `EM ANDAMENTO`, `EM AUDITORIA`, `CONCLUÍDA`, `CONCLUÍDA COM RESSALVAS`, `BLOQUEADA`, `FORA DO ESCOPO`.

| Sprint | Nome | Status | Início | Fim | Auditor | Relatório | Tag |
|---|---|---|---|---|---|---|---|
| 0 | Fundação e provas técnicas | CONCLUÍDA | 2026-12-09 | 2026-12-09 | APROVADA (2ª auditoria) | [sprint-00.md](sprints/sprint-00.md) | sprint-00 |
| 1 | Esqueleto ponta a ponta | CONCLUÍDA | 2026-12-09 | 2026-12-09 | APROVADA (3ª auditoria) | [sprint-01.md](sprints/sprint-01.md) | sprint-01 |
| 2 | Análise, cortes e timeline básica | CONCLUÍDA COM RESSALVAS | 2026-12-09 | 2026-12-10 | APROVADA COM RESSALVAS (1ª auditoria concluída) | [sprint-02.md](sprints/sprint-02.md) | sprint-02 |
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

Sprint 2 (as tarefas das sprints anteriores estão nos relatórios em `docs/sprints/`):

- [x] S2-T01 (338cd06) — melhorias da 3ª auditoria da Sprint 1: métrica de dados exige `webview/EBWebView` na pasta isolada e compara o topo das pastas reais; sonda confere a fila pelo `tasksSnapshot`; teste unitário do proxy vindo do cache
- [x] S2-T02 (2c6b34b) — `ae-core`: `Operation`, `OpKind`, `Origin`, `OpState`, `SourceRange`, `Anchor`; `TimeMap` (monotonicidade, ida e volta, duração) com proptest
- [x] S2-T03 (8475cff) — `ae-store`: migração com `operation`, `analysis_record` e `command`; comandos com inverso em transação; desfazer e refazer persistidos (S2-A4)
- [x] S2-T04 (b34e953, com a detecção de cenas da T06) — `ae-analysis`: áudio decodificado uma vez; waveform em pirâmide (binário) e loudness (`ebur128`)
- [x] S2-T05 (18b513a) — `ae-analysis`: VAD (Silero; ADR com o que foi tentado se não rodar em Rust puro) com parâmetros próprios para cortes
- [x] S2-T06 (a01c989; cenas em b34e953) — `ae-analysis`: cenas (`scdet`) e respirações
- [x] S2-T07 (f1fef6c; a fila de tarefas e a retomada ao reabrir entram com o shell, na T10) — análises como tarefas com cache por conteúdo e `AnalysisRecord`; retomada ao reabrir; `algo_version` invalida só a própria análise (S2-A5)
- [x] S2-T08 (7b11c37) — `ae-cuts`: três intensidades e personalizado, margens, pausa mantida, respiração; reprocessar preserva fixados e lembra rejeitados (S2-A1, S2-A2, S2-A3)
- [x] S2-T09 (0bead34) — `ae-export`: exportação com cortes a partir do `TimeMap`, fades nas emendas e atenuação de respiração; validação da duração (S2-A6)
- [x] S2-T10 (dc6f93d) — shell: comandos de análise, cortes, aceitar/rejeitar/ajustar, desfazer/refazer; waveform por trecho (em JSON, só o trecho visível: desvio registrado no ADR 0012, item 13)
- [x] S2-T11 (f158ead) — interface: timeline em Canvas (vídeo, waveform, cortes, playhead, zoom, arraste de bordas), prévia com pulos, botão [CORTES] com estados, painel de intensidade, desfazer/refazer
- [x] S2-T12 (0df7851) — CLI: `ae process --cuts <intensidade>`
- [x] S2-T13 (5de2962, 2f2930d, d22ec0b, c9f4cc9, a22a0a8, 044463b) — `accept --sprint 2` (S2-A1, A2, A5, A6, A7, fluxo no app real e pulos da prévia) e pendências da Sprint 1 (duração de vídeo em MKV/WebM, pastas temporárias dos testes, `ae import` com pastas); autorrevisão antes da auditoria
- [x] S2-T14 (74ce092 e o commit de fechamento que o segue) — relatório, auditoria, merge e tag

## Diário

(Entradas curtas, a mais recente primeiro: data, sprint, o que foi feito, próximo passo.)

- 2026-12-10 — Sprint 2 CONCLUÍDA COM RESSALVAS: auditoria APROVADA COM RESSALVAS no commit 74ce092 (`verify` e dois `accept --sprint 2` com exit code 0; nenhum critério falhou; o S2-A7 passou com o limiar de 58 quadros por segundo na timeline, medido 59,8 e 60,0). Duas tentativas anteriores foram interrompidas sem veredito: o computador entrou em modo de espera, e depois o usuário mandou parar. Merge em `main` e tag `sprint-02`. Apontamentos do auditor que abrem a Sprint 3 (S3-T01): registros de análise quando ela vem do cache; botão [CORTES] sem saída depois de análise que falha ou é cancelada, e análise presa ao sucesso do proxy; métrica de ruído com as três intensidades; testes da camada de projeto do `ae-cuts`; sinal do ganho abaixo de 1 dB na exportação; região rejeitada dentro de uma sugestão maior; origem da imagem na chave de cache das cenas; texto da tela Histórico. Próximo passo: Sprint 3.
- 2026-12-09 — Sprint 2: T05 a T13 feitas. Autorrevisão antes da auditoria achou e corrigiu: áudio que não começa no zero analisado fora do tempo; timeline presa ao playhead e a 39,5 quadros por segundo com escala de 150%; medição de emendas que não tinha como falhar; prévia que contrariava o ADR 0004 sem medição à altura (a prova P1 passou a medir o player do produto: 50 de 50 pulos dentro de 1 quadro, meio quadro adiantados). `verify` completo e `accept` das Sprints 0, 1 e 2 (este duas vezes) com exit code 0 no commit 044463b. ADR 0012 e relatório escritos. Próximo passo: auditoria (S2-T14).
- 2026-12-09 — Sprint 2: T01 a T04 feitas (melhorias da auditoria; operações e mapa de tempo; operações, desfazer/refazer e registros de análise no SQLite, esquema 2; waveform, loudness e cenas). Próximo passo: S2-T05 (VAD). O modelo Silero precisa ser baixado de `snakers4/silero-vad`; aguardando o usuário autorizar o download.
- 2026-12-09 — Sprint 2 iniciada: branch `sprint/02-analise-cortes-timeline`, 14 tarefas listadas. Próximo passo: S2-T01.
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
