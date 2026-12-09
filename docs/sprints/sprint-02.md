# Sprint 2 — Análise, cortes e timeline básica

- **Período:** 2026-12-09
- **Branch:** `sprint/02-analise-cortes-timeline`
- **Resultado:** todos os critérios cumpridos nas medições e nos testes; auditoria independente ainda por fazer. Dois desvios registrados com medição no ADR 0012 (itens 13 e 15).

## O que foi feito

Pela ordem das entregas de `docs/SPRINTS.md`:

1. **Análises com cache por conteúdo** (`ae-analysis`): waveform em pirâmide de picos com formato binário próprio; detecção de fala com o Silero VAD rodando em Rust puro (`tract`, ADR 0011); respirações (nível, planicidade espectral e harmonicidade); loudness EBU R128 e mudanças de cena lidos dos filtros do FFmpeg. Waveform, fala e respiração saem de uma única passada pelo áudio. Cada análise tem a sua chave de cache (arquivo, tipo, versão do algoritmo, parâmetros).
2. **Gerenciador de tarefas:** as análises rodam como tarefa de segundo plano depois do proxy, com progresso por etapa e cancelamento. Uma análise interrompida é retomada do que já tinha terminado, porque só o que falta no cache é refeito. Classes de recurso e paralelismo vieram da Sprint 1.
3. **Motor de cortes** (`ae-cuts`): três intensidades e o modo personalizado, margens antes e depois da fala, pausa mantida, respirações mantidas, atenuadas ou cortadas. Os fades ficam na exportação.
4. **Operações** sugeridas, aceitas e rejeitadas, com fixação: uma borda ajustada à mão vira operação manual e fixada, e o motor não mexe mais nela; um corte rejeitado não volta.
5. **Mapa de tempo** (`ae-core/src/timemap.rs`): da fonte para a saída, derivado dos cortes aceitos, com testes de propriedade (monotonicidade, ida e volta exata, soma das durações, quadros).
6. **Desfazer e refazer** globais e persistidos (`ae-store/src/edits.rs`): cada edição é um comando gravado com o inverso, numa transação.
7. **Timeline em Canvas:** régua, miniaturas, waveform do trecho visível, cortes coloridos pelo estado e playhead; clique para ir a um ponto, arraste da borda de um corte para ajustar, zoom pela roda ou por `+` e `−`, rolagem com Shift.
8. **Prévia com pulos:** a reprodução pula os cortes aceitos com um seek no próprio elemento de vídeo. É um desvio do ADR 0004, que previa dois elementos; a prova P1 (`S0-A4`) passou a medir o player do produto (ADR 0012, item 15).
9. **Botão [CORTES]** com os estados: aguardando análise, analisando com progresso, pronto, sugestões para revisar e aplicado. Lista de revisão por mouse ou teclado (`A`, `R`, setas).
10. **Exportação com cortes** (`ae-export`): grafo de filtros a partir do mapa de tempo, fades de 10 ms nas emendas, ganhos das respirações, validação pela duração do vídeo.
11. **CLI:** `ae process <projeto> --cuts <soft|balanced|dynamic> [--export <pasta>]`, mais `ae operations` e `ae import` aceitando pastas.

Além das entregas:

12. **Pendências da Sprint 1:** as três melhorias da última auditoria (métrica de dados, sonda consultando o backend, teste do proxy vindo do cache); duração do vídeo lida também em MKV e WebM; teste com vídeo realmente truncado; testes que não deixam pastas em `%TEMP%`.
13. **`cargo xtask accept --sprint 2`**, com a sonda de fluxo do app real estendida em oito passos e a sonda de prévia medindo o player do produto em três listas de cortes.
14. **ADRs 0011 e 0012.**

## Arquivos criados e alterados

Lista completa: `git diff --name-status main..sprint/02-analise-cortes-timeline`.

<!-- arquivos:inicio -->
| Área | Arquivos |
|---|---|
| `(raiz)` | 3 |
| `apps/desktop` | 39 |
| `crates/ae-analysis` | 11 |
| `crates/ae-cli` | 2 |
| `crates/ae-core` | 5 |
| `crates/ae-cuts` | 6 |
| `crates/ae-export` | 4 |
| `crates/ae-media` | 9 |
| `crates/ae-store` | 7 |
| `docs` | 9 |
| `xtask` | 6 |

101 arquivos em relação ao `main`.
<!-- arquivos:fim -->

Principais arquivos novos:

