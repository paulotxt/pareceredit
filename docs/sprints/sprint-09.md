# Sprint 9 — Reenquadramento, zoom e cor (v2)

- **Período:** 2026-12-11 a 2026-12-15
- **Branch:** `sprint/09-reframe-zoom-color`
- **Resultado:** CONCLUÍDA COM RESSALVAS. O 3º ciclo de auditoria aprovou com ressalvas sobre ada8f73. O S9-A3 da imagem colorida não fechou (1,22 % contra 1,0 %), e o S9-A1 com amostras reais espera o modelo de rosto (B8).

## O que foi feito

Pela ordem das tarefas de `docs/PROGRESSO.md`. As decisões e as regras de medição estão no ADR 0020, escrito antes de medir (5f96330), com as notas de cada tarefa.

1. **Regras (S9-T01).**
   - Modelo das operações `Reframe`, `Zoom` e `Lut`, a conta da janela final em uma função Rust, o aviso de zoom relativo à ampliação do formato e a cor numa LUT 3D de 65³ usada pela exportação e pela prévia.
   - Regras do S9-A1, do S9-A2 e do S9-A3 fixadas antes da primeira medição, com controles.
2. **Plano da janela (S9-T02).**
   - Crate novo `ae-frame`: janela do formato, filtro One Euro em duas passadas, trilhas de rosto por cena (mediana de 5, histerese), zona morta de 20 %, limite do quadro e suavização gaussiana sem atraso.
   - Calibrado só nas seeds 1 a 20. As mudanças da calibração entraram no ADR 0020, item 9, antes de medir nas seeds 1001 a 1010 (42c2c32).
3. **Detecção de rosto (S9-T03), sem o modelo.**
   - Leitura de quadros RGB pelo FFmpeg (`VideoFrames`), agenda de 10 detecções por segundo mais o início de cada cena, executor `detect_faces` cancelável, pré e pós-processamento do YuNet conferidos com tensores sintéticos.
   - O modelo YuNet não foi baixado (B8, à espera do usuário). Sem ele, o modo rosto é recusado e nenhum controle de rosto aparece (dedd76f).
4. **Reenquadramento (S9-T04).**
   - Operação `Reframe`: formato 9:16, 1:1 ou 4:5, com a janela no centro, e enquadramentos fixos com rampa de 300 ms.
   - Na exportação, passo 2 da ordem fixa: escala e `crop` movidos por `sendcmd` no tempo da fonte, antes dos cortes. Saída pela proporção do preset; o preset Vertical força 9:16 (eec2774).
5. **Zoom de ênfase (S9-T05).**
   - Operação `Zoom` em palavras: manual (escala de 1,0 a 2,0; fora disso é recusada) e automático a partir das marcas (1,12 e 1,25), que respeita os recusados e os fixados.
   - `final_window` (reframe e depois zoom) e `upscale` (os dois avisos). Os avisos vão em `ExportReport.upscale`, no relatório do lote e no JSON da CLI (0553247).
6. **Cor (S9-T06).**
   - Leitura de `.cube` 3D, importação pelo conteúdo, exposição, contraste e saturação, numa grade de 65³ calculada em Rust no cache local.
   - Na exportação, `lut3d` em RGB de 32 bits, com a matriz e a faixa da sondagem. Uma cor neutra não entra no grafo (24175f1).
7. **App, ferramenta e prévia (S9-T07a a S9-T07d).**
   - 11 comandos em `frame.rs`, com a visão da imagem: janela por quadro só onde muda, tabela de cor em binário de floats lida do mesmo texto `.cube` que o `lut3d` lê (67d9941).
   - Ferramenta **Imagem**: formato, enquadramento fixo, zoom na palavra do cursor e nas marcadas, cor e avisos (47e147e).
   - Prévia no player: proporção de saída, vídeo escalado e movido a cada quadro mostrado, cor num canvas WebGL2 com a interpolação trilinear do `lut3d`, e "Mostrar o quadro inteiro" com a janela desenhada (fe345a6).
   - S9-A3 medido com o shader real do player no Edge, sobre quadros de exportações reais (9ebb549).
