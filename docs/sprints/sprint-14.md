# Sprint 14 — Prévia completa da sequência

- **Branch:** `sprint/14-sequence-preview`, a partir de `main` com a versão 2.1.0
- **Período:** 2026-12-18
- **Decisões:** [ADR 0027](../adr/0027-decisoes-da-sprint-14.md), com as regras de medição fixadas antes de qualquer código e cada esclarecimento gravado antes da mudança que ele cobre
- **Pedido:** `DECISOES.md`, item 16 (Sprints 14 e 15, a partir das pendências da Sprint 13)
- **Documentação do usuário:** [Sequência de vários vídeos](../usuario/sequencia.md), seção "Prévia"

## O que foi feito

1. **Escopo e ADR (S14-T01).** As Sprints 14 e 15 entraram em `SPRINTS.md`. O ADR 0027 fixou as decisões e as regras de medição antes do código. O red team achou um problema: as sondas do S14-A1 e do S14-A3 eram alimentadas por cenas montadas à mão. Agora o `xtask` monta um projeto real e chama a mesma função que o comando do app.
2. **O que o Rust entrega (S14-T02).** O comando `sequence_preview` devolve, para cada clipe, o que a exportação usa. Ele faz a mesma leitura do `read_sequence_edits` (`clip_edits`) e entrega:
   - as legendas, o enquadramento, a cor, a voz tratada e os efeitos do clipe;
   - as regiões de ducking da música da sequência;
   - o início de cada clipe no arquivo exportado.
3. **Palco por elemento (S14-T03).** Cada um dos dois `<video>` do motor da Sprint 13 tem um palco (`clipStage.ts`). O palco tem a tela de cor (WebGL), a janela do enquadramento, a camada de legendas com o seu worker e a voz do clipe. A geometria, o enquadramento e a cor ficam num módulo comum aos dois players (`features/frame/stage.ts`). O motor só dá o elemento como pronto quando três coisas estão no lugar:
   - a cena de legendas confirmada pelo worker;
   - a tabela de cor posta;
   - o quadro de entrada desenhado.
4. **Som (S14-T04).** Cada palco tem a voz tratada, com a correção de deriva do player de um vídeo. Os valores de seguimento foram medidos numa prova antes do código. Os efeitos do clipe e a música da sequência passam por `SequenceSounds`, com o ducking da exportação.
5. **Controles (S14-T05).** Antes/Depois da voz, área segura das legendas e "Mostrar o quadro inteiro" passaram a valer no modo sequência.
6. **Sondas e medição (S14-T06).** Todas as sondas rodam no app real, sobre um projeto montado pelo `xtask`:
   - S14-A1 e S14-A5: legendas;
   - S14-A2 e S14-A4: passagens, pulos e som;
   - S14-A3: cor e enquadramento. O palco da página recebe o que o app leu do projeto, e o Playwright compara cada quadro com a exportação.

   A medição achou bugs e imprecisões, descritos em "Problemas encontrados".

## Resultados

### Rodada final sobre fff2d6b (o accept) e 925feed (o verify)

- `cargo xtask verify` (completo): exit code 0, todos os passos (`logs/verify-s14.log`). Inclui `cargo test`, Vitest, Playwright, `cargo deny` e as licenças.
  - A primeira rodada parou no Prettier, por formatação de `e2e/voice-sync.spec.ts`. Corrigida em 925feed, só formatação.
- `cargo xtask accept --sprint 14`: exit code 1. Foram 18 métricas: 17 aprovadas e o S14-A4 reprovado (`logs/accept-s14.log`, `docs/sprints/sprint-14-metricas.json`).

| Métrica | Resultado |
|---|---|
| S14-relogio | 1 µs entre o início que a prévia dá à música e o da exportação; controle 113 344 µs |
| S14-A1 | 0,346 % do quadro (≤ 0,5), todo `atUs` no começo do quadro; controle 3 de 3 reprovados |
| S14-A2 | 50 de 50 passagens em dia, 0 quadros errados |
| S14-A2-pulos | 51 de 51 |
| S14-A2-camadas | 0 de 765 quadros com camada de outro clipe |
| S14-A2-controle | 27 de 50, só registrado |
| S14-A3 | pior quadro 0,672 % (≤ 1); barras 0,007 % |
| S14-A3, controles | LUT do vizinho ≥ 3,603 %; 2 px de deslocamento ≥ 1,143 % |
| S14-A4 | **reprovado.** Pior clipe 25 %: música 528 de 545 amostras a até 1 quadro, 6 clipes abaixo de 95 %; voz 662 de 663, 1 clipe abaixo. Controle (esperado deslocado 100 ms) reprovado, como deve |
| S14-A5 | 100 % dos quadros apresentados (≥ 97); sincronia 100 % |
| Auxiliares (ADR 0027, item 15) | teto da página vazia 59,8 fps; S13-A4 de novo 60,0 fps; S13-A5 de novo 6 de 6 |