- `crates/ae-core/src/{ops,timemap,analysis}.rs`
- `crates/ae-store/src/edits.rs` e `crates/ae-store/tests/edits.rs`
- `crates/ae-analysis/src/{waveform,vad,breath,measure,run}.rs`, `crates/ae-analysis/tests/` e `crates/ae-analysis/models/silero_vad_16k_op15.onnx`
- `crates/ae-cuts/src/{engine,reprocess,project}.rs` e `crates/ae-cuts/tests/fixture.rs`
- `crates/ae-media/src/discover.rs` (veio de `apps/desktop/src-tauri/src/import.rs`)
- `apps/desktop/src-tauri/src/edits.rs`
- `apps/desktop/src/features/cuts/CutsPanel.tsx`
- `apps/desktop/src/features/timeline/{Timeline.tsx,timelineModel.ts}`
- `apps/desktop/src/features/probe/jumps.ts` (medição dos pulos da prévia)
- `apps/desktop/e2e/{timeline-fps,timeline-edit}.spec.ts`
- `xtask/src/sprint02.rs`
- `docs/adr/0011-vad-silero-com-tract.md` e `docs/adr/0012-decisoes-da-sprint-2.md`

Removidos: `apps/desktop/src/player/cutPlayer.ts` e o seu teste (o player de dois elementos da prova P1, que o produto não usava) e `apps/desktop/src/features/timeline/ThumbnailStrip.tsx` (a timeline tomou o lugar da tira de miniaturas).

## Resultados

### `cargo xtask verify`

Exit code 0 no commit `044463b`: rustfmt, clippy, testes Rust, ESLint, typecheck, Prettier, Vitest (62 testes), Playwright (6 testes), licenças do npm e `cargo deny`. Log em `logs/verify.log`.

### `cargo xtask accept --sprint 2`

Máquina: i7-1165G7, Iris Xe, Windows 10, FFmpeg 9.1. Métricas completas em [`sprint-02-metricas.json`](sprint-02-metricas.json).

