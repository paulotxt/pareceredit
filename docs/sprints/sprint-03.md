# Sprint 3 — Transcrição e edição pelo texto

- **Período:** 2026-12-10
- **Branch:** `sprint/03-transcricao-edicao-texto`
- **Resultado:** CONCLUÍDA; segunda auditoria APROVADA, sem ressalvas.

## O que foi feito

Pela ordem das entregas de `docs/SPRINTS.md`:

1. **Gerenciador de modelos** (`ae-transcribe/src/models.rs`): manifesto com URL, SHA-256, tamanho, licença, memória mínima e preset de alinhamento de cada modelo; download que continua de onde parou, retoma sozinho uma conexão que cai e só instala o arquivo depois de conferir tamanho e SHA-256; importação de um arquivo que o usuário já tem, com as mesmas conferências; remoção; escolha do modelo pelo perfil de hardware (memória e placa de vídeo dedicada lidas do sistema). Na interface, em Configurações.
2. **Transcrição** (`ae-transcribe/src/transcript.rs`): só os trechos em que o detector ouviu fala vão para o modelo, em janelas de até 28 s, lidas enquanto o FFmpeg decodifica; no prompt, hesitações escritas e o glossário do projeto; o tempo de cada palavra vem do alinhamento do modelo (DTW) e é ajustado à fala detectada; a confiança vem da probabilidade dos tokens; o resultado fica no cache e entra no projeto como um comando, que pode ser desfeito.
3. **Painel de transcrição** sincronizado com o player: a palavra que está tocando fica marcada; um clique leva o player até ela.
4. **Edição pelo texto:** selecionar e apagar palavras corta o vídeo onde elas estão; restaurar desfaz; um clique duplo corrige uma palavra sem mexer nos cortes.
5. **Vícios de linguagem e takes repetidos** (`ae-cuts/src/speech.rs`), como sugestões de corte, com ação de um clique no painel.
6. **Fila de revisão:** cortes de silêncio no limite, vícios, takes e palavras com baixa confiança, com `A`, `R` e as setas.
7. **Buscar e substituir** no texto, sem mexer nos cortes.
8. **CLI:** `ae process --transcribe`, `ae models` e `ae transcript`.
9. **Faixa de voz:** numa mídia com várias faixas de áudio, o detector de fala roda em cada faixa (cada resultado no cache, como qualquer análise) e a faixa com mais fala vira a voz, antes do proxy e das análises. A escolha fica no projeto (detectada ou do usuário) e pode ser trocada no painel de informações; a CLI faz o mesmo antes de analisar.

Antes das entregas, os oito apontamentos da auditoria da Sprint 2 (seção "Auditoria" de `docs/sprints/sprint-02.md`).

## Arquivos criados e alterados

Lista completa: `git diff --name-status main...sprint/03-transcricao-edicao-texto`.

<!-- arquivos:inicio -->
| Área | Arquivos |
|---|---|
| `(raiz)` | 2 |
| `apps/desktop` | 37 |
| `crates/ae-analysis` | 5 |
| `crates/ae-cli` | 2 |
| `crates/ae-core` | 4 |
| `crates/ae-cuts` | 7 |
| `crates/ae-export` | 1 |
| `crates/ae-media` | 4 |
| `crates/ae-store` | 6 |
| `crates/ae-tasks` | 1 |
| `crates/ae-transcribe` | 9 |
| `docs` | 11 |
| `xtask` | 5 |

94 arquivos em relação ao `main`.
<!-- arquivos:fim -->

Arquivos novos (30):

- Núcleo: `crates/ae-core/src/words.rs`, `crates/ae-store/src/words.rs`, `crates/ae-cuts/src/{speech,text}.rs`, `crates/ae-analysis/src/voice.rs`
- Transcrição: `crates/ae-transcribe/src/{models,transcript}.rs`, `crates/ae-transcribe/src/platform/{mod,windows}.rs`
- Shell: `apps/desktop/src-tauri/src/{transcription,settings}.rs`
- Interface: `apps/desktop/src/features/transcript/TranscriptPanel.tsx`, `review/ReviewQueue.tsx`, `settings/ModelsSettings.tsx`, `history/HistoryView.tsx`, `player/ProxyWaiting.tsx`, cada um com o seu `.test.tsx`
- Testes: `crates/ae-transcribe/tests/models.rs`, `crates/ae-cuts/tests/{text,project}.rs`, `crates/ae-analysis/tests/voice.rs`
- Verificação: `xtask/src/sprint03.rs`
- Documentos: `docs/adr/0013-decisoes-da-sprint-3.md`, `docs/sprints/sprint-03.md`, `docs/sprints/sprint-03-metricas.json`, `docs/CONTINUAR-EM-OUTRO-PC.md`

