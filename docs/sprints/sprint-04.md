# Sprint 4 — Legendas

- **Período:** 2026-12-10
- **Branch:** `sprint/04-legendas`
- **Resultado:** CONCLUÍDA; auditoria APROVADA, sem ressalvas.

## O que foi feito

Pela ordem das entregas de `docs/SPRINTS.md`:

1. **Motor de legendas** (`crates/ae-subtitles`), compilado para nativo e para `wasm32-unknown-unknown` com os mesmos bytes de saída (métrica `S4-paridade`): template JSON versionado e validado (fonte, peso, tamanho, cor, caixa alta, contorno, sombra, caixa ou pílula, posição, destaque da palavra por cor, escala ou fundo), animações de entrada e saída (fade, pop, slide, typewriter, palavra a palavra) em função do tempo do bloco, e uma chave de quadro (`Scene::frame_key`) que diz quando a imagem muda, para reaproveitar o quadro anterior.
2. **Os 6 templates da v1** (Minimalista, Highlight, Social Media, Institucional, Cinematográfico, Podcast) e as fontes OFL (Poppins, Anton, DM Serif Display, baixadas de google/fonts com SHA-256 conferido, em `assets/fonts`). A galeria de templates é desenhada pelo próprio motor, num worker.
3. **Painel de estilo** (fonte, tamanho, cores, contorno, sombra, fundo, posição, destaque, animação) e **importação de fontes** TTF e OTF para `%APPDATA%\ParecerEdit\fonts`, com licença, URL, copyright e bits de incorporação mostrados, e aviso quando a fonte declara uso restrito.
4. **Segmentação PT-BR** (`ae-subtitles/src/segment.rs`), tradicional e dinâmica: caracteres por linha e por segundo, durações mínima e máxima, pausa e fim de frase fecham o bloco, sem quebra depois de artigo, preposição ou conjunção. **Blocos derivados das palavras que sobrevivem aos cortes** (`crates/ae-captions`), recalculados quando os cortes mudam.
5. **Edição de blocos:** dividir na palavra, juntar com o próximo, quebrar a linha, corrigir a palavra, cor pontual; o bloco editado fica fixado e não muda quando os cortes mudam; desafixar devolve o bloco à segmentação automática. Tudo por comandos com desfazer.
6. **Camada de prévia no player:** o mesmo módulo WASM num Web Worker, desenhando num `OffscreenCanvas` do tamanho da exportação, no quadro de saída do quadro que o player apresenta (`requestVideoFrameCallback`). Áreas seguras de TikTok, Reels e Shorts como guia.
7. **Exportação** com a legenda gravada na imagem (quadros RGBA pelo pipe do FFmpeg e `overlay`), mais SRT, VTT e ASS ao lado do vídeo, nos tempos da timeline editada. Fonte ausente é erro antes de codificar.
8. **Botão [LEGENDAS]** com os estados sem áudio, sem transcrição, transcrevendo, pronto e aplicado; aba Legendas com blocos e estilo; seção Templates na barra lateral.
9. **CLI:** `ae process --captions <template> [--fonts <pasta>]`, com os três arquivos de legenda na exportação.

Também resolvido: o `as never` da fila de revisão (pendência da Sprint 3) virou um motivo tipado (`reasonOf`).

## Arquivos criados e alterados

Lista completa: `git diff --name-status main...sprint/04-legendas`.

<!-- arquivos:inicio -->
| Área | Arquivos |
|---|---|
| `(raiz)` | 3 |
| `apps/desktop` | 43 |
| `assets` | 8 |
| `crates/ae-captions` | 7 |
| `crates/ae-cli` | 2 |
| `crates/ae-cuts` | 1 |
| `crates/ae-export` | 4 |
| `crates/ae-media` | 4 |
| `crates/ae-subtitles` | 51 |
| `docs` | 2 |
| `xtask` | 6 |

131 arquivos em relação ao `main` (antes deste relatório e das métricas).
<!-- arquivos:fim -->

Arquivos novos (principais):