8. **Aceite, lacunas e documentação (S9-T08).**
   - `xtask/src/sprint09.rs` faz as medições (a7352a3, a6a9ef5).
   - Uma conferência do ADR 0020 contra o código, antes deste relatório, achou três itens prometidos e não feitos. Os três entraram:
     - `ae process --reframe` e `--lut` (item 21, 37d8b7b);
     - o aviso de saída em SDR para fonte HDR na ferramenta (item 20, 425e7b1);
     - o aviso de resolução no diálogo de exportação (item 15, 425e7b1). A timeline não mostra o aviso, porque não desenha os zooms (pendência).
   - Página nova `docs/usuario/imagem.md`, com o sumário atualizado (5f85074).

## Resultados

`cargo xtask accept --sprint 9` sobre ada8f73, rodado pelo 3º ciclo de auditoria (log em `logs/audit09c-accept.log`; as rodadas sobre 5f85074, eb9c696 e e2703e0, `logs/accept09.log`, `logs/accept09b.log` e `logs/audit09b-accept.log`, deram os mesmos números; métricas em `docs/sprints/sprint-09-metricas.json`): exit code 1, 12 de 13 métricas, com a única reprovação na ressalva do S9-A3 (imagem colorida).

| Critério | Medição | Alvo | Resultado |
|---|---|---|---|
| S9-A1 | 100 % dos quadros com o rosto dentro, nos 17 pares (pior: parada 9:16) | ≥ 98 % por par | ok |
| S9-A1 (aceleração) | pior 0,264 px/quadro², em oclusão 9:16; a detecção crua fica em 36,0 ou mais | ≤ 1,0 | ok |
| S9-A1 (tremor parado) | pior 0,000 px/quadro | ≤ 0,25 | ok |
| S9-A1 (controles) | a trajetória verdadeira passa nos 17 pares com 100 %; a detecção crua falha os dois limites nas trajetórias 1 a 3 | — | ok |
| S9-A2 (conta da janela) | 2 testes, 0 falhas | ≥ 2 | ok |
| S9-A2 (exportação real) | 2 testes, 0 falhas | ≥ 2 | ok |
| S9-A2 (lote) | 3 testes, 0 falhas | ≥ 3 | ok |
| S9-A2 (ferramenta Imagem) | 9 testes Vitest, 0 falhas | ≥ 8 | ok |
| S9-A2 (CLI real) | `ae process --reframe 1:1 --lut`: `format` 1,5 e um zoom de 1,875 no JSON; a LUT "Inverte" a 100 % no projeto | 1,5× e 1,875× | ok |
| S9-A3 (conta da cor) | 5 testes, 0 falhas | ≥ 3 | ok |
| S9-A3 (fala base) | pior 0,58 %, em (b); controle B×E de 3,06 % ou mais | ≤ 1,0 % | ok |
| S9-A3 (imagem colorida) | (a) 0,87 %, **(b) 1,22 %, (c) 1,15 %**; pela tabela neutra, só diagnóstico: 0,46 %, 0,92 %, 0,81 % | ≤ 1,0 % | **reprovado (ressalva)** |
| S9-A3 (HLG) | pior 0,44 %, em (c) | ≤ 1,0 % | ok |
| S9-A3 (paridade sem perdas) | pior 0,156 %; no máximo 1 nível por pixel; controles: vizinho mais próximo 3 níveis, tabela deslocada 4 níveis | ≤ 1,0 %, ≤ 1 nível, controles > 1 nível | ok |

As fixtures não mudaram (hash BLAKE3 antes e depois). Os testes de exportação rodam com `AE_REQUIRE_H264=1`, e o `results.json` do S9-A3 é apagado antes de cada rodada: sem encoder ou sem a rodada do Edge, a medição falha, em vez de passar vazia.

A primeira rodada do `accept` reprovou também o S9-A1, com todos os números dentro dos limites: o parser perdia a primeira linha `METRIC` (a6a9ef5).

`cargo xtask verify` completo sobre ada8f73, rodado pelo 3º ciclo de auditoria (log em `logs/audit09c-verify.log`; as rodadas sobre eb9c696 e e2703e0 em `logs/verify09b.log` e `logs/audit09b-verify.log`): exit code 0, 11 de 11 passos, com 538 testes Rust (rustfmt, clippy, cargo test, eslint, typecheck, prettier, Vitest, Playwright, licenças npm, cargo deny e lista de terceiros). A Vitest dá 208 testes em 38 arquivos; o Playwright, 23 testes e 1 pulado (`colour-parity.spec.ts`, que só roda no `accept`, com os quadros gravados).

A primeira rodada completa, sobre 5f85074 (`logs/verify09.log`), falhou em dois pontos:

