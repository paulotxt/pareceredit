# Sprint 5 — Áudio essencial, receitas e lote

- **Período:** 2026-12-10
- **Branch:** `sprint/05-audio-receitas-lote`
- **Resultado:** CONCLUÍDA COM RESSALVAS; auditoria APROVADA COM RESSALVAS (1ª auditoria).
- **Ressalva:** a metade da fala do S5-A2 ficou reprovada pela regra original (−1,03 LU; meta ±1,0), e o `accept --sprint 5` sai com exit code 1 só por ela.
- **Por que sem mais ciclos:** a medição é determinística e o auditor a reproduziu exata. Ela só mudaria com um ganho de compensação, que o item 10 rejeita. Mais ciclos de auditoria não mudariam o número.
- **Onde está a análise:** a correção da medição e o critério proposto estão no ADR 0015, item 37.

## O que foi feito

Pela ordem das entregas de `docs/SPRINTS.md`:

1. **Cadeia da voz** (`crates/ae-audio`):
   - passa-altas de 80 Hz e DeepFilterNet3 na linha do tempo da fonte, com cache;
   - EQ do preset, compressor com limiar relativo à voz, normalização linear em duas passagens (até três correções) e limitador true peak a −1,5 dBFS em 192 kHz, depois dos cortes;
   - o modelo DFN3 vai embutido; a inferência foi portada do `deep_filter` 0.5.6 para o tract 0.23, porque o tract 0.19 tem a RUSTSEC-2026-0217 (ADR 0015, itens 1 a 6).
   - Presets: Voz natural, Podcast, Entrevista, Institucional e Cinematográfico. O alvo de redes sociais (−14 LUFS) fica na cadeia, não no preset de exportação.
   - Toda exportação com a cadeia é medida de novo: loudness a ±0,5 LU do alvo e true peak de até −1 dBTP.
2. **Antes/depois, medidor e botão [ÁUDIO]:**
   - aba Áudio com perfil, redução de ruído, alvo e medidor de loudness momentâneo;
   - prévia da voz tratada renderizada numa tarefa cancelável (`ae_audio::preview`);
   - o player toca o vídeo e um `<audio>` com a voz tratada, e o bypass só troca qual dos dois está mudo. A deriva é corrigida pela velocidade (até ±5%), sem seek (ADR 0015, item 33).
3. **Receitas** (`crates/ae-batch`):
   - um JSON versionado por receita em `%APPDATA%\ParecerEdit\recipes`, com os passos (cortes, transcrição, legendas, áudio) e as opções de exportação;
   - salvar, editar, apagar e aplicar, na CLI e no app (tela Receitas, que deixa de ser marcador).
4. **Lote:**
   - `run_batch` processa uma lista de arquivos sem interação, com projeto do lote na pasta de destino e relatório JSON por arquivo;
   - a falha de um arquivo não para os outros, e o lote pode ser cancelado;
   - um arquivo truncado é detectado decodificando o áudio até o fim;
   - no app, o lote roda como tarefa, com um evento por arquivo.
5. **Presets de exportação:** Original, 1080p, 4K, Vertical 1080×1920 (centro da imagem) e Teste rápido 540p. FPS (até 120), qualidade constante ou bitrate, e pasta de destino. No app, ficam num diálogo de exportação (Ctrl+E) que lembra a última escolha.
6. **CLI:**
   - `ae recipes list|show|save|delete`;
   - `ae batch <pasta> --recipe <nome>`;
   - `ae process --audio <preset> [--denoise] [--loudness]` e `--export-preset/--fps/--quality/--bitrate`.
7. **Apontamentos da auditoria da Sprint 4 (S5-T01):**
   - os nomes dos templates da v1 passam pelo i18n (`captions.templates.<id>`; Highlight virou "Destaque" e Social Media virou "Redes sociais");
   - a sonda do S4-A4 mede também o pop do template de redes sociais.
8. **Exportação do app** pela mesma função da CLI e do lote (`ae_batch::export_edits`), o que inclui a cadeia da voz.

## Arquivos criados e alterados

Lista completa: `git diff --stat main..sprint/05-audio-receitas-lote`. Principais:

- **`crates/ae-audio` (novo):**
  - `loudness.rs` e `chain.rs`: medição e cadeia;
  - `denoise.rs`: o porte do DFN3;
  - `prepare.rs`: estágio da voz em cache;
  - `commands.rs`: operação `AudioChain`;
  - `preview.rs`: prévia;
  - `models/deepfilternet3/`, com `SHA256SUMS`;
  - testes em `tests/`.
