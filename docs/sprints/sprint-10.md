# Sprint 10 — Kit de marca e interoperabilidade (v2)

- **Período:** 2026-12-15
- **Branch:** `sprint/10-brand-kit-interop`
- **Resultado:** CONCLUÍDA. O 2º ciclo de auditoria aprovou sobre 6d724b2, sem ressalvas. Os três critérios de aceite passam pela regra fixada antes de medir. A entrega 6 (diarização) ficou sem código por bloqueio (B10), e nenhum critério depende dela.

## O que foi feito

Pela ordem das tarefas de `docs/PROGRESSO.md`. As decisões e as regras de medição estão no ADR 0022, escrito antes de medir (3730fa8), com as notas de cada tarefa.

1. **Regras (S10-T01, 3730fa8).**
   - Decisões sobre kits de marca, formatos de intercâmbio, legendas com alfa, sincronização, templates e diarização.
   - Regras do S10-A1, do S10-A2 e do S10-A3 fixadas antes de medir, cada uma com controles de efeito grande.
2. **Intercâmbio (S10-T02, fffe05a).**
   - Crate novo `ae-interop`: FCPXML 1.10, EDL CMX 3600 e XML do Premiere (xmeml 4), todos escritos a partir dos quadros mantidos (`kept_frames`) do mapa de tempo.
   - O timecode de início da fonte vem do FFprobe (`ae_media::start_timecode`).
   - Só os cortes vão para o arquivo, que aponta para o original; legendas, voz tratada e efeitos ficam de fora (ADR 0022, item 2).
3. **Sincronização de áudio externo (S10-T03, b49b0e5 e 055e3e1).**
   - Correlação cruzada em `ae-audio` (`rustfft`, já presente na árvore pelo tract): passada grossa a 1 kHz em todos os deslocamentos, com uma regra de confiança, e passada fina a 8 kHz.
   - Operação `ExternalAudio`, manual e desfazível. A preparação da voz leva o som do gravador ao tempo da fonte, e a exportação usa esse som no lugar do da câmera, com ou sem o tratamento da voz.
4. **Legendas com alfa (S10-T04, 72e6b4f).**
   - `export_caption_video` grava só as legendas em ProRes 4444 (`yuva444p10le`, BT.709, faixa limitada, com as tags), pelo mesmo motor e escritor de quadros da legenda queimada.
   - A primeira medição achou um bug da Sprint 4 na legenda queimada, corrigido nesta tarefa (ver "Problemas encontrados").
5. **Kits de marca e vinhetas (S10-T05, 43f2fba).**
   - Crate novo `ae-brand`: kits em `%APPDATA%\ParecerEdit\brands\<id>\kit.json`, com cópias do logo e das vinhetas. O arquivo escolhido pelo usuário só é lido.
   - Aplicar um kit é um comando só, que se desfaz: o template de legenda do kit, o logo sobre o vídeo inteiro na camada de cima e a operação `Brand`, que guarda o nome, a pasta, as vinhetas e o glossário.
   - A transcrição usa o glossário do projeto e, depois, o do kit, no app e no lote.
   - A exportação põe a abertura e o encerramento em volta do programa (escala com barras pretas, taxa de saída, som em estéreo 48 kHz ou silêncio). Com vinhetas, a conferência de loudness mede só o programa (`measure_loudness_between`).
   - Um kit apagado ou uma vinheta sumida para a exportação, com o nome do que falta.
6. **Templates Documentário, Kinetic e Dinâmico (S10-T06, d6c1fc4).**
   - Três templates com as fontes já distribuídas: DM Serif Display, Anton e Poppins ExtraBold.
   - Efeito de entrada novo, `WordPop`: cada palavra entra com o pop do bloco quando é falada, com a mesma conta, sem funções transcendentais, para a prévia em WebAssembly desenhar os mesmos quadros.