- **Vitest:** 2 testes do `AppShell` falharam porque o mock do backend não tinha a função nova `exportUpscale`. Corrigido em 82fc6bf.
- **Playwright:** os dois testes de 60 fps deram 56,6 e 56,8 fps (de novo 56,9 e 56,7), contra o mínimo de 58. Uma página vazia no mesmo Edge deu 54,8 fps duas vezes: o teto do ambiente estava abaixo do critério, como na Sprint 7. O bloqueio foi registrado como B9. Mais tarde, a página vazia voltou a 57,7 fps, os dois testes passaram (`logs/e2e-fps09b.log`) e o `verify` completo acima fechou com exit 0. O critério de 58 fps não foi alterado.

## Critérios de aceite

- **S9-A1 [M]:** pela regra do ADR 0020, item 22. Detecções simuladas a 10 por segundo, com ruído gaussiano de 12 px no centro e de 5 % no tamanho, 10 % perdidas e 2 % falsas, em 6 trajetórias e 3 formatos (17 pares), somando as seeds 1001 a 1010. O rosto verdadeiro tem de estar inteiro dentro da janela em pelo menos 98 % dos quadros de cada par. O jitter é medido no centro da janela, em pixels de saída: aceleração até 1,0 px/quadro² e tremor parado até 0,25 px/quadro. Controles: a detecção crua falha os dois limites, e a trajetória verdadeira passa com 100 %. **Amostras reais: não medido (B8, sem o modelo).**
- **S9-A2:** testes da conta da janela final (4K e HD para 9:16, HD sem formato, escala fora da faixa recusada), de uma exportação real, do relatório do lote, da ferramenta Imagem (Vitest) e do JSON da CLI real.
- **S9-A3 [M]:** pela regra do ADR 0020, item 24, com a nota da S9-T07. O shader real da prévia é aplicado sobre o quadro da exportação sem cor e comparado com o quadro da exportação com a cor, os dois decodificados pelo FFmpeg. Critério: média da diferença absoluta até 1,0 % em cada um de 5 quadros, em 3 fixtures e 3 ajustes.

## Problemas encontrados

- **Disco cheio (S9-T06).** O `verify --quick` parou com o C: em 10 MB. Foram apagados `target/debug/incremental` e as pastas de aceite das Sprints 0 a 7, todos regeneráveis.
- **Segunda reamostragem do croma (S9-T06 e S9-T07d).** Toda volta de YUV 4:2:0 para RGB e de volta reamostra o croma de novo, mesmo com a tabela neutra. Nas bordas de cor saturada da imagem de teste, isso basta para passar de 1 %. Três métodos de subida do croma foram medidos (0,84 %, 0,78 % e 0,74 % só na volta) e nenhum tira o excesso. É a ressalva do S9-A3.
- **Troca do `B` depois de medir (S9-T06), retirada (S9-T07d).** A nota da S9-T06 passou o `B` do critério para a exportação pela tabela neutra depois de ver os números. A nota da S9-T07 a retirou: o critério voltou ao texto fixado antes de medir, e o número pela tabela neutra ficou como diagnóstico.
- **Controles do S9-A3 cegos (S9-T07d).** Os controles de interpolação fixados antes de medir (média acima de 1 %) deram 0,26 % e 0,41 %. Uma célula da tabela de 65 pontos vale 4 níveis, que a média não vê. Um controle por pixel (desvio máximo acima de 1 nível) entrou e está no ADR como posterior à medição. Os 7,58 % do controle em Rust da S9-T06 vinham de girar a lista inteira da tabela; o deslocamento puro dá 0,41 %.
- **Legendas da prévia com formato (2044d94).** Com formato, a prévia montava as legendas na proporção da fonte, e a exportação na reenquadrada. Corrigido em `captions_view`, com teste.
- **Campo numérico vazio (c28a6e0).** Um campo esvaziado mandava zero. Corrigido na ferramenta Imagem e no painel de faixas da Sprint 8.
- **Primeira linha `METRIC` perdida (a6a9ef5).** Com `--nocapture`, o libtest escreve o nome do teste na mesma linha da primeira saída dele. O `accept` perdia um par do S9-A1 e reprovava a medição por incompleta, com todos os números dentro dos limites.

## Ressalvas