- Motor: `crates/ae-subtitles/src/{animate,builtin,caption,draw,fonts,formats,raster,segment,template}.rs`, `crates/ae-subtitles/templates/*.json` (6)
- Blocos e fontes do projeto: `crates/ae-captions/src/{commands,derive,fonts,lib}.rs`
- Fontes: `assets/fonts/*.ttf` (5), licenças OFL e `SHA256SUMS`
- Shell: `apps/desktop/src-tauri/src/captions.rs`
- Interface: `apps/desktop/src/features/captions/{CaptionLayer,CaptionsPanel,BlockList,StyleEditor,TemplateGallery,TemplatesView,FontsSection,SafeAreas}.tsx`, `engine.worker.ts`, `engineAssets.ts`, `template.ts`, `blocks.ts`, `timing.ts`; `apps/desktop/scripts/build-wasm.mjs`; sonda `features/probe/CaptionsProbe.tsx`
- Testes: `crates/ae-subtitles/tests/{captions,segmentation}.rs` e 30 snapshots, `crates/ae-captions/tests/{blocks,fonts}.rs`, `apps/desktop/src/features/captions/{blocks,timing}.test.ts`, `apps/desktop/e2e/{caption-preview,captions-panel}.spec.ts`
- Verificação: `xtask/src/sprint04.rs`, `xtask/scripts/subtitle-scene.mjs`
- Documentos: `docs/adr/0014-decisoes-da-sprint-4.md`, este relatório e `sprint-04-metricas.json`

Principais arquivos alterados:

- `crates/ae-subtitles/src/{lib,wasm}.rs`: API de cena e de blocos; `ae_render_at` diz se o quadro mudou
- `crates/ae-export/src/export.rs`: legenda gravada pelo pipe RGBA, `write_subtitle_files`, `check_fonts`
- `apps/desktop/src-tauri/src/{commands,dto,paths,probe,lib}.rs`: exportação com legendas, códigos de erro `invalidTemplate`, `invalidFont`, `missingFont`, pasta de fontes, sonda de legendas
- `apps/desktop/src/features/{player/Player,layout/AppShell,review/ReviewQueue,probe/flowProbe}.tsx`, `store/{app,ui}.ts`, `lib/{backend,types}.ts`, `i18n/locales/pt-BR.json`, `tauri.conf.json` (CSP), `vite.config.ts`, `package.json`
- `crates/ae-cli/src/main.rs`: `process --captions` e `--fonts`
- `xtask/src/{accept,sprint00}.rs`: `accept --sprint 4`

## Resultados

Rodadas finais no segundo computador (i5-12400F, 32 GB, RTX 4060), commit 816b298:

- `cargo xtask verify`: exit code 0 (rustfmt, clippy, testes Rust, eslint, typecheck, prettier, Vitest, Playwright, licenças npm, `cargo deny`).
- `cargo xtask accept --sprint 4`: exit code 0, 9 de 9. As métricas de `sprint-04-metricas.json` e da tabela abaixo são dessa rodada.
- Antes dela, duas rodadas completas do `accept --sprint 4` com as passadas alternadas (commit f3c37db): exit code 0, 9 de 9, as oito passadas do S4-A4 a 100%.