7. **Diarização (S10-T07).** Sem código: os modelos não vêm de nenhuma fonte da §15 (B10). Nenhum controle de locutor aparece.
8. **App, interface e CLI (S10-T08, 3a66f9e).**
   - Ferramenta **Marca**: criar, editar, importar logo e vinhetas, aplicar ao vídeo, tirar e apagar kits. Um kit sumido aparece como aviso.
   - O diálogo de exportação oferece, além do vídeo editado, só as legendas com alfa (uma tarefa) e o FCPXML, a EDL ou o XML do Premiere (gravados na hora, com um aviso de onde).
   - No **Áudio**, o gravador externo: sincronizar (uma tarefa), deslocamento, confiança, aviso de arquivo sumido e volta ao som da câmera.
   - A prévia da voz tratada passou a partir do som externo, como a exportação. Antes dela, a prévia usava o som da câmera mesmo com gravador externo.
   - CLI: `interchange`, `captions-video`, `sync-audio`, `brands` e `brand apply/remove`.
   - A sonda de fluxo do app aplica, tira e apaga um kit e grava uma EDL.
9. **Aceite e documentação (S10-T09).**
   - `xtask/src/sprint10.rs` (fecb65d). A paridade de wasm da Sprint 4 passou a ser compartilhada (`parity_of`).
   - Documentação do usuário: página nova `docs/usuario/marca.md` e seções novas em exportação, áudio, legendas e linha de comando (6780921).

## Resultados

`cargo xtask accept --sprint 10` sobre 711e9ce, com as correções do 1º ciclo de auditoria (log em `logs/accept-s10.log`; métricas em `docs/sprints/sprint-10-metricas.json`): exit code 0, 10 de 10 métricas, fixtures sem mudança. A rodada anterior, sobre o código de 149770c, deu os mesmos números.

| Critério | Medição | Alvo | Resultado |
|---|---|---|---|
| S10-A1 | 20 de 20 casos com os cortes idênticos nos três formatos, 2 deles da fixture real; controle: um corte e uma entrada de origem movidos em 1 quadro são vistos em todos | 20 de 20 | ok |
| S10-A2 | pior erro de 0,067 ms em 4 deslocamentos (+2,5 s, −1,25 s, +12,3 ms e +7,777 s); controles: ruído e tom recusados; o estimador zero erra 7777 ms e falha a regra | ≤ 33,33 ms (1 quadro da fixture, a 30 fps) | ok |
| S10-A3 | pior quadro com 0,399 %, em 10 quadros; controles: sem a sobreposição, 0,918 % no mínimo; deslocada 16 px, 1,848 % | ≤ 0,5 % | ok |
| Kits de marca | 2 testes, 0 falhas | ≥ 2 | ok |
| Vinhetas e loudness do programa | 2 testes, 0 falhas | ≥ 2 | ok |
| Templates e WordPop | 64 testes, 0 falhas | ≥ 60 | ok |
| Paridade wasm dos 3 templates novos | 0 pixels diferentes em 36 quadros 1080×1920 (2.137.543 pixels desenhados) | = 0 | ok |
| CLI real | 6 de 6: os três formatos gravados, com a EDL lida de volta (um evento com os 1330 quadros), kit aplicado e tirado, áudio externo a +1500,0 ms (erro de 0,00 ms) e `captions-video` pula vídeo sem legendas | 6 de 6 | ok |
| App (sonda de fluxo) | 2 de 2 passos: kit aplicado, tirado e apagado; EDL gravada pelo comando do app | 2 de 2 | ok |
| INV-dados | 0 entradas fora de `ParecerEdit`; 207 arquivos dentro, com o perfil do WebView2; as pastas reais do usuário ficaram intactas | = 0 | ok |

O INV-dados volta a ser medido, como o relatório da Sprint 9 prometeu.

As três primeiras rodadas do `accept` falharam. Nenhuma falha foi de critério de aceite:

1. `ae interchange` falhou com "arquivo não encontrado" porque a pasta de destino ainda não existia.
2. `ae captions-video` falhou num vídeo com o template do kit e nenhum bloco.
3. A métrica auxiliar S10-kits pedia 3 testes, e o crate tem 2.

Os três casos estão corrigidos e registrados no ADR 0022, na nota do S10-T09.