- **S9-A3 na imagem colorida.** O pior quadro dá 1,22 % no ajuste (b) e 1,15 % no (c), acima de 1,0 %. Na fala base (até 0,58 %) e no HLG (até 0,44 %), o critério passa. O shader faz a conta do `lut3d` (no máximo 1 nível por pixel sem codificação), e o excesso vem da segunda reamostragem do croma 4:2:0 da exportação. O critério proposto, pelo protocolo do `CLAUDE.md` §1, está no ADR 0020, item 24, nota da S9-T07, e a alternativa adotada está na nota do 3º ciclo. O critério não foi afrouxado: o `accept` marca a métrica como reprovada pela regra original.

## Pendências

- **Modelo de rosto (B8):** a detecção, o modo rosto e as medições com amostras reais esperam o download autorizado do YuNet.
- **Decodificador do webview:** o `<video>` do Edge, sem cor, difere do FFmpeg em 0,59 % na fala, 0,67 % no HLG e 4,03 % na imagem colorida, com o verde 1,5 nível acima. A prévia do app soma esse desvio ao da cor. Diagnóstico fora do critério (ADR 0020, item 24).
- **Zooms na timeline:** a timeline não desenha os zooms, nem o aviso de resolução deles (ADR 0020, nota do item 15).
- **Preset Vertical sem formato:** a prévia das legendas fica em 16:9, como antes da Sprint 9, enquanto a exportação sai em 9:16.
- **Bloqueios B5 e B6** (`docs/BLOQUEIOS.md`): continuam abertos e não dependem desta sprint.

## Arquivos criados e alterados

Lista completa de `git diff --name-status main...HEAD` (98 arquivos).

- **Novos (36):**
  - `apps/desktop/e2e/colour-parity.spec.ts`
  - `apps/desktop/e2e/frame-preview.spec.ts`
  - `apps/desktop/e2e/image-tool.spec.ts`
  - `apps/desktop/src-tauri/src/frame.rs`
  - `apps/desktop/src/features/frame/ImagePanel.test.tsx`
  - `apps/desktop/src/features/frame/ImagePanel.tsx`
  - `apps/desktop/src/features/frame/WindowOutline.test.tsx`
  - `apps/desktop/src/features/frame/WindowOutline.tsx`
  - `apps/desktop/src/features/frame/colourGl.ts`
  - `apps/desktop/src/features/frame/types.test.ts`
  - `apps/desktop/src/features/frame/types.ts`
  - `apps/desktop/src/features/probe/colourProbe.ts`
  - `crates/ae-analysis/src/faces.rs`
  - `crates/ae-analysis/tests/faces.rs`
  - `crates/ae-batch/tests/framing.rs`
  - `crates/ae-export/tests/colour.rs`
  - `crates/ae-export/tests/reframe.rs`
  - `crates/ae-frame/Cargo.toml`
  - `crates/ae-frame/src/colour.rs`
  - `crates/ae-frame/src/geometry.rs`
  - `crates/ae-frame/src/lib.rs`
  - `crates/ae-frame/src/one_euro.rs`
  - `crates/ae-frame/src/plan.rs`
  - `crates/ae-frame/src/reframe.rs`
  - `crates/ae-frame/src/track.rs`
  - `crates/ae-frame/src/zoom.rs`
  - `crates/ae-frame/tests/colour.rs`
  - `crates/ae-frame/tests/operations.rs`
  - `crates/ae-frame/tests/reframe.rs`
  - `crates/ae-frame/tests/zoom.rs`
  - `crates/ae-media/src/frames.rs`
  - `docs/adr/0020-decisoes-da-sprint-9.md`
  - `docs/sprints/sprint-09-metricas.json`
  - `docs/sprints/sprint-09.md`
  - `docs/usuario/imagem.md`
  - `xtask/src/sprint09.rs`