### S14-A4 em várias rodadas

A mesma versão do código varia de uma rodada para outra. Por isso, o S14-A4 foi medido em várias rodadas (tabela no ADR 0027, item 8):

| Rodada | Versão | Música a até 1 quadro | Clipes abaixo de 95 % | Voz a até 1 quadro |
|---|---|---|---|---|
| anterior, r1 | pré-carga da música (`1af72b2`) | 511 de 546, 502 de 546 | 16, 16 | 661, 661 de 663 |
| r2 | sem pré-carga | 530 de 545 | 8 | 657 de 663 |
| r3, r5, final | média de 6 quadros e correção até 3 ms (`fff2d6b`) | 533, 536, 528 de 545 | 5, 6, 6 | 663, 661, 662 de 663 |
| r4 | correção mais forte (rejeitada) | 494 de 545 | 14 | 662 de 663 |

- Com o seguidor da voz intocado, a voz passou em 1 rodada de 7 (r3). Na medição que fixou os valores dela (ADR 0027, item 6), deu 663 de 663.
- A análise está em `scripts/s14-a4-analise.py`. Quase todas as amostras fora de 1 quadro estão em clipes de 25 fps. Num monitor de 60 Hz, cada quadro fica 2 ou 3 atualizações na tela, e a imagem anda a 0,96–0,98 do relógio.
- Medianas nos clipes de 25 fps: voz de +4 a +9 ms, música de +10 a +16 ms. Nos clipes de 30 fps, ficam perto de 0.
- A partida da peça de música (clipe 9) passou na r3 e falhou na r4 e na final.

### Outras provas

- e2e do palco depois das mudanças da T06: `frame-preview.spec.ts` e `sequence-stage.spec.ts`, 3 de 3 (`logs/s14-e2e-t06.log`).
- Testes da exportação depois da correção das marcas de cor: `ae-export` passou (`logs/test-ae-export-s14.log`) e `ae-batch --test sequence` passou 13 de 13. Um teste novo exporta de verdade uma sequência com cor num clipe e não no outro. Sem a correção, ele reprova com o erro de antes.
- Piso medido com o FFmpeg antes da conta do S14-A3, no ADR 0027, item 12. Para cada caso, a diferença dentro do quadro e com 2 px de deslocamento:
  - fixture rot90: 1,16–1,41 % dentro do quadro e 0,75–0,91 % deslocada no quadro todo. Daí a medida por região;
  - 9:16: 0,60–0,62 % e 1,55–1,61 %;
  - zoom: 0,60–0,73 % e 1,37–1,53 %.

## Critérios de aceite

| Critério | Medição | Resultado |
|---|---|---|
| S14-A1 [M] | Diferença da legenda entre a prévia e a exportação da sequência em 20 quadros, os dois lados de cada emenda (itens 1 e 10) | 0,346 % — aprovado |
| S14-A2 [M] | Passagens e pulos com as camadas ligadas a até 1 quadro, quadro certo (item 11) | 50 de 50 e 51 de 51, 0 errados — aprovado |
| S14-A3 [M] | Cor e enquadramento da prévia contra a exportação, quadros de cada clipe, até 1 % (item 12) | 0,672 % — aprovado |
| S14-A4 [M] | Voz e música a até 1 quadro da imagem, em cada clipe, a partir do 3º quadro (item 13) | 25 % no pior clipe, contra ≥ 95 % — **reprovado** |
| S14-A5 [M] | Legenda animada a 30 fps, ≥ 97 % dos quadros apresentados (item 14) | 100 % — aprovado |

## Problemas encontrados

1. **Cor da prévia no app real.** Os proxies chegam por `stream://`, que é outra origem. Sem `crossOrigin`, a tela de cor não lia o quadro (`SecurityError` no `texImage2D`), e a reprodução parava na primeira emenda. Corrigido em 94e90e1.
   - No palco da sequência, isso foi medido.
   - No player de um vídeo, é inferência pelo mesmo esquema: a prévia de cor não teria desenhado no app real desde a Sprint 9, v2.1.0 incluída. Nenhuma sonda roda o player de um vídeo no app.
