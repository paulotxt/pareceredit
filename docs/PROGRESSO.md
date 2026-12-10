# Progresso

> Atualizado pelo agente a cada tarefa. É a fonte da verdade para retomar o trabalho depois de uma interrupção ou compactação de contexto.

- **Fase 0 (entrevista):** CONCLUÍDA (2026-12-09)
- **Escopo:** v1 + v2, Sprints 0 a 11
- **Sprint atual:** 4
- **Tarefa atual:** S4-T12
- **Última verificação completa:** 2026-12-10, `verify` e `accept --sprint 0`, `1`, `2` e `3` com exit code 0, no commit 70d66ba (segundo computador: i5-12400F, RTX 4060); `verify` e `accept --sprint 3` repetidos pela segunda auditoria no commit 51ac912, com exit code 0

## Sprints

Status possíveis: `PENDENTE`, `EM ANDAMENTO`, `EM AUDITORIA`, `CONCLUÍDA`, `CONCLUÍDA COM RESSALVAS`, `BLOQUEADA`, `FORA DO ESCOPO`.

| Sprint | Nome | Status | Início | Fim | Auditor | Relatório | Tag |
|---|---|---|---|---|---|---|---|
| 0 | Fundação e provas técnicas | CONCLUÍDA | 2026-12-09 | 2026-12-09 | APROVADA (2ª auditoria) | [sprint-00.md](sprints/sprint-00.md) | sprint-00 |
| 1 | Esqueleto ponta a ponta | CONCLUÍDA | 2026-12-09 | 2026-12-09 | APROVADA (3ª auditoria) | [sprint-01.md](sprints/sprint-01.md) | sprint-01 |
| 2 | Análise, cortes e timeline básica | CONCLUÍDA COM RESSALVAS | 2026-12-09 | 2026-12-10 | APROVADA COM RESSALVAS (1ª auditoria concluída) | [sprint-02.md](sprints/sprint-02.md) | sprint-02 |
| 3 | Transcrição e edição pelo texto | CONCLUÍDA | 2026-12-10 | 2026-12-10 | APROVADA (2ª auditoria) | [sprint-03.md](sprints/sprint-03.md) | sprint-03 |
| 4 | Legendas | EM ANDAMENTO | 2026-12-10 | | | | |
| 5 | Áudio essencial, receitas e lote | PENDENTE | | | | | |
| 6 | Estabilidade e distribuição da v1 | PENDENTE | | | | | |
| 7 | Sound effects (v2) | PENDENTE | | | | | |
| 8 | Música, ducking e timeline multipista (v2) | PENDENTE | | | | | |
| 9 | Reenquadramento, zoom e cor (v2) | PENDENTE | | | | | |
| 10 | Kit de marca e interoperabilidade (v2) | PENDENTE | | | | | |
| 11 | Estabilidade da v2 e release 2.0 | PENDENTE | | | | | |

## Tarefas da sprint atual

(O agente lista aqui as tarefas da sprint em andamento: `- [ ]` pendente, `- [x]` feita com o hash do commit.)

Sprint 4 (as tarefas das sprints anteriores estão nos relatórios em `docs/sprints/`):

- [x] S4-T01 (b9755fb) — `ae-subtitles`: template JSON versionado (schema), estilo completo (contorno, sombra, caixa ou pílula, caixa alta, destaque de palavra por cor, escala ou fundo, posição na área segura) e paridade nativo/WASM
- [x] S4-T02 (b9755fb) — `ae-subtitles`: animações de entrada e saída (fade, pop, slide, typewriter, palavra a palavra) em função do tempo do bloco
- [x] S4-T03 (002e9f6) — segmentação PT-BR (tradicional e dinâmica, caracteres por linha e por segundo, durações mínima e máxima, sem quebra depois de artigo, preposição ou conjunção) com snapshot de 30 casos (S4-A2)
- [x] S4-T04 (4390309) — blocos de legenda como operações derivadas das palavras que sobrevivem aos cortes; recalculados quando os cortes mudam, fixados preservados (S4-A3); edição de texto, tempo e estilo pontual
- [x] S4-T05 (b9755fb, 2c2cbf0) — os 6 templates da v1 e as fontes OFL (google/fonts, SHA-256 conferido); importação de TTF e OTF com aviso de licença; emojis
- [x] S4-T06 (b797a51) — exportação: legenda gravada na imagem pelo pipe RGBA e `overlay`; SRT, VTT e ASS nos tempos da timeline editada (S4-A5)
- [x] S4-T07 (8c92371) — prévia: módulo WASM com a API real de blocos, camada no player sincronizada por `requestVideoFrameCallback`, áreas seguras de TikTok, Reels e Shorts
- [x] S4-T08 (fc85926) — shell: comandos e tarefas de legendas, templates, fontes e exportação com legendas
- [x] S4-T09 (65f8f89) — interface: botão [LEGENDAS] com estados, aba Legendas (blocos e estilo), galeria de templates renderizada pelo motor
- [x] S4-T10 (1212d83) — CLI: `ae process --captions` e exportação com legendas e arquivos SRT, VTT e ASS
- [x] S4-T11 — `accept --sprint 4` (S4-A1, S4-A4, S4-A5, S4-A6, fluxo no app real)
- [ ] S4-T12 — relatório, auditoria, merge e tag

## Diário

(Entradas curtas, a mais recente primeiro: data, sprint, o que foi feito, próximo passo.)

- 2026-12-10, Sprint 4: T08 (comandos de legenda no shell, fontes importadas em `%APPDATA%\ParecerEdit\fonts`, exportação do app com legenda e SRT/VTT/ASS) e T07 (prévia: worker com o módulo WASM em OffscreenCanvas no tamanho da exportação, tempo de saída calculado como na exportação, áreas seguras). `verify --quick` exit 0; e2e `caption-preview` 2/2. Próximo: T09, interface.