<!-- metricas:inicio -->
| Métrica | Medido | Meta | Situação | Nota |
|---|---|---|---|---|
| S4-paridade | 0 pixels | = 0, e algo desenhado | ok | 72 quadros 1080x1920, 4.535.747 pixels desenhados, nativo e WASM idênticos |
| S4-A1 | 0,037% | ≤ 0,5% no quadro de saída que a exportação mostra | ok | 20 quadros da camada do app contra a exportação, template Highlight, cortes com emendas em 4, 9 e 14 s; tolerância 32 por canal; toda captura mostrava o tempo de saída do próprio quadro |
| S4-A1-controle | 20 de 20 | = 20 | ok | as mesmas capturas contra o quadro anterior reprovam; menor diferença 0,774% |
| S4-A4 | 100% | ≥ 97%, com a camada redesenhando | ok | pior de duas passadas com camada (450 de 450 e 448 de 448, 60 e 59 redesenhos), alternadas com duas paradas (449 de 449); 0 descartados, 0 long tasks, `requestAnimationFrame` no máximo 17,2 ms |
| S4-previa-sincronia | 100% | ≥ 95% | ok | todo quadro apresentado teve o próprio quadro de legenda desenhado; desenho no worker p95 entre 10,6 e 11,9 ms |
| S4-A5 | 24 de 24 | = 24, três arquivos de 8 legendas | ok | `fala-base.mp4` transcrito e cortado (7 cortes) pela CLI, Minimalista; o ffprobe lê SRT, VTT e ASS; cada legenda começa na primeira palavra levada pelos cortes (1 ms, ASS 10 ms) e termina depois da última e antes da próxima |
| S4-A6 | 0,187× | ≤ 1× com encoder de hardware | ok | 103,3 s para 552 s de saída, validação incluída; 60 cortes, 551 blocos de Social Media (pop e destaque); `h264_nvenc` |
| S4-app-fluxo | 4 de 4 | = 4 | ok | passos abaixo |
| S4-INV-dados | 0 entradas | = 0 | ok | 197 arquivos em `ParecerEdit`, perfil do WebView2 incluído |

Fixtures sem alteração (`fixtures_unchanged: true`).
<!-- metricas:fim -->

<!-- passos:inicio -->
Passos de `S4-app-fluxo`, no app compilado, depois dos fluxos das sprints anteriores:

1. **Legendas ligadas:** 9 blocos em 1280x720, 9 trechos mantidos, num passo que pode ser desfeito.
2. **Template e bloco:** Highlight em uso; um bloco de 2 palavras dividido em dois blocos fixados; desfeito e refeito.
3. **Prévia desenha:** o motor WebAssembly desenhou o bloco no quadro 33 da fonte, no worker.
4. **Exportação com legendas:** 2459 ms. Conferido de fora: 1 estilo e 2 blocos fixados no projeto; MP4, SRT, VTT e ASS gravados.
<!-- passos:fim -->

## Critérios de aceite

| Critério | Situação | Evidência |
|---|---|---|
| C1 | cumprido | `cargo xtask verify` com exit code 0 |
| C2 | cumprido | busca por `todo!(`, `unimplemented!(`, `TODO` e `FIXME` no código de produção sem resultado |
| C3 | cumprido | `fixtures_unchanged: true` no `accept --sprint 4` |
| C4 | cumprido | este relatório e `docs/PROGRESSO.md` |
| C5 | cumprido | textos novos em `pt-BR.json` (`captions.*`, `errors.*`, `dialogs.font`) |
| S4-A1 [M] | cumprido | métricas `S4-A1` (pior quadro 0,037%) e `S4-A1-controle` (20 de 20 deslocados reprovam) |
| S4-A2 | cumprido | `crates/ae-subtitles/tests/segmentation.rs`: 30 snapshots (`t01` a `t20`, `t30`, `d21` a `d29`) com limite de caracteres (`t02`, `t03`, `d22`), caracteres por segundo (`t19`), duração mínima (`t13`, `t14`, `d26`) e sem quebra depois de artigo ou preposição (`t04` a `t09`, `d23`, `d29`) |
| S4-A3 | cumprido | `crates/ae-captions/tests/blocks.rs`: `cuts_update_the_blocks_and_pinned_blocks_keep_their_words_lines_and_style`, `a_pinned_block_with_every_word_cut_hides_and_comes_back_on_undo`, `suggesting_cuts_again_leaves_the_subtitles_alone` |
| S4-A4 [M] | cumprido | métrica `S4-A4` (pior passada com camada 100%); ver "Problemas encontrados" |
| S4-A5 | cumprido | métrica `S4-A5` (24 de 24, ffprobe lê os três arquivos) |
| S4-A6 [M] | cumprido | métrica `S4-A6` (0,18× com NVENC; meta da §12: até 1×) |

## Auditoria