2. **Legendas do quadro seguinte.** Depois de um seek, e na entrada de cada emenda, o palco desenhava as legendas do quadro seguinte. Agora desenha para o começo do quadro na tela (`frameStartSeconds`, 60b28ef).
3. **Sequência com cor em alguns clipes não exportava (Sprint 13, v2.1.0 incluída).**
   - Causa: a cadeia de cor marcava o segmento como BT.709 de faixa limitada, e a emenda por cópia recusava o segmento sem cor ao lado.
   - Primeira correção, descartada antes do commit: marcar todo segmento como BT.709. Ela mudaria a cor das legendas queimadas, porque a sobreposição converte com BT.601 numa fonte sem marca.
   - Correção adotada (00ec699): cada segmento leva a descrição de cor da sua fonte.
4. **Meio pixel no encaixe 9:16.** O palco encaixava o clipe pelo aspecto exato: 405 px a partir de 437,5. A exportação tem 406 px a partir de 436, porque o `pad` arredonda o deslocamento para par. Esse meio pixel dava 2,7 % de diferença. Agora o palco usa o arredondamento do `fit_filter` (`exportFitBox`, e464b19).
5. **Leitura dos quadros na medida do S14-A3.** O FFmpeg lê uma fonte sem marca como BT.601, e a cadeia de cor do app a lê como BT.709. A medida lê a fonte e a exportação como BT.709, a leitura da cadeia (ADR 0027, item 12).
6. **Ruído das duas codificações no S14-A1.** Fora das legendas, as duas exportações diferem 1,08 % pelo codificador. A conta passou a valer dentro do recorte da legenda, com os pixels de fora contados acima do nível 127 (esclarecimento do item 10, medido antes da mudança). Isso fechou a passagem vazia nos recortes sem legenda.
7. **A pré-carga da música piorou o S14-A4.** O commit `1af72b2` foi medido só depois de entrar. Sem a pré-carga, a música deu 530 contra 502–511 com ela. Revertido em f6caec9.
8. **Disco cheio.** No meio da T06, o disco chegou a 0 bytes livres. Foi apagado só o cache de compilação incremental em `target/debug/incremental`, dentro do projeto, e o disco voltou a 42 GB livres.

## Pendências

- **S14-A4 reprovado.** O que sobra está nos clipes de 25 fps num monitor de 60 Hz (ADR 0027, item 8). Ficaram de fora:
  - mirar o som mais cedo nesses clipes: o número depende da taxa da tela e da máquina da medida;
  - mexer na regra.

  O critério segue para a auditoria com os números de todas as rodadas.
- **Fontes com descrições de cor diferentes.** Um celular marcado BT.709 e uma gravação de tela sem marca continuam sem emenda por cópia, com o erro explícito de antes (ADR 0027, item 12). Resolver exige converter tudo para um espaço de cor só, legendas incluídas.
- **Player de um vídeo no app real.** Nenhuma sonda o mede no WebView2. A falha de `crossOrigin` dele é inferida.
- **Música e sobreposições de cada vídeo** na prévia e na exportação da sequência: Sprint 15.

## Arquivos criados e alterados

Contagem de `git diff --name-status main...HEAD`: 17 arquivos criados e 54 alterados, mais este relatório e as métricas.

**Criados:**

- App: `features/frame/stage.ts` e o teste; `features/player/clipStage.ts`, `sequenceSounds.ts`, `voiceFollower.ts` e os testes; `features/probe/SequenceProjectProbe.tsx`, `StageMeasurement.tsx`, `projectProbe.ts` e o teste.
- e2e: `sequence-stage.spec.ts`, `sequence-colour.spec.ts`, `voice-sync.spec.ts`.
- Medição e documentos: `xtask/src/sprint14.rs`, `scripts/s14-a4-analise.py`, `docs/adr/0027-decisoes-da-sprint-14.md`.

**Alterados (principais):**

- Núcleo: `ae-batch` (`sequence.rs` com `sequence_preview`, teste da emenda com cor), `ae-export` (`export.rs`), `ae-media` (`transcode.rs` com `source_colour` e `segment_marks`).
- App (Rust): `sequence.rs`, `probe.rs`, `stream.rs`, `frame.rs`, `captions.rs`, `audio.rs`, `effects.rs`, `tracks.rs`, `lib.rs`.
- App (frontend): `SequencePlayer.tsx`, `sequenceEngine.ts`, `sequencePlayback.ts`, `Player.tsx`, `CaptionLayer.tsx`, o worker de legendas, `musicPreview.ts`, os painéis de áudio, legendas e imagem, `AppShell.tsx`, `main.tsx`, `bindings.ts`, `backend.ts`, `store/app.ts`, `pt-BR.json`.
- Medição: `xtask/src/accept.rs`, `main.rs`, `sprint04.rs`, `sprint09.rs`, `sprint13.rs`.
- Documentos: `docs/DECISOES.md`, `docs/SPRINTS.md`, `docs/PROGRESSO.md`, `docs/usuario/sequencia.md`.

## Auditoria