- 2026-12-10 — Sprint 4 iniciada: branch `sprint/04-legendas`, 12 tarefas listadas. Próximo passo: S4-T01.
- 2026-12-10 — Sprint 3 CONCLUÍDA: segunda auditoria APROVADA, sem ressalvas, no commit 51ac912 (`verify` e `accept --sprint 3` com exit code 0 na rodada do auditor; S3-A7 125,7 s). Métricas da Sprint 3 gravadas dessa rodada. Apontamentos não bloqueantes no relatório: `as never` na chave do i18n da fila de revisão (pendência); Templates e Receitas sem feature flag e SQLite aberto pelo caminho, anteriores à sprint. Merge em `main` e tag `sprint-03`. Próximo passo: Sprint 4 (legendas).
- 2026-12-10 — Sprint 3: relatório escrito (4ba13c8). Primeira auditoria REPROVADA só por documentação: todos os critérios técnicos cumpridos na máquina do auditor (verify e `accept --sprint 3` com exit code 0, S3-A7 124,2 s), mas o relatório não listava os arquivos criados e alterados, o `PROGRESSO.md` estava defasado e a linha do S3-A3 não citava os testes. Também apontou a duração fixa na nota do S3-A1 e a exceção de http local no download de modelos (ADR 0013, item 29). Corrigidos. Próximo passo: segunda auditoria.
- 2026-12-10 — Sprint 3: trabalho movido para um segundo computador (i5-12400F, 32 GB, RTX 4060; ambiente preparado com `scripts/preparar-ambiente.ps1`, FFmpeg e CMake pelo winget no escopo do usuário, fixtures geradas de novo, modelo `small-q5_1` baixado com SHA-256 conferido). Primeira rodada: medições de tempo todas aprovadas (S0-A4 1,0; S2-previa-pulos aprovado), mas os quatro `accept` reprovaram o `INV-dados` (o NVENC fazia o driver da NVIDIA criar `%APPDATA%\NVIDIA`) e o Playwright `timeline-edit:211` falhou sempre, também com a máquina ociosa (clique num pixel fixo que o painel lateral pôs na borda de um corte; não era carga do Lightroom). Corrigidos em 70d66ba (ADR 0013 itens 27 e 28). Segunda rodada: `accept` 1, 2 e 3 com exit code 0; `accept 0` saiu com exit 1 uma vez (o app fechou sem gravar o relatório da sonda) e passou 14 de 14 repetido; `verify` falhou uma vez no teste de 60 quadros por segundo (56,4, limiar 58) e passou repetido. A nota do S3-A7 trazia o processador do primeiro computador fixo no código; agora lê o nome do registro. Próximo passo: relatório, auditoria, merge e tag (T13).
- 2026-12-10 — Sprint 3: primeiro `accept --sprint 3` com exit code 0 (9 de 9: WER 0, erro mediano de início 34 ms, vícios e take 1,0, 10 min transcritos em 389 s, fluxo no app 6 de 6, exportação depois de apagar palavras com WER 0); o `verify` completo da mesma rodada falhou no Playwright, porque os testes de navegador não simulavam o comando novo `transcript_view` (corrigido). T03 feita: a faixa de voz de uma mídia com várias faixas é a de mais fala, procurada numa tarefa antes do proxy e das análises; o usuário pode trocar nas Informações. Um teste do download de modelos falhou uma vez por corrida entre o servidor de teste e o cliente (o servidor registrava o pedido depois de responder); corrigido. Próximo passo: `verify` completo e `accept` 3, 2, 1 e 0.
- 2026-12-10 — Sprint 3: T04 a T11 feitas (0f8b536): palavras e transcrições no projeto como comandos; transcrição por trechos de fala com o tempo das palavras pelo DTW (o token é alinhado no fim do som; erro mediano de 35 ms na fixture contra 272 ms lendo o DTW do primeiro token); callback de interrupção próprio, porque o do whisper-rs 0.16 interrompia toda chamada; vícios e takes; edição pelo texto; painel Texto, fila de revisão e modelos nas Configurações; CLI `--transcribe`, `models` e `transcript`; `accept --sprint 3` escrito. Na fixture, pela CLI: 75 de 75 palavras, o take e os dois vícios sugeridos. Próximo passo: `verify` completo e `accept --sprint 3`; depois a T03 (faixa de voz).
- 2026-12-10 — Sprint 3: T01 e T02 feitas (8676011): os oito apontamentos da auditoria da Sprint 2, cada um com teste; o defeito da região rejeitada foi reintroduzido para conferir que os testes o pegam. `verify` completo: tudo passou menos o Playwright, por um teste cuja simulação não punha o proxy na fila como o app faz; corrigido, e os 6 testes de navegador passaram. O teste de quadros por segundo da timeline deu 53,8 numa de três execuções, logo depois de compilações, e 60 nas outras: registrar no relatório. O primeiro `accept --sprint 2` depois da T01 saiu com exit code 1 (`S2-previa-pulos` 47 de 50, três pulos de 1 a 1,5 quadro atrasados no meio da lista), porque rodei `cargo tree`, `cargo search` e scripts durante a medição; a sonda da prévia não abre projeto, então a mudança na fila de análises não a afeta. Repetido sem nada em paralelo: `verify` e `accept` 2, 1 e 0 com exit code 0 (S2-previa-pulos 50 de 50). ADR 0013 aberto. Gerenciador de modelos (S3-T05, núcleo) em ac92465. Próximo passo: palavras no projeto e transcrição (S3-T04, T06).
- 2026-12-10 — Sprint 3 iniciada: branch `sprint/03-transcricao-edicao-texto`, 13 tarefas listadas. Próximo passo: S3-T01.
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