`cargo xtask verify` completo sobre efe4003 (log em `logs/verify10b.log`, detalhes em `logs/verify.log`): exit code 0, 11 de 11 passos (rustfmt, clippy, cargo test, eslint, typecheck, prettier, Vitest, Playwright, licenças npm, cargo deny e lista de terceiros), com 566 testes Rust. A Vitest deu 216 testes em 39 arquivos. O Playwright deu 23 testes e 1 pulado (`colour-parity.spec.ts`, que só roda no `accept`).

A primeira rodada completa, sobre 149770c, falhou em dois passos que o `verify --quick` não roda:

- **Playwright:** o IPC simulado do e2e de áudio não tinha o campo novo `external`. O painel leu `undefined` como gravador externo e caiu na barreira de erro. O mock agora diz `external: null`, como os bindings (efe4003).
- **Prettier:** dois arquivos da sprint estavam fora do formato (efe4003).

Uma segunda sessão do agente rodou o `verify` na mesma pasta ao mesmo tempo, e `logs/verify10.log` ficou com as duas rodadas misturadas. Por isso, a prova é `logs/verify10b.log`.

## Critérios de aceite

- **S10-A1:** FCPXML, EDL e XML do Premiere são lidos de volta por um parser independente: `quick-xml` para os XML e um parser próprio de EDL. Os cortes são comparados com os quadros mantidos pelo mapa de tempo, em seis taxas de quadros e nos cortes do motor sobre a fixture e a cópia acentuada. Controle: um corte deslocado em um quadro tem de ser apontado.
- **S10-A2 [M]:** cópias da fixture deslocadas por valores conhecidos, gravadas em `target/accept/sprint10/sync/`. O erro de cada uma é comparado com 1 quadro da fonte (a fixture tem 30 fps: 33,33 ms). Controles: um ruído e um tom, sem relação com a fala, têm de ser recusados, e o estimador zero ("já está sincronizado") tem de falhar a mesma regra.
- **S10-A3 [M]:** o vídeo de legendas com alfa é sobreposto à exportação sem legendas e comparado com a exportação com legendas, em 10 quadros, pela média da diferença absoluta. Limite: 0,5 %. Controles: a exportação sem a sobreposição e a sobreposição deslocada em 16 px têm de passar do limite.

## Problemas encontrados

- **Legenda queimada um quadro atrasada desde a Sprint 4 (72e6b4f).** A primeira medição do S10-A3 deu 1,967 %. O `concat` arredonda o tempo dos quadros para microssegundos, e o `overlay` punha a legenda do quadro anterior em 196 dos 1111 quadros. O grafo de cortes agora volta à grade de quadros (`settb`, `setpts=N`), e o S10-A3 passou a dar 0,399 %. Está no ADR 0022, como nota.
- **Disco cheio (B11).** Com 2,8 GB livres, o `rustc` caiu (`0xc0000409`) em seis binários de teste. O auto mode bloqueou a limpeza das pastas de hash antigas. O bloqueio foi registrado, e o usuário autorizou a limpeza: 641 pastas apagadas, 40 GB liberados.
- **Prévia da voz sem o gravador externo (S10-T08).** A prévia tratava o som da câmera mesmo com o som externo no projeto. Corrigido: a prévia parte do mesmo som que a exportação. O "antes" continua sendo o som da câmera, que é o que o player toca.
- **CLI no `accept` (ver "Resultados").** Pasta de destino inexistente e vídeo com template sem blocos.
- **`WordPop` num `match` do app.** O primeiro `verify --quick` da S10-T06 não compilou o app: a função que decide se a entrada de legenda é animada não cobria o efeito novo.

## Pendências

- **Diarização (B10):** espera a autorização de uma fonte para os modelos e do download. Sem ela, nenhuma cor por locutor.
- **Gravador com várias faixas:** o app e a CLI sincronizam a primeira faixa de áudio do arquivo externo. Escolher a faixa fica para depois.
- **Intercâmbio só com cortes:** legendas, voz tratada, efeitos, faixas e vinhetas não vão para o FCPXML, a EDL nem o XML (ADR 0022, item 2). As legendas podem ir como o vídeo com alfa.
- **Fontes do kit:** o kit escolhe a família entre as fontes já importadas no app. Importar uma fonte pelo kit fica para depois.
- **Bloqueios B5, B6 e B8** (`docs/BLOQUEIOS.md`): continuam abertos e não dependem desta sprint.