<!-- metricas:inicio -->
| Item | Medido | Meta | Passou | Observação |
|---|---|---|---|---|
| `S2-A1-soft` Bordas dos cortes a até 50 ms do gabarito, no Suave | 1 ratio | >= 0.95 | sim | 4 of 4 edges, worst 3 ms; 2 cuts for 2 expected; 2 silences at the minimum length left out |
| `S2-A2-soft` Maior trecho de palavra tomado por um corte, no Suave | 0 ms | <= 30 | sim | 3 cuts against the words of the answer key |
| `S2-A1-balanced` Bordas dos cortes a até 50 ms do gabarito, no Equilibrado | 1 ratio | >= 0.95 | sim | 8 of 8 edges, worst 5 ms; 5 cuts for 5 expected; 0 silences at the minimum length left out |
| `S2-A2-balanced` Maior trecho de palavra tomado por um corte, no Equilibrado | 0 ms | <= 30 | sim | 5 cuts against the words of the answer key |
| `S2-A1-dynamic` Bordas dos cortes a até 50 ms do gabarito, no Dinâmico | 1 ratio | >= 0.95 | sim | 16 of 16 edges, worst 25 ms; 9 cuts for 9 expected; 2 silences at the minimum length left out |
| `S2-A2-dynamic` Maior trecho de palavra tomado por um corte, no Dinâmico | 0 ms | <= 30 | sim | 9 cuts against the words of the answer key |
| `S2-A1-deteccao` Bordas das pausas do gabarito achadas pelo detector a até 50 ms | 1 ratio | >= 0.95, no word invaded by more than 30 ms | sim | 28 of 28 edges of the 15 pauses of 200 ms or more in the answer key, worst 10 ms; 17 silences detected; longest stretch of a word taken for silence 15 ms |
| `S2-INFO-ruido` As mesmas bordas na fixture com ruído (10 dB de relação sinal-ruído) | 0,821 ratio | informative (docs/adr/0011) | sim | 23 of 28 edges of the 15 pauses of 200 ms or more in the answer key, worst 182 ms; 17 silences detected; longest stretch of a word taken for silence 182 ms; cuts of the balanced intensity take at most 0 ms of a word |
| `S2-A5-reabrir` Análises achadas no cache ao reabrir o projeto | 10 of 10 | = 10 | sim | 5 analyses computed on the first run, 0 on the 2 later ones, each a new process that opens the project file |
| `S2-A5-versao` Algoritmos cuja versão nova invalidou só o próprio resultado | 5 of 5 | = 5 | sim | for each analysis in turn: its version raised by one leaves it alone pending, and running it adds one file to the cache and changes no other |
| `S2-A6-duracao` Duração exportada menos a soma dos trechos mantidos | -16 ms | within +-33.4 (1 frame) | sim | 9 cuts (dynamic), exported by `ae process`; file of 36.900 s, kept pieces add up to 36.916 s |
| `S2-A6-emendas` Maior degrau entre amostras a até 2 ms de uma emenda feita dentro de uma palavra | 0,004 of full scale | <= 0.02, and above it without the fades | sim | 12 joins inside words, exported by the product; the same joins without the fades step 0.163, 40 times more |
| `S2-A7-analise` Análise inicial de 10 min em 1080p30, com o cache vazio | 30,667 s | <= 60 | sim | 5 analyses (waveform, loudness, vad, scenes, breaths), scenes read from the original; synthetic source (testsrc2 and a sine tone) |
| `S2-app-fluxo` Fluxo no app real (analisar, cortar, revisar, prévia, timeline, exportar, reabrir) | 8 of 8 | = 8 | sim | detalhe de cada passo abaixo |
| `S2-previa-pulos` Pulos da prévia retomados com até 1 quadro de diferença, na lista de cortes da prova P1 | 50 of 50 | >= 48 | sim | delay from -0.51 to 0.01 frames; 0 jumps resumed on the wrong frame; pieces of 10, 15 and 20 frames, cuts of 3, 7, 11 and 15; proxy of the fixture |
| `S2-previa-curtos` Pulos da prévia em torno de trechos de 1 e 2 quadros retomados com até 1 quadro de diferença (tempo informativo) | 9 of 12 | no wrong frame; the timing is informative (docs/adr/0012, item 15) | sim | delay from -1.94 to 0.96 frames; 0 jumps resumed on the wrong frame; pieces of 15 frames alternating with pieces of 1 and 2, cuts of 5; proxy of the fixture |
| `S2-previa-longos` Pulos da prévia retomados com até 1 quadro de diferença, sobre cortes de cerca de 20 s num proxy de 10 min | 24 of 24 | >= 23 | sim | delay from -0.51 to 0.01 frames; 0 jumps resumed on the wrong frame; pieces of 15 frames, cuts of 19 to 23 s; proxy of 10 min of 1080p30 (synthetic) |
| `S2-INV-dados` Entradas em `%LOCALAPPDATA%` e `%APPDATA%` fora de `ParecerEdit` | 0 entries | = 0 | sim | 203 files under ParecerEdit, WebView2 profile included; the folders started empty and the user's real folders were left untouched |
| `S2-A7-timeline` Quadros por segundo da timeline num projeto de 2 h | 60,001 fps | >= 58 (60 Hz display) | sim | 300 frames; 95% within 17.1 ms, worst 17.3 ms, 0 over 25 ms; 3000 cuts, 240 thumbnails, canvas of 1968 device pixels (window of 1920x1080 at 150%); zoom and scroll on every frame; Edge with simulated IPC |
<!-- metricas:fim -->

`S2-INFO-ruido` é informativa: os critérios são definidos na fixture limpa, e o ADR 0011 registra por que o detector é mais fraco com ruído.

O passo a passo de `S2-app-fluxo`, como a sonda relatou na última execução:

<!-- passos:inicio -->
| Passo | O que a sonda relatou |
|---|---|
| Análise | waveform of 1109 pairs, loudest peak 19029 |
| Sugerir cortes | 9 cuts and 2 gains suggested |
| Aceitar, desfazer e refazer | 44340 ms cut down to 36916 ms |
| Ajustar, rejeitar e sugerir de novo | after three more runs: 8 cuts accepted, the adjusted one and the rejected one untouched |
| Prévia pula os cortes | cut of 22 frames: 0 of them shown; last frame before it was frame 215, first after it frame 238, 17 ms apart |
| Timeline fluida | 60.0 frames per second while zooming and scrolling (60.0 with the window idle), 95% of the frames within 17.1 ms, at display scale 1.25 |
| Exportar com cortes | 4382 ms |
| Edições sobrevivem a reabrir | 11 operations, undo is cuts.accept_all |
| Conferido de fora, no arquivo de projeto e no exportado | 8 accepted cuts, 1 adjusted and 1 rejected in the project, export of 37.256 s |
<!-- passos:fim -->

### `cargo xtask accept --sprint 0` e `--sprint 1`

Repetidos no commit `044463b`, porque as sondas do app mudaram: exit code 0 nos dois, com 14 de 14 itens na Sprint 0 e 9 de 9 na Sprint 1.