- **Alterados (62):**
  - `.gitignore`
  - `Cargo.lock`
  - `apps/desktop/e2e/caption-preview.spec.ts`
  - `apps/desktop/e2e/captions-panel.spec.ts`
  - `apps/desktop/e2e/proxy-progress.spec.ts`
  - `apps/desktop/e2e/timeline-edit.spec.ts`
  - `apps/desktop/e2e/timeline-fps.spec.ts`
  - `apps/desktop/e2e/timeline-tracks-fps.spec.ts`
  - `apps/desktop/e2e/timeline-tracks.spec.ts`
  - `apps/desktop/e2e/treated-voice.ts`
  - `apps/desktop/src-tauri/Cargo.toml`
  - `apps/desktop/src-tauri/src/batch.rs`
  - `apps/desktop/src-tauri/src/captions.rs`
  - `apps/desktop/src-tauri/src/commands.rs`
  - `apps/desktop/src-tauri/src/dto.rs`
  - `apps/desktop/src-tauri/src/lib.rs`
  - `apps/desktop/src-tauri/src/paths.rs`
  - `apps/desktop/src/bindings.ts`
  - `apps/desktop/src/features/export/ExportDialog.test.tsx`
  - `apps/desktop/src/features/export/ExportDialog.tsx`
  - `apps/desktop/src/features/layout/AppShell.test.tsx`
  - `apps/desktop/src/features/layout/AppShell.tsx`
  - `apps/desktop/src/features/player/Player.tsx`
  - `apps/desktop/src/features/tracks/TracksPanel.test.tsx`
  - `apps/desktop/src/features/tracks/TracksPanel.tsx`
  - `apps/desktop/src/i18n/locales/pt-BR.json`
  - `apps/desktop/src/lib/backend.ts`
  - `apps/desktop/src/main.tsx`
  - `apps/desktop/src/store/app.ts`
  - `apps/desktop/src/store/ui.ts`
  - `crates/ae-analysis/Cargo.toml`
  - `crates/ae-analysis/src/lib.rs`
  - `crates/ae-batch/Cargo.toml`
  - `crates/ae-batch/src/batch.rs`
  - `crates/ae-batch/src/pipeline.rs`
  - `crates/ae-batch/tests/anchors.rs`
  - `crates/ae-batch/tests/batch.rs`
  - `crates/ae-batch/tests/effects.rs`
  - `crates/ae-batch/tests/music.rs`
  - `crates/ae-cli/Cargo.toml`
  - `crates/ae-cli/src/main.rs`
  - `crates/ae-core/src/media.rs`
  - `crates/ae-effects/tests/export.rs`
  - `crates/ae-export/Cargo.toml`
  - `crates/ae-export/src/cut_graph.rs`
  - `crates/ae-export/src/export.rs`
  - `crates/ae-export/src/lib.rs`
  - `crates/ae-export/src/presets.rs`
  - `crates/ae-export/tests/export.rs`
  - `crates/ae-media/src/lib.rs`
  - `crates/ae-media/src/probe.rs`
  - `crates/ae-media/src/transcode.rs`
  - `crates/ae-store/tests/project.rs`
  - `docs/BLOQUEIOS.md`
  - `docs/DECISOES.md`
  - `docs/PROGRESSO.md`
  - `docs/usuario/README.md`
  - `xtask/Cargo.toml`
  - `xtask/src/accept.rs`
  - `xtask/src/main.rs`
  - `xtask/src/sprint02.rs`
  - `xtask/src/sprint04.rs`

Os testes e os `xtask` de sprints anteriores que aparecem como alterados só montam as estruturas com os campos novos (`color_space`, `color_range`, `framing`, `video_source_filters`) ou ganham o mock de `frame_view`.

## Auditoria

### Ciclo 1: REPROVADA, só pelo C1

O auditor rodou o `verify` completo e o `accept` sobre 0dbeb05. O `verify` saiu com exit code 1 pelos dois testes de 60 fps (56,75 e 56,83 fps), sem bloqueio registrado. S9-A1 e S9-A2 ok. S9-A3 da imagem colorida aceito como ressalva documentada; o controle por pixel do S9-A3 também, por estar declarado como posterior à medição. Fixtures iguais antes e depois.

Achados e correções (eb9c696, salvo onde dito):

1. **C1, bloqueante:** registrado o B9, com as medições. O teto do ambiente voltou, e o `verify` completo fechou com exit code 0 sobre o código de eb9c696.
2. **Alternativas do S9-A3:** medida a prévia que imita o 4:2:0 da exportação, que piora (1,38 % no pior caso). A exportação em 4:4:4 foi descartada por compatibilidade com as redes e os players. O critério proposto deixou de ser "para decisão humana" e segue o protocolo. ADR 0020, item 24, nota do 1º ciclo.
3. **Mensagens de erro:** enquadramentos sobrepostos, enquadramento inexistente e LUT ausente ganharam códigos e textos próprios (`holdOverlap`, `unknownHold`, `missingLut`). Antes, mostravam as mensagens de música ou de conflito.
4. **Texto em inglês na interface:** a visão manda só o título da LUT ausente, e a frase é montada pelo i18n.
5. **Teste pela tabela neutra:** renomeado para `guard_the_colour_arithmetic_through_the_neutral_export`, e a métrica S9-A3-conta se descreve como guarda da conta, fora do critério.
6. **Relatório:** período, commits do `accept` e do `verify` e lista de arquivos corrigidos.
7. **ADR e repositório:** "oito arquivos de mock" no ADR 0020; `HANDOFF.md` no `.gitignore`.