## Arquivos criados e alterados

Lista completa de `git diff --name-status main...HEAD`, com este relatório (102 arquivos).

- **Novos (31):**
  - `apps/desktop/src-tauri/src/brand.rs`
  - `apps/desktop/src-tauri/src/interchange.rs`
  - `apps/desktop/src/features/brand/BrandPanel.test.tsx`
  - `apps/desktop/src/features/brand/BrandPanel.tsx`
  - `crates/ae-audio/src/external.rs`
  - `crates/ae-audio/src/sync.rs`
  - `crates/ae-audio/tests/sync.rs`
  - `crates/ae-batch/src/interchange.rs`
  - `crates/ae-brand/Cargo.toml`
  - `crates/ae-brand/src/apply.rs`
  - `crates/ae-brand/src/kit.rs`
  - `crates/ae-brand/src/lib.rs`
  - `crates/ae-brand/tests/kits.rs`
  - `crates/ae-export/tests/bumpers.rs`
  - `crates/ae-export/tests/caption_alpha.rs`
  - `crates/ae-interop/Cargo.toml`
  - `crates/ae-interop/src/edl.rs`
  - `crates/ae-interop/src/fcpxml.rs`
  - `crates/ae-interop/src/lib.rs`
  - `crates/ae-interop/src/timecode.rs`
  - `crates/ae-interop/src/url.rs`
  - `crates/ae-interop/src/xmeml.rs`
  - `crates/ae-interop/tests/roundtrip.rs`
  - `crates/ae-subtitles/templates/dinamico.json`
  - `crates/ae-subtitles/templates/documentario.json`
  - `crates/ae-subtitles/templates/kinetic.json`
  - `docs/adr/0022-decisoes-da-sprint-10.md`
  - `docs/sprints/sprint-10-metricas.json`
  - `docs/sprints/sprint-10.md`
  - `docs/usuario/marca.md`
  - `xtask/src/sprint10.rs`