O `S0-A4` mudou de objeto: mede agora o player do produto, e não mais a classe de dois elementos da prova P1. Na mesma lista de 50 cortes, sobre a fixture original, deu 50 de 50 pulos dentro de 1 quadro, de −0,51 a +0,01 quadro, sem quadro errado (na Sprint 0, com os dois elementos: 50 de 50, de −0,00 a 0,00). O `sprint-00-metricas.json` foi regravado com esse resultado; a decisão está no ADR 0012, item 15.

## Critérios de aceite

| Critério | Situação | Evidência |
|---|---|---|
| C1 | cumprido | `cargo xtask verify` com exit code 0 |
| C2 | cumprido | busca por `todo!(`, `unimplemented!(`, `TODO` e `FIXME` no código de produção sem resultado; nenhum valor fixo no lugar de medição (ver "Problemas encontrados", confiança das respirações) |
| C3 | cumprido | `fixtures unchanged: true` nos três `accept` |
| C4 | cumprido | este relatório e `docs/PROGRESSO.md` |
| C5 | cumprido | todos os textos novos estão em `pt-BR.json`; os testes de componente procuram os textos pelo catálogo |
| S2-A1 [M] | cumprido | métricas `S2-A1-soft`, `S2-A1-balanced`, `S2-A1-dynamic` e `S2-A1-deteccao` |
| S2-A2 [M] | cumprido | métricas `S2-A2-soft`, `S2-A2-balanced` e `S2-A2-dynamic`; no detector, dentro de `S2-A1-deteccao` |
| S2-A3 | cumprido | `crates/ae-cuts/src/reprocess.rs`: `manual_work_survives_a_change_of_intensity` (5 ajustes e 2 rejeições, três trocas de intensidade); no app real, passo "adjust, reject and suggest again" de `S2-app-fluxo` |
| S2-A4 | cumprido | `crates/ae-store/tests/edits.rs`: `undoing_everything_restores_the_start_and_redoing_the_end` (200 sequências, tabela comparada linha a linha) |
| S2-A5 [M] | cumprido | métricas `S2-A5-reabrir` e `S2-A5-versao` |
| S2-A6 [M] | cumprido | métricas `S2-A6-duracao` e `S2-A6-emendas` |
| S2-A7 [M] | cumprido | métricas `S2-A7-analise` e `S2-A7-timeline` |

## Auditoria

Ainda não feita. Esta seção recebe o veredito de cada auditoria e o que foi corrigido.

## Problemas encontrados

Achados por mim, revisando a sprint antes da auditoria com as perguntas que reprovaram a Sprint 1 (a medição tem como falhar? o fluxo foi exercitado no app real?):

- **Áudio que não começa no zero era analisado fora do tempo.** Num arquivo de teste com a faixa de áudio começando em 1,0 s, a decodificação entregava o som 0,98 s adiantado: todo corte cairia quase um segundo antes do lugar. O áudio decodificado passou a ser colocado no tempo do arquivo (ADR 0012, item 12).
- **A timeline não deixava rolar para longe do playhead.** A cada quadro a visão voltava para onde ele estava. Corrigido; o teste `timeline-edit.spec.ts` falha se o defeito voltar (conferido reintroduzindo o defeito).
- **A timeline caía para 39,5 quadros por segundo** numa janela de 1920×1080 com escala de 150%. O primeiro teste passava porque rodava em 1280×720 a 100%. A causa era a waveform desenhada entre pixels (ADR 0012, item 14).
- **Uma miniatura que falhasse ao carregar derrubava a timeline**, por uma exceção no laço de desenho. Protegido e coberto por teste.
- **A prévia mostrava um quadro de cada corte.** A regra passou a contar quadros como a exportação e a pular quando o último quadro antes do corte é apresentado; na medição seguinte nenhum quadro do corte apareceu.
- **A prévia contrariava o ADR 0004 apoiada na medição de um único corte.** Aquele ADR tinha rejeitado o seek num elemento só, e a prova P1 media uma classe que o produto não usava. Medido como a P1 mede (50 cortes, no player do produto), o pulo saía um quadro inteiro adiantado, no limite da meta: 26 de 50 dentro de 1 quadro. Com o seek caindo no começo do quadro, e não no meio, ficou em meio quadro e 50 de 50. Duas outras variantes foram medidas e descartadas (ADR 0012, item 15).
- **O teste do S2-A3 contava duas rejeições entre os "5 ajustes manuais".** Passou a ter 5 ajustes (4 bordas arrastadas e 1 corte desenhado) e, à parte, 2 rejeições.
- **O teste da timeline aceitava até 55 quadros por segundo** para um critério de 60. O limite subiu para 58; o medido é 60,0, sem nenhum quadro acima de 25 ms.
- **A medição de emendas não tinha como falhar:** os cortes do motor caem em silêncio, onde não há estalo nem sem fade. Refeita com cortes dentro de palavras e um controle sem fade (ADR 0012, item 22).
- **O erro ao ler a waveform era engolido** (ia só para o console). Agora vira aviso, uma vez, e todo erro de comando é gravado no log.
- **A atenuação de respiração aparecia com "confiança 80%"**, um número fixo. O detector de respiração responde sim ou não; o campo ficou vazio.
- **Arredondamento dos quadros:** com 5 cortes, a exportação saía 64 ms diferente da soma dos trechos (ADR 0012, item 10).
- **Dois commits que não se sustentam sozinhos.** O `8475cff` acrescentou um erro novo ao `ae-store` sem tratá-lo no shell, que deixou de compilar até o commit seguinte (`4bd4403`); a causa foi encadear o `git commit` depois de um comando cujo código de saída era o do `tail`. O `a22a0a8` (um teste do `ae-cuts`) levou junto a remoção do `cutPlayer.ts`, que já estava preparada com `git rm` para o commit seguinte: nele o frontend não compila, e o `044463b` conserta. O histórico não foi reescrito. Antes de cada commit passa a ser conferido o código de saída de cada verificação e o que está preparado (`git diff --cached --stat`).