- **`crates/ae-batch` (novo):** `pipeline.rs` (pipeline sem interação, tirado da CLI), `recipe.rs`, `batch.rs` e testes.
- **`crates/ae-export`:** `presets.rs` (presets, FPS, qualidade e bitrate), a cadeia da voz no grafo da exportação (`export.rs`, `cut_graph.rs`) e a validação de loudness e true peak (`validate.rs`).
- **`crates/ae-media`:** decodificação de áudio para o estágio da voz (`decode.rs`), escolha de encoder com bitrate (`encoder.rs`) e opções de transcodificação para FPS, qualidade e bitrate (`transcode.rs`).
- **`crates/ae-cli`:** comandos `recipes` e `batch`, opções de áudio e de exportação.
- **`apps/desktop/src-tauri/src`:**
  - `audio.rs` e `batch.rs` (novos);
  - `commands.rs`: exportação com opções;
  - `dto.rs`: eventos, tarefas e erros novos;
  - `transcription.rs`;
  - `bindings.ts` regenerado.
- **`apps/desktop/src`:**
  - `features/audio/AudioPanel.tsx`, `features/export/ExportDialog.tsx` e `features/batch/RecipesView.tsx` (novos);
  - `features/player/Player.tsx`: voz tratada sincronizada;
  - `features/captions/template.ts`: `templateLabel`;
  - stores, `lib/backend.ts` e `pt-BR.json`.
- **`apps/desktop/e2e`:** `audio-bypass.spec.ts` (novo); as outras specs respondem `audio_view`.
- **`xtask/src`:**
  - `sprint05.rs` (novo);
  - `sprint04.rs`: a sonda da prévia recebe o template;
  - `accept.rs`.
- **Documentos e licenças:** `docs/adr/0015-decisoes-da-sprint-5.md`, `docs/PROGRESSO.md`, `docs/BLOQUEIOS.md` (B4 resolvido), `docs/DECISOES.md`, `THIRD_PARTY.md` e `deny.toml`.

## Resultados

Rodadas finais no segundo computador (i5-12400F, 32 GB, RTX 4060):

- **`cargo xtask verify` (completo):** exit code 0. Inclui rustfmt, clippy, 366 testes Rust, eslint, typecheck, prettier, Vitest (19 arquivos, 121 testes), Playwright (10 de 10), licenças npm e `cargo deny`.
- **`cargo xtask accept --sprint 4`, de novo:** exit code 0, 9 de 9. O fluxo do app exporta pelo comando reescrito.
- **`cargo xtask accept --sprint 5`:** exit code 1, 10 de 11 (commit f3d8a38). A única reprovação é `S5-A2-speech`, mantida como medida. As métricas de `sprint-05-metricas.json` e da tabela abaixo são dessa rodada.

<!-- metricas:inicio -->
| Métrica | Medido | Meta | Situação | Nota |
|---|---|---|---|---|
| S5-A1-lufs | 0,072 LU | ≤ 0,5 | ok | 18 de 18 exportações (5 presets e o alvo de redes sociais, nas 3 fixtures de fala, inclusive a da pasta com acento); pior: redes sociais −14,07 |
| S5-A1-truepeak | −1,483 dBTP | ≤ −1 | ok | as mesmas 18 exportações |
| S5-A2-noise | −19,8 dB | ≤ −15 | ok | RMS de 8 pausas (6,3 s) de `fala-ruido-snr10.mp4`, regra do ADR 0015, item 7 |
| S5-A2-speech | −1,03 LU | ±1,0 | **FALHA** | regra do item 7 (referência: entrada ruidosa do estágio); +0,80 LU dessa diferença é o ruído dentro das palavras, que o modelo tira (item 37) |
| S5-A2-speech-vs-clean | −0,23 LU | ±1,0 (proposto no item 37) | ok | palavras tratadas da fixture ruidosa contra as palavras limpas de que ela foi feita; na fixture limpa, o estágio muda a fala em −0,25 LU |
| S5-A3 | 3 arquivos | 3 de 3, e a cópia danificada falhando sozinha | ok | `ae batch` com cortes, Podcast e 1080p; 3 feitas e validadas, 1 falha ("only 10.9 s of its 44.3 s can be read") |
| S5-A4 | 0 interrupções | = 0 | ok | 120 quadros em 1,98 s, mídia avançou 1,98 s, maior passo 18 ms, deriva média −11 ms e máxima 56 ms, 0 seeks da voz, 0 eventos |
| S5-T01-pop-S4-A4 | 100% | ≥ 97% | ok | template de redes sociais (pop); 4 passadas de 449 quadros, 135 redesenhos por passada com camada, 0 descartados, 0 long tasks |
| S5-T01-pop-S4-previa-sincronia | 100% | ≥ 95% | ok | todo quadro apresentado teve o próprio quadro de legenda desenhado |
| S5-INV-dados | 0 entradas | = 0 | ok | 168 arquivos em `ParecerEdit`, perfil do WebView2 incluído |