- **Alterados (71):**
  - `Cargo.lock`
  - `apps/desktop/e2e/treated-voice.ts`
  - `apps/desktop/src-tauri/Cargo.toml`
  - `apps/desktop/src-tauri/src/audio.rs`
  - `apps/desktop/src-tauri/src/commands.rs`
  - `apps/desktop/src-tauri/src/dto.rs`
  - `apps/desktop/src-tauri/src/effects.rs`
  - `apps/desktop/src-tauri/src/lib.rs`
  - `apps/desktop/src-tauri/src/paths.rs`
  - `apps/desktop/src-tauri/src/probe.rs`
  - `apps/desktop/src-tauri/src/transcription.rs`
  - `apps/desktop/src/bindings.ts`
  - `apps/desktop/src/features/audio/AudioPanel.test.tsx`
  - `apps/desktop/src/features/audio/AudioPanel.tsx`
  - `apps/desktop/src/features/captions/template.ts`
  - `apps/desktop/src/features/export/ExportDialog.tsx`
  - `apps/desktop/src/features/layout/AppShell.test.tsx`
  - `apps/desktop/src/features/layout/AppShell.tsx`
  - `apps/desktop/src/features/layout/Notices.tsx`
  - `apps/desktop/src/features/probe/flowProbe.ts`
  - `apps/desktop/src/i18n/locales/pt-BR.json`
  - `apps/desktop/src/lib/backend.ts`
  - `apps/desktop/src/store/app.ts`
  - `apps/desktop/src/store/ui.ts`
  - `crates/ae-analysis/src/lib.rs`
  - `crates/ae-analysis/src/measure.rs`
  - `crates/ae-audio/Cargo.toml`
  - `crates/ae-audio/src/lib.rs`
  - `crates/ae-audio/src/prepare.rs`
  - `crates/ae-audio/tests/commands.rs`
  - `crates/ae-audio/tests/preview.rs`
  - `crates/ae-batch/Cargo.toml`
  - `crates/ae-batch/src/lib.rs`
  - `crates/ae-batch/src/pipeline.rs`
  - `crates/ae-captions/src/commands.rs`
  - `crates/ae-captions/src/lib.rs`
  - `crates/ae-cli/Cargo.toml`
  - `crates/ae-cli/src/main.rs`
  - `crates/ae-core/src/ops.rs`
  - `crates/ae-effects/tests/export.rs`
  - `crates/ae-export/Cargo.toml`
  - `crates/ae-export/src/cut_graph.rs`
  - `crates/ae-export/src/export.rs`
  - `crates/ae-export/src/lib.rs`
  - `crates/ae-export/src/validate.rs`
  - `crates/ae-export/tests/colour.rs`
  - `crates/ae-export/tests/export.rs`
  - `crates/ae-export/tests/reframe.rs`
  - `crates/ae-media/src/lib.rs`
  - `crates/ae-media/src/probe.rs`
  - `crates/ae-media/src/transcode.rs`
  - `crates/ae-subtitles/src/animate.rs`
  - `crates/ae-subtitles/src/builtin.rs`
  - `crates/ae-subtitles/src/draw.rs`
  - `crates/ae-subtitles/src/template.rs`
  - `crates/ae-subtitles/tests/captions.rs`
  - `crates/ae-tracks/src/overlay.rs`
  - `docs/BLOQUEIOS.md`
  - `docs/DECISOES.md`
  - `docs/PROGRESSO.md`
  - `docs/usuario/README.md`
  - `docs/usuario/audio.md`
  - `docs/usuario/exportacao.md`
  - `docs/usuario/legendas.md`
  - `docs/usuario/problemas.md`
  - `docs/usuario/receitas-e-lote.md`
  - `xtask/src/accept.rs`
  - `xtask/src/main.rs`
  - `xtask/src/sprint02.rs`
  - `xtask/src/sprint04.rs`
  - `xtask/src/sprint05.rs`

## Auditoria

### Ciclo 1: REPROVADA, só pelo C4 (documentação)

Sobre 8e2278e. O auditor rodou o `verify` completo (`logs/audit10-verify.log`) e o `accept` (`logs/audit10-accept.log`), os dois com exit 0 e os mesmos números do relatório. Ele reprovou só porque `docs/PROGRESSO.md` estava atrás do `git log`: a sprint ainda aparecia como EM ANDAMENTO, o cabeçalho citava a Sprint 9 e o diário parava na S10-T08.

Ele apontou também cinco pontos menores, todos corrigidos em 711e9ce:

- o controle do deslocamento zero do S10-A2 não fazia asserção nenhuma;
- a correlação em dois níveis (1 kHz e 8 kHz) não estava no ADR 0022;
- o `accept` usava 1 quadro a 29,97 fps, e a fixture tem 30 fps;
- a tarefa de sincronização do app terminava como concluída, sem aplicar nada, se o projeto fosse fechado no meio;
- a EDL gravada pela CLI não era lida de volta no `accept`.

O `accept` sobre 711e9ce deu de novo 10 de 10 (6d724b2).

### Ciclo 2: APROVADA

Sobre 6d724b2. O `verify` completo (`logs/audit10b-verify.log`) e o `accept` (`logs/auditoria-10.log`) saíram com exit 0, 11 de 11 passos e 10 de 10 métricas. O JSON de métricas regravado saiu idêntico ao do commit, e as fixtures não mudaram (SHA-256 antes e depois).

O auditor deixou cinco observações sem efeito no veredito:

- dois comentários do xtask fora do lugar ou com a taxa antiga, corrigidos;
- o limite de `edl_covers_whole` (30 fps fixos, pacotes contados como quadros), agora escrito no doc comment;
- os hashes do diário, agora citados;
- o detalhe em inglês do erro novo da sincronização, que segue o padrão dos outros `TaskError::Failed` e fica como está.

Nenhuma ressalva: os três critérios passam pela regra fixada antes de medir. A diarização fica no bloqueio B10.