Principais arquivos alterados:

- `crates/ae-core/src/{ops,project}.rs` e `crates/ae-store/src/{edits,project}.rs`: palavras e transcrição como comandos com inverso; escolha da faixa de voz (migração 3)
- `crates/ae-cuts/src/{project,reprocess}.rs`: cortes ancorados em palavras; região rejeitada só para o próprio módulo
- `crates/ae-analysis/src/run.rs`: análises sobre a faixa de voz; registros também quando a análise vem do cache
- `crates/ae-transcribe/src/whisper.rs` e `models.json`: alinhamento DTW e callback de interrupção próprio
- `crates/ae-media/src/{ffmpeg,decode,probe}.rs`: cache do driver da GPU dentro de `ParecerEdit`
- `crates/ae-export/src/export.rs`: sinal do ganho abaixo de 1 dB
- `apps/desktop/src-tauri/src/{commands,state,dto,edits,probe,lib}.rs` e `apps/desktop/src/{bindings.ts,lib/backend.ts,store/app.ts,store/ui.ts}`: comandos e tarefas novos
- `apps/desktop/src/features/layout/AppShell.tsx`, `media/InfoPanel.tsx`, `cuts/CutsPanel.tsx`, `settings/SettingsView.tsx`, `i18n/locales/pt-BR.json`: painel lateral com abas, seletor de faixa de voz, modelos
- `crates/ae-cli/src/main.rs`: `ae process --transcribe`, `ae models`, `ae transcript`
- `xtask/src/{accept,main,sprint00,sprint02}.rs`: `accept --sprint 3` e ajustes das métricas anteriores
- Outros alterados: `Cargo.lock`, `THIRD_PARTY.md`, `apps/desktop/e2e/{proxy-progress,timeline-edit,timeline-fps}.spec.ts`, `apps/desktop/src-tauri/Cargo.toml`, `apps/desktop/src/features/cuts/CutsPanel.test.tsx`, `apps/desktop/src/features/layout/AppShell.test.tsx`, `apps/desktop/src/features/probe/flowProbe.ts`, `apps/desktop/src/lib/types.ts`, `apps/desktop/src/store/app.test.ts`, `apps/desktop/src/test/fixtures.ts`, `crates/ae-cli/Cargo.toml`, `crates/ae-tasks/src/cancel.rs`, `crates/ae-transcribe/Cargo.toml`, `docs/DECISOES.md`, `docs/adr/0012-decisoes-da-sprint-2.md`, `docs/sprints/sprint-0{0,1,2}-metricas.json`

## Resultados

Rodadas finais no segundo computador (i5-12400F, 32 GB, RTX 4060), commit 70d66ba (o `accept --sprint 3` repetido em 628986d, que só muda a nota do S3-A7):

- `cargo xtask verify`: exit code 0 (rustfmt, clippy, testes Rust, eslint, typecheck, prettier, Vitest, Playwright, licenças npm, `cargo deny`).
- `cargo xtask accept --sprint 0`: exit code 0, 14 de 14 (S0-A4 1,0).
- `cargo xtask accept --sprint 1`: exit code 0, 9 de 9.
- `cargo xtask accept --sprint 2`: exit code 0, 19 de 19 (S2-previa-pulos 50 de 50; S2-A7-timeline 60,0 quadros por segundo).
- `cargo xtask accept --sprint 3`: exit code 0, 10 de 10.
- Segunda auditoria, no commit 51ac912: `verify` e `accept --sprint 3` com exit code 0, 10 de 10. As métricas de `sprint-03-metricas.json` e da tabela abaixo são dessa rodada.