Fixtures sem alteração (`fixtures_unchanged: true`).
<!-- metricas:fim -->

## Critérios de aceite

| Critério | Situação | Evidência |
|---|---|---|
| C1 | cumprido | `cargo xtask verify` com exit code 0 |
| C2 | cumprido | busca por `todo!(`, `unimplemented!(`, `TODO` e `FIXME` no código de produção sem resultado |
| C3 | cumprido | `fixtures_unchanged: true` no `accept --sprint 5` |
| C4 | cumprido | este relatório e `docs/PROGRESSO.md` |
| C5 | cumprido | textos novos em `pt-BR.json` (`audio.*`, `export.*`, `recipes.*`, `batch.*`, `captions.templates.*`, erros e tarefas) |
| S5-A1 [M] | cumprido | `S5-A1-lufs` (0,072 LU) e `S5-A1-truepeak` (−1,483 dBTP) |
| S5-A2 [M] | **cumprido em parte (ressalva)** | piso de ruído −19,8 dB (cumprido). Fala −1,03 LU pela regra do item 7 (reprovada por 0,03 LU). Pelo critério proposto no item 37, contra a fala limpa: −0,23 LU |
| S5-A3 [M] | cumprido | `S5-A3`, e `crates/ae-batch/tests/batch.rs` (`a_damaged_file_fails_alone`, `a_cancelled_batch_reports_the_files_it_did_not_finish`) |
| S5-A4 | cumprido | `S5-A4` (Playwright `audio-bypass.spec.ts`; 0 pausas, 0 eventos, 0 seeks da voz) |

## Ressalvas

- **S5-A2, metade da fala.**
  - **Medição real:** −1,03 LU pela regra fixada no ADR 0015, item 7, antes de escolher parâmetros. A referência é a entrada do estágio, ainda com ruído.
  - **Causa:** a fixture ruidosa é a `fala-base.mp4` mais ruído branco, amostra a amostra. As palavras da entrada ruidosa ficam 0,80 LU mais altas que as limpas, e o DeepFilterNet tira esse ruído. A regra conta essa remoção como perda de fala. A mudança da própria fala é de −0,23 LU; na fixture limpa, de −0,25 LU.
  - **O que estava errado:** a frase do item 7 sobre a fonte limpa estava invertida, e a causa do item 9 estava errada no agregado. Os dois foram corrigidos no item 37.
  - **Alternativa adotada:** nada muda no produto. Não há ganho de compensação (item 10). A métrica original fica no relatório como foi medida, reprovada.
  - **Critério proposto:** a mudança da fala é medida contra a fala limpa de que a fixture foi feita, com a mesma meta de ±1 dB (`S5-A2-speech-vs-clean`). A métrica reprova se o modelo abaixar ou danificar a fala.
  - **Limite:** o critério proposto só existe com fixture sintética. Numa gravação real não há fala limpa de referência.
  - **O que não muda:** o critério de `SPRINTS.md` continua como está até alguém aceitar a proposta.

## Problemas encontrados

- **O DeepFilterNet original fixa o tract 0.19, que tem a RUSTSEC-2026-0217.** A inferência foi portada para o tract 0.23 e conferida contra o original com a mesma entrada (ADR 0015, itens 2 e 3).
- **Um arquivo truncado passava pela análise.** Ele falhava só no fim, com "os cortes removem tudo". O lote agora decodifica o áudio até o fim antes de processar (item 29).
- **O downmix estéreo→mono do FFmpeg soma +3 dB.** A prévia media −13 LUFS para um alvo de −16. A prévia e a exportação passaram a usar um canal só (`pan=mono|c0=c0`) e cópia explícita para estéreo (item 12).
- **S5-A4 instável no `verify` completo:**
  - **Sintoma:** com a máquina carregada, 2 de 3 execuções tiveram eventos `waiting` na voz. Cada correção de deriva por seek era um pequeno corte audível.
  - **Correção:** a deriva passou a ser corrigida pela velocidade (média de 10 quadros, até ±5%; seek só acima de 250 ms).
  - **Resultado:** 4 de 4 execuções seguidas e o `verify` completo sem eventos e sem seek.
  - **Na métrica:** um seek da voz agora conta como interrupção.