### Ciclo 2: REPROVADA, só pelo C4 (documentação)

O auditor rodou o `verify` completo (exit code 0, 11 de 11) e o `accept` (12 de 13, só a ressalva) sobre e2703e0. C1, C2, C3, C5, S9-A1 e S9-A2 ok; S9-A3 com a ressalva aceita.

**O que aconteceu com o histórico.** Durante a sessão, outra sessão do usuário trabalhava no mesmo repositório, no branch `docs/frontend-nextjs` (ADR 0021, troca do frontend para Next.js). Às 11:56 o checkout mudou para esse branch, e o commit das correções do 1º ciclo (0a43f31) e o da documentação (e82fd31) foram feitos nele, levando junto os arquivos daquela sessão. Às 12:06 a outra sessão separou os dois trabalhos: as correções da Sprint 9 foram refeitas em `sprint/09-reframe-zoom-color` como eb9c696 e e2703e0, com o mesmo código, e o ADR 0021 ficou só em `docs/frontend-nextjs` (33dcbba). Os commits antigos ficaram em `backup/docs-frontend-nextjs-misturado`. Nada disso entra no main com esta sprint.

Achados e correções:

1. **Commits citados fora do branch:** as referências a 0a43f31 e e82fd31 passaram a eb9c696 e e2703e0.
2. **"Última verificação completa"** do `PROGRESSO.md` atualizada para a Sprint 9.
3. **Lista de arquivos** refeita a partir do `git diff --name-status main...HEAD`.
4. (Não bloqueante) O alvo da auditoria mudou de e82fd31 para e2703e0 durante a rodada; o código é o mesmo.
5. (Não bloqueante) Os mocks de `frame_view` são 10, e não 8: corrigido no ADR 0020.
6. (Não bloqueante) Teste novo da passagem de `FrameError` para os códigos de erro, em `frame.rs`.
7. (Não bloqueante) "`AnalysisKind` ganha `Faces`" corrigido no ADR 0020: ele entra com o modelo.
8. (Não bloqueante) "Flag desligada" e "`lut3d` e `eq`" corrigidos no `PROGRESSO.md` e no `BLOQUEIOS.md`.

### Ciclo 3: APROVADA COM RESSALVAS

O auditor rodou o `verify` completo sobre ada8f73: exit code 0, 11 de 11 passos, 538 testes Rust, 208 da Vitest e 23 do Playwright, com os dois de 60 fps. Rodou também o `accept`: 12 de 13 métricas, com os valores iguais aos do JSON versionado. As fixtures ficaram intactas (SHA-256 antes e depois). C1 a C5, S9-A1 e S9-A2 ok. S9-A3 da imagem colorida aceito como ressalva: medição real, causa, alternativas medidas e critério proposto estão no ADR 0020, e o critério original continua no `accept`.

Achados não bloqueantes, todos corrigidos antes do merge:

1. A seção Ressalvas ainda falava em "decisão humana": corrigido.
2. A alternativa adotada estava só implícita: o ADR 0020, item 24, ganhou a nota do 3º ciclo, que diz o que vai no produto.
3. O recorte do critério proposto por tipo de conteúdo foi feito depois de ver os números: o ADR diz isso abertamente na mesma nota, e a sprint fica CONCLUÍDA COM RESSALVAS.
4. Os resultados citados passaram para ada8f73 e para os logs do 3º ciclo.
5. Resultado, auditoria, PROGRESSO e S9-T08 preenchidos.
6. O `accept` da Sprint 9 não mede o invariante INV-dados. O auditor conferiu à mão que nada foi gravado em `%LOCALAPPDATA%` fora de ParecerEdit. A medição volta no `accept` da Sprint 10.
7. A mensagem do commit e2703e0 cita 0a43f31, que está fora do branch. Corrigir exigiria reescrever o histórico, o que é proibido. Fica só registrado aqui.