<!-- metricas:inicio -->
| Métrica | Medido | Meta | Situação | Nota |
|---|---|---|---|---|
| S3-A1 | WER 0,0 | ≤ 0,10 | ok | 75 palavras ouvidas, 75 no gabarito; `small-q5_1` na CPU, 9,2 s para 43 s de fala |
| S3-A2 | 34 ms | ≤ 80 ms | ok | 75 de 75 palavras pareadas; 90% dentro de 148 ms; pior 201 ms |
| S3-A3 | WER 0,0 | ≤ 0,10, e os cortes são as palavras apagadas | ok | 65 palavras ouvidas na exportação; 10 palavras apagadas em 2 cortes, exatamente elas removidas, desfeito e refeito |
| S3-A4 | 1,0 | precisão ≥ 0,9 e revocação ≥ 0,7 | ok | precisão 1,00 (2 de 2), revocação 1,00 (2 de 2); os cortes não tiram nada das palavras vizinhas; a fixture tem só 2 vícios |
| S3-A5 | 1 de 1 | = 1, sem outra sugestão de take | ok | corte de 5,10 a 8,01 s sobre o take de 5,10 a 7,10 s; o take de 8,00 s fica |
| S3-A7 | 125,7 s | ≤ 600 s (perfil CPU, modelo small) | ok | 1014 palavras, 101 por minuto; 4,77x o tempo real no i5-12400F |
| S3-faixa-voz | faixa 2 | = 2 | ok | faixa 2 de 2 gravada como detectada; 5 cortes achados na fala dela (a outra faixa é um tom de 220 Hz) |
| S3-app-fluxo | 6 de 6 | = 6 | ok | passos abaixo |
| S3-INFO-reais | — | informativa | — | nenhuma amostra real listada em `config-local/amostras-reais.txt` neste computador |
| S3-INV-dados | 0 entradas | = 0 | ok | 166 arquivos em `ParecerEdit`, perfil do WebView2 incluído |

Fixtures sem alteração (`fixtures_unchanged: true`).
<!-- metricas:fim -->

<!-- passos:inicio -->
Passos de `S3-app-fluxo`, no app compilado:

1. **Importar um modelo:** `small-q5_1` copiado e conferido em 571 ms, e passa a ser o modelo em uso.
2. **Transcrever:** 75 palavras em 8173 ms, num passo que pode ser desfeito.
3. **Apagar palavras:** 10 palavras apagadas viram 2 cortes (9 de uma frase e 1 sozinha); desfeito e refeito.
4. **Exportar sem as palavras:** 1683 ms.
5. **Corrigir e substituir:** 1 palavra corrigida e 2 substituídas, sem mexer nos cortes; as duas ações desfeitas.
6. **Vícios e takes:** 2 vícios e 1 take sugeridos; aceitar o take remove as 4 palavras dele; desfeito.
<!-- passos:fim -->

## Critérios de aceite

| Critério | Situação | Evidência |
|---|---|---|
| C1 | cumprido | `cargo xtask verify` com exit code 0 |
| C2 | cumprido | busca por `todo!(`, `unimplemented!(`, `TODO` e `FIXME` no código de produção sem resultado |
| C3 | cumprido | `fixtures_unchanged: true` nos quatro `accept` |
| C4 | cumprido | este relatório e `docs/PROGRESSO.md` |
| C5 | cumprido | textos novos em `pt-BR.json`; os testes de componente procuram os textos pelo catálogo |
| S3-A1 [M] | cumprido | métrica `S3-A1` (WER 0); amostras reais sem gabarito, ver `S3-INFO-reais` e ADR 0013, item 26 |
| S3-A2 [M] | cumprido | métrica `S3-A2` (34 ms) |
| S3-A3 | cumprido | `crates/ae-cuts/tests/text.rs`: `deleting_words_cuts_exactly_them` e `restoring_words_shrinks_or_removes_the_cut_and_refuses_suggestions_over_them`; métrica `S3-A3` e passos 3 e 4 de `S3-app-fluxo` |
| S3-A4 [M] | cumprido | métrica `S3-A4` |
| S3-A5 [M] | cumprido | métrica `S3-A5` |
| S3-A6 | cumprido | `crates/ae-transcribe/tests/models.rs`: `a_download_stopped_half_way_goes_on_from_where_it_was`, `a_connection_that_drops_is_picked_up_again_by_itself`, `a_file_with_the_wrong_sha256_is_refused_and_removed`, `a_model_is_imported_from_a_file_without_any_network` |
| S3-A7 [M] | cumprido | métrica `S3-A7` (125,7 s para 600 s) |

## Auditoria