- **Shell novo quebrou specs da Sprint 4.** O shell agora pede `audio_view`, e as specs de Playwright anteriores não simulavam esse comando: o `timeline-fps` mostrava o aviso "command not simulated". As cinco specs passaram a responder.
- **Passada com pop no S4-A1:**
  - **Sintoma:** com o pop do template de redes sociais, a paridade da prévia passou (0,035%), mas o controle "um quadro antes" pegou só 12 de 20.
  - **Causa:** entre as transições, o pop fica parado. Então o quadro anterior é igual ao atual, e o controle não tem o que distinguir.
  - **Decisão:** o controle precisa de uma cena que mude a cada quadro amostrado, como a do Highlight. A passada com pop ficou só com as medidas de reprodução (S4-A4 e sincronia), que eram o apontamento da auditoria. Isso foi decidido depois de ver o resultado e está registrado aqui; o S4-A1 com Highlight segue no `accept --sprint 4` (0,037%, controle 20 de 20).

## Pendências

- **S5-A2:** aceitar ou recusar o critério proposto no ADR 0015, item 37.
- **Tamanho do cache da voz:** 11,5 MB por minuto (1,4 GB para 2 horas). Revisão na Sprint 6, com o perfil de memória e disco (item 20).
- **Metas medidas só no segundo computador** (i5-12400F, RTX 4060). No primeiro (i7-1165G7), o DeepFilterNet e o lote não foram medidos.
- **Emojis sem fonte** e **bordas de bloco não arrastáveis** continuam como na Sprint 4.
- **Voz tratada passando por cortes sem teste de interface:** o S5-A4 toca sem cortes. Cada pulo de corte faz um seek da voz junto com o vídeo. Falta um Playwright com 2 ou 3 cortes que meça a deriva depois de cada pulo (auditoria, apontamento 5).
- **Glossário ilegível ignorado** em `crates/ae-batch/src/pipeline.rs` (vindo da CLI, anterior à sprint): deve aparecer no log e no relatório (auditoria, apontamento 6).
- **Erro do lote por código:** o erro de cada arquivo aparece como "Detalhe técnico", em inglês. `BatchError::Truncated` merece uma mensagem própria em português, o que pede um código de erro no `FileReport`.

## Auditoria

- **Auditoria (da46600): APROVADA COM RESSALVAS.** O auditor rodou o `verify` completo (exit code 0: 366 testes Rust, 121 Vitest, 10 de 10 Playwright) e o `accept --sprint 5` (exit code 1, única reprovação `S5-A2-speech`). Conferiu as fixtures por SHA-256 antes e depois.
- **Checagem independente do S5-A2:** ffmpeg com biquads K e numpy.
  - Palavras: limpas −22,544, ruidosas −21,742 e tratadas −22,772 dB K.
  - Ruído isolado dentro das palavras: −29,4 dB K; correlação entre fala e ruído −0,004.
  - Decomposição confirmada: −1,030 = −0,802 + −0,228.
  - Ressalva aceita, sem critério afrouxado.
- Apontamentos, todos não bloqueantes, e o que foi feito:
  1. **Nomes de saída do lote colidiam:** `a\x.mp4` e `b\x.mp4` gravavam no mesmo `x - receita.mp4`, e o relatório dava os dois como feitos. Corrigido: um arquivo que repete um nome do mesmo lote vira `x (2) - receita.mp4`. Há teste unitário, e o teste do lote ganhou um arquivo de mesmo nome numa subpasta (3 feitas, 3 saídas distintas, 1 falha).
  2. **A decodificação da conferência de arquivo inteiro não ouvia o cancelamento:** agora recebe o token do lote.
  3. **Erro de cada arquivo cru na tela do lote:** agora vai por `errors.detail`. A mensagem própria para arquivo truncado ficou em Pendências.
  4. **Métrica proposta do S5-A2 um pouco otimista**, e o item 9 contradito: limite registrado no item 37 (mudança real perto de −0,31 dB), frase do item 9 retirada.
  5. **Voz tratada por cortes sem teste:** em Pendências.
  6. **Glossário ilegível ignorado:** em Pendências.
  7. **Relatório com resultado antes da auditoria e contagem de arquivos:** corrigidos.
  8. **PROGRESSO e ADR 0015 com status antigos:** atualizados; ADR 0015 aceito.
  9. **Passada com pop sem o controle do S4-A1:** aceita como declarada em "Problemas encontrados".