- **Auditoria (568e1d6): APROVADA**, sem ressalvas e sem apontamentos bloqueantes. Rodada própria do auditor na mesma máquina: `verify` e `accept --sprint 4` com exit code 0, 9 de 9 (S4-A6 0,186×), fixtures conferidas por SHA-256 antes e depois. Recalculou o S4-A1 com outras tolerâncias (pior quadro 0,079% com 24, 0,156% com 16, 0,303% com 8; com 16 o controle ainda reprova os 20) e julgou honesta a regra das passadas alternadas do S4-A4.
- Apontamentos não bloqueantes e o que foi feito:
  1. A sonda do S4-A4 usa o Highlight, que redesenha em ~13% dos quadros; animação contínua (fade, pop) não é medida: em Pendências.
  2. A execução com 94,4% só existia num log fora do git: a nota dela foi copiada no ADR 0014, item 41.
  3. Diário do `PROGRESSO.md` incompleto e S4-T05 marcando emojis como feitos: corrigidos.
  4. Índice de ADRs sem a 0014 e com a 0013 em elaboração: corrigido; ADRs 0013 e 0014 aceitos.
  5. ADR 0014 em elaboração: aceito.
  6. Data do aviso do `ttf-parser` imprecisa no ADR 0014, item 44: corrigida.
  7. Nomes dos templates na galeria vêm do JSON, sem i18n: em Pendências.
  8. Receitas e Configurações sem feature flag, anterior à sprint: em Pendências (fecha na Sprint 5, que traz as receitas).
  9. `unwrap_or(0)` na busca de quadro da medição do S4-A1: agora é erro.
  10. Lista de arquivos por área: mantida, com o comando da lista completa.

## Problemas encontrados

- **S4-A4 oscilou entre execuções.** A primeira medição completa deu 94,4% (25 quadros descartados pelo player, em pares a cada ~35 quadros, longe das emendas e fora do ritmo dos redesenhos da camada); a seguinte, sem mudança na camada, deu 100%. Uma passada só não separa a camada da máquina, então a sonda passou a tocar quatro passadas alternadas na mesma abertura do app (camada acompanhando, camada parada) e o valor virou a pior passada com camada (ADR 0014, item 41). Em duas execuções completas com essa regra, as oito passadas deram 100%, sem quadro descartado, sem long task e com intervalo máximo de `requestAnimationFrame` de 17,2 ms. A causa da queda da primeira execução não foi reproduzida; sem controle na época, não dá para atribuí-la.
- **Overflow na conferência do S4-A5** (última legenda comparada com `i64::MAX`): o `accept` parava em pânico. Corrigido com soma saturada (f3c37db).
- **specta traduzia `f64` como `number | null`** nos trechos mantidos: os trechos passaram a `u32`.
- **O `accept` precisa do FFmpeg no `PATH`** (`logs/env.sh` neste computador): sem ele, a CLI acusa "no usable H.264 encoder".

## Pendências

- **Emojis:** sem a Noto Color Emoji (escolha do usuário, ADR 0014, item 10), emoji não é desenhado na legenda.
- **Arrastar as bordas de um bloco** não existe: o tempo do bloco segue as palavras (ADR 0014, item 36).
- **Metas de desempenho medidas só no segundo computador** (i5-12400F, RTX 4060); no primeiro (i7-1165G7) a sonda da prévia e a exportação longa não foram repetidas.
- **Animação contínua na medição do S4-A4:** a sonda usa o Highlight (troca de palavra); acrescentar uma passada com fade ou pop, que redesenha quadro a quadro nas transições (apontamento da auditoria).
- **Nomes dos templates sem i18n:** a galeria mostra o `name` do JSON; usar `captions.templates.<id>` para os templates da v1 (apontamento da auditoria).
- **Receitas e Configurações sem feature flag**, anterior à sprint (apontado também na Sprint 3); resolver na Sprint 5.
- **A queda isolada do S4-A4** (94,4%) não foi reproduzida; se voltar, a nota da métrica já traz o controle para atribuí-la.