- **Primeira auditoria (4ba13c8): REPROVADA**, só por C4. Os critérios técnicos passaram na máquina do auditor (`verify` e `accept --sprint 3` com exit code 0; S3-A7 em 124,2 s). Apontamentos e o que foi feito:
  1. O relatório não listava os arquivos criados e alterados: seção "Arquivos criados e alterados" acrescentada.
  2. `PROGRESSO.md` defasado (status da sprint, commits da90d96 e 628986d sem tarefa, última verificação): corrigido.
  3. A linha do S3-A3 não citava o teste automatizado: cita `crates/ae-cuts/tests/text.rs`.
  4. O `accept` da auditoria regravou `sprint-03-metricas.json`: descartado; ficam as métricas da rodada de 628986d, as que este relatório mostra.
  5. Nota do S3-A1 com "44 s" fixo no código: agora usa o fim da última palavra do gabarito.
  6. `check_url` aceita http sem TLS para a própria máquina: registrado no ADR 0013, item 29 (os testes de integração não compilam com `cfg(test)`; o manifesto é embutido e o SHA-256 é sempre conferido).
- **Segunda auditoria (51ac912): APROVADA**, sem ressalvas. `verify` e `accept --sprint 3` com exit code 0 na rodada do auditor; as seis correções conferidas. Apontamentos não bloqueantes: métricas e relatório ainda com a nota antiga do S3-A1 (resolvido gravando as métricas da rodada da auditoria, que já roda o código novo); arquivos alterados sem nome no relatório (linha "Outros alterados" acrescentada); o `as never` da fila de revisão (em Pendências); e duas observações anteriores à sprint (Templates e Receitas com estado vazio sem feature flag; o SQLite abre o projeto pelo caminho, exceção do ADR 0010, item 9).

## Problemas encontrados

- **Medições de tempo no primeiro computador.** Com o Lightroom do usuário ocupando a CPU, S0-A4 deu 0,82 e 0,86 (meta 0,95) e S2-previa-pulos 47 de 50 (meta 48). No segundo computador, ocioso, deram 1,0 e 50 de 50. A sonda da prévia não usa código alterado nesta sprint.
- **Playwright `timeline-edit:211` falhava sempre**, nos dois computadores, e não por carga: o painel lateral desta sprint deixou a linha do tempo com 608 pixels, e o clique fixo em x = 300 caía na borda do corte de 30 s. Corrigido em 70d66ba (ADR 0013, item 28).
- **`INV-dados` reprovado no segundo computador:** o NVENC fazia o driver da NVIDIA criar `%APPDATA%\NVIDIA\ComputeCache`. Corrigido em 70d66ba com `CUDA_CACHE_PATH` em todo processo do FFmpeg e do FFprobe (ADR 0013, item 27).
- **A nota do S3-A7 trazia o processador do primeiro computador fixo no código.** Agora lê o nome do registro (628986d).
- **Duas falhas isoladas, que não se repetiram:** um `accept --sprint 0` em que o app fechou sem gravar o relatório da sonda de layout (repetido: 14 de 14), e um `verify` em que o teste de quadros por segundo da timeline mediu 56,4 (limiar 58; repetido: aprovado, e o `accept --sprint 2` mediu 60,0). Registradas para o auditor; nenhuma mudança de critério.
- **Teste do download de modelos intermitente:** corrida entre o servidor de teste e o cliente (o servidor registrava o pedido depois de responder). Corrigido em f0ac46d.
- **Callback de interrupção do whisper-rs 0.16 interrompia toda chamada:** substituído por um callback próprio (ADR 0013, item 15).
## Pendências

- **Amostras reais:** a métrica informativa `S3-INFO-reais` não rodou no segundo computador, porque `config-local/amostras-reais.txt` ficou no primeiro.
- **Tempos das palavras calibrados em voz sintética:** em fala real o erro de início deve ser maior; não há gabarito de tempo para as amostras reais (ADR 0013, Consequências).
- **Fixture de vícios com só 2 vícios:** precisão e revocação medidas sobre poucos casos.
- **Metas de desempenho calibradas no i7-1165G7:** neste computador mais rápido elas passam com folga; a reprodução no primeiro computador, ocioso, não foi repetida.
- **Motivo da fila de revisão sem checagem de tipo no i18n:** `ReviewQueue.tsx` usa `as never` na chave `review.kind.*`; um motivo novo sem tradução apareceria como a própria chave. Tipar o motivo como união (apontado pela segunda auditoria).