De ambiente:

- **O `tract` aumentou o tempo de compilação:** a primeira compilação dos testes do shell com ele passou de 10 minutos.
- **`pnpm exec` no Git Bash converte caminhos** passados como argumento; os comandos usam `pnpm run`.

## Pendências

- **Com ruído forte o detector larga a fala cedo** (ADR 0011). Na fixture com 10 dB de relação sinal-ruído, 23 das 28 bordas ficam a até 50 ms e um trecho de 182 ms de palavra é dado como silêncio. Os cortes do Equilibrado não invadiram nenhuma palavra nessa fixture; o Dinâmico, com margem de 100 ms depois da fala, não cobre o pior caso.
- **A amostra do `S2-A1` no Suave é pequena:** 4 bordas, porque a fixture tem só dois silêncios acima de 1 s além dos dois que têm exatamente 1 s (ADR 0012, item 9). `S2-A1-deteccao` mede o detector em 28 bordas, sem depender da intensidade.
- **O app não foi usado à mão.** A sonda percorre o fluxo pelos comandos reais e mede a prévia e a timeline na janela real, mas não clica em botões: o painel de cortes, o arraste de bordas e os atalhos são cobertos por testes de componente e de navegador com o backend simulado.
- **A retomada de uma análise interrompida** é testada no `ae-analysis`; no app, o mesmo caminho é usado ao reabrir, mas a interrupção em si não é exercitada pela sonda.
- **Desvios registrados no ADR 0012:** waveform em JSON limitado ao trecho visível (item 13) e prévia por seek num único elemento (item 15).
- **Na prévia, cada pulo sai meio quadro adiantado**, e não foram medidos monitores que não sejam de 60 Hz nem proxies de 2 h (ADR 0012, item 15).
- **A prévia e a exportação podem divergir em um quadro por corte** (ADR 0012, consequências).
- **A prévia não aplica a atenuação das respirações:** ela aparece na lista e vale na exportação, mas o som da prévia é o do proxy.
- **Faixa de voz:** em mídia com várias faixas de áudio o app usa a primeira e avisa. A escolha pelo usuário e o padrão pela faixa com mais fala (§8 da especificação) não foram feitos; precisam entrar antes da transcrição, na Sprint 3.
- **As cenas são detectadas e guardadas, e nada as usa ainda** (ADR 0012, consequências).
- **Desfazer é global:** pode reverter uma edição de outra mídia sem que a interface diga qual.
- **Monitor de RAM e VRAM por tarefa** (§6 da especificação) ainda não existe. O primeiro critério que depende dele é o `S6-A1`.
- **Takes repetidos e vícios de linguagem** (§9.1) dependem das palavras e entram com a transcrição, na Sprint 3.
- **Fontes sintéticas:** a análise de 10 minutos, os cortes longos da prévia e a timeline de 2 horas são medidos com dados sintéticos. Vídeos reais do usuário entram nas métricas a partir da Sprint 3.
- **CI do GitHub Actions** continua sem conferência (`gh` sem login). Os bloqueios B1 a B3 de `docs/BLOQUEIOS.md` seguem abertos.
- **Templates, Receitas e Histórico** continuam levando a telas vazias, como nas sprints anteriores.
