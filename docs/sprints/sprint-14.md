# Sprint 14 — Prévia completa da sequência

- **Branch:** `sprint/14-sequence-preview`, a partir de `main` com a versão 2.1.0
- **Período:** 2026-12-18
- **Decisões:** [ADR 0027](../adr/0027-decisoes-da-sprint-14.md), com as regras de medição fixadas antes de qualquer código. No 1º ciclo, os esclarecimentos dos itens 10, 11 e 12 foram gravados depois das rodadas que eles explicam, e a auditoria apontou isso. A partir do 2º ciclo, cada esclarecimento tem commit próprio, antes da rodada que o usa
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
7. **1º ciclo de auditoria.** O aviso de vídeo não analisado na seção da música da sequência; as camadas que falham; os testes do palco; a legenda do S14-A1 achada pelo motor nativo; e a música da sequência por Web Audio, que substitui o elemento `<audio>` só na sequência (o player de um vídeo continua com o `MusicPreview`).

## Resultados

### Rodada de registro final, sobre c57c539 (depois do 3º veredito)

- `cargo xtask accept --sprint 14`, sem variáveis de desenvolvimento: exit code 1. São 23 métricas, com 22 aprovadas e o S14-A4 reprovado pela regra do ADR 0027 (`logs/accept-s14-final.log`, `docs/sprints/sprint-14-metricas.json`, cópia da sonda em `logs/s14-a4-final.json`).
  - S14-A4: pior clipe 77,8 %; música 525 de 546, com 18 clipes abaixo de 95 %; voz 663 de 663.
  - `S14-A4-ressalva` passou: pior amostra 38,8 ms, pior mediana 19,9 ms.
  - `S14-A4-ressalva-controle` passou: com o clipe 0 deslocado 100 ms e 40 ms, a guarda reprova nos dois casos.
  - Os outros critérios ficaram iguais: A1 0,346 %, A2 50 de 50 e 51 de 51, A3 0,672 %, A5 100 %, teto 59,997 fps, S13-A4 60,0 fps.
- `cargo xtask verify` (completo): exit code 0 (`logs/verify-s14-final.log`).

### Rodada de registro do 3º ciclo, sobre dfa3c1f

- `cargo xtask accept --sprint 14`, sem variáveis de desenvolvimento: exit code 1. São 21 métricas, com 20 aprovadas e o S14-A4 reprovado: pior clipe 87,5 %, música 529 de 546, 17 clipes abaixo de 95 %, voz 663 de 663 (`logs/accept-s14-c3.log`, `docs/sprints/sprint-14-metricas.json`, cópia da sonda em `logs/s14-a4-accept-c3.json`). A métrica nova `S14-A4-pulo`, só de diagnóstico, mostra 17 quadros de pulo fora na ponta cedo e 0 na tardia.
- `cargo xtask verify` (completo): exit code 0 (`logs/verify-s14-c3.log`).
- Rodadas c3f1 a c3f5 do S14-A4: música 526 / 527 / 528 de 546 (mín / mediana / máx), 17 / 18 / 20 clipes abaixo de 95 % na voz ou na música, voz 656 / 661 / 663 de 663. Em todas, as faltas da voz caem em quadros com o callback atrasado.
- O ADR 0028 traz a medição real, as três causas e o critério da ressalva. A guarda é feita por clipe e por som: a mediana fica a até 1 quadro e toda amostra a até 2 quadros. Ela foi escrita depois de todas as rodadas e entra como diagnóstico (`S14-A4-ressalva`), com controle. Nas 15 rodadas com Web Audio, ela passa, e os controles de 100 ms e 40 ms reprovam.

### Rodada de registro do 2º ciclo, sobre ee4ee45 (o accept) e 4634019 (o verify)

- `cargo xtask accept --sprint 14`, sem `PARECEREDIT_ACCEPT_ONLY` e sem `PARECEREDIT_S14_SO_30`: exit code 1. Foram 20 métricas: 19 aprovadas e o S14-A4 reprovado (`logs/accept-s14-c2.log`, `docs/sprints/sprint-14-metricas.json`, cópia da sonda em `logs/s14-a4-accept-c2.json`).
- `cargo xtask verify` (completo): a primeira rodada (`logs/verify-s14-c2.log`) parou no Prettier, num teste formatado depois da edição, e num e2e que ainda esperava a dica antiga da música da sequência, trocada em 698ae1d. Os dois foram corrigidos em 4634019, e o spec passou 13 de 13 (`logs/s14-e2e-c2.log`). A segunda rodada, sobre 4634019, fechou com exit code 0, 11 de 11 passos (`logs/verify-s14-c2b.log`).

| Métrica | Resultado |
|---|---|
| S14-relogio | 1 µs entre o início que a prévia dá à música e o da exportação; controle 113 344 µs |
| S14-A1 | 0,346 % do quadro (≤ 0,5), todo `atUs` no começo do quadro. Controles: quadro anterior 6 de 6 e captura vazia 16 de 16 reprovados, como devem |
| S14-A2 | 50 de 50 passagens em dia, 0 quadros errados |
| S14-A2-pulos | 51 de 51 |
| S14-A2-camadas | 0 de 765 quadros com camada de outro clipe; controle (voz do clipe 10 quebrada) 16 quadros contados |
| S14-A2-controle | 28 de 50, só registrado |
| S14-A3 | pior quadro 0,672 % (≤ 1); controles LUT do vizinho 3,603 % e 2 px de deslocamento 1,143 % |
| S14-A4 | **reprovado.** Pior clipe 87,5 %: música 528 de 546 amostras a até 1 quadro, 18 clipes abaixo de 95 %; voz 663 de 663. Controle (esperado deslocado 100 ms) reprovado, como deve |
| S14-A5 | 100 % dos quadros apresentados (≥ 97); sincronia 100 % |
| Auxiliares (ADR 0027, item 15) | teto da página vazia 60,0 fps; S13-A4 de novo 60,0 fps; S13-A5 de novo 6 de 6 |

### S14-A4: o que mudou no 2º ciclo e o que sobra

A contagem é a do xtask (`sound_shares`): toda amostra a partir do 3º quadro conta, e o som parado conta como fora. Com 8 a 18 amostras por clipe, "pelo menos 95 % em todo clipe" quer dizer nenhuma falta no clipe.

- **Com o elemento `<audio>`** (1º ciclo, contagem refeita): música de 494 a 536 de 546 em 7 rodadas, de 6 a 16 clipes abaixo. A média de 6 quadros ficou dentro do ruído e foi revertida. A tabela está no ADR 0027, item 8. Os números do 1º relatório (denominador 545, "quase tudo em 25 fps", "a partida passou na r3") vinham de um script que pulava as amostras paradas, e estavam errados.
- **Com a música por Web Audio** (84904b8): cada trecho é o arquivo decodificado, agendado no relógio do `AudioContext`. A música é medida pelo relógio de saída do contexto, no instante em que o quadro aparece (item 13).

| Rodadas (2º ciclo) | Música a até 1 quadro (mín / mediana / máx) | Clipes abaixo de 95 % (voz ou música) | Voz a até 1 quadro |
|---|---|---|---|
| f1 a f5 | 523 / 526 / 528 de 546 | 17 / 20 / 21 | 659 / 662 / 663 de 663 |
| registro | 528 de 546 | 18 | 663 de 663 |
| b30-1 e b30-2, só 30 fps | 512 e 509 de 546 | 34 e 34 | 663 e 661 de 663 |

As causas, separadas (ADR 0027, item 13, "Resultado do 2º ciclo"):
- **A, partida do trecho:** resolvida, com 0 amostras paradas em todas as rodadas.
- **B, acúmulo depois das emendas:** resolvido. Depois de um pulo, a música fica de −18 a +14 ms.
- **C, 25 fps num monitor de 60 Hz:** não é o que reprova, porque a sequência só de 30 fps reprova mais clipes.
- **D, o quadro do pulo de um corte:** de 17 a 34 faltas por rodada. O WebView2 não informa quando esse quadro aparece: o `expectedDisplayTime` vem antes do callback, e o callback cai no instante do quadro anterior. A medida o põe 1 quadro do clipe adiantado, de −33,3 a −37,6 ms.
- **Fora disso:** de 0 a 3 amostras de música por rodada (+33 a +43 ms, depois de um quadro segurado), e de 0 a 4 de voz (+34 a +42 ms, quase sempre no clipe 22).

Proposta de critério do 2º ciclo, registrada e não aplicada: o quadro do pulo sai da conta e é relatado à parte. Contando a rodada de registro, passariam 3 das 8 (a primeira versão deste relatório dizia "2 das 7"). A auditoria do 2º ciclo a reprovou; o 3º ciclo mediu o quadro do pulo (ADR 0027, item 13).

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
| S14-A1 [M] | Diferença da legenda entre a prévia e a exportação da sequência em 20 quadros, os dois lados de cada emenda (itens 1 e 10) | 0,346 %, controles 6 de 6 e 16 de 16 — aprovado |
| S14-A2 [M] | Passagens e pulos com as camadas ligadas a até 1 quadro, quadro certo (item 11) | 50 de 50 e 51 de 51, 0 errados, 0 de 765 camadas — aprovado |
| S14-A3 [M] | Cor e enquadramento da prévia contra a exportação, quadros de cada clipe, até 1 % (item 12) | 0,672 % — aprovado |
| S14-A4 [M] | Voz e música a até 1 quadro da imagem, em cada clipe, a partir do 3º quadro (item 13) | 87,5 % no pior clipe, contra ≥ 95 % — **reprovado**; critério novo proposto no ADR 0028 |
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
6. **Ruído das duas codificações no S14-A1.** Fora das legendas, as duas exportações diferem 1,08 % pelo codificador. No 1º ciclo, a conta passou a valer dentro do recorte da legenda, com os pixels de fora contados acima do nível 127. A auditoria mostrou que isso deixava passar uma prévia vazia nos quadros de entrada da animação: 23 de 459 quadros. No 2º ciclo, fora do recorte, conta o pixel onde o motor nativo de legendas desenha (2a90d42), com o controle novo da captura vazia.
7. **A pré-carga da música piorou o S14-A4.** O commit `1af72b2` foi medido só depois de entrar. Sem a pré-carga, a música deu 530 contra 502–511 com ela. Revertido em f6caec9.
8. **Camadas que falham.** O S14-A2-camadas não via uma camada que falhou ao carregar, e nem o palco escondido. Agora uma camada que falha nunca conta como do clipe (`FAILED_LAYER`, 45e61d9), e o controle quebra a voz do clipe 10.
9. **Música por elemento.** A pré-carga e a média de 6 quadros foram medidas e revertidas. O elemento perdia tempo na partida, em cada troca de velocidade e em cada pulo, e a música passou para o Web Audio (84904b8).
10. **Disco cheio.** No meio da T06, o disco chegou a 0 bytes livres. Foi apagado só o cache de compilação incremental em `target/debug/incremental`, dentro do projeto, e o disco voltou a 42 GB livres.

## Pendências

- **S14-A4 reprovado nos 3 ciclos; ressalva no ADR 0028.** Ele continua reprovado no accept, pela regra do ADR 0027. A guarda da ressalva é só diagnóstico.
- **A música fica à frente depois que a imagem atrasa** (ADR 0028, causa 3). São de +33 a +43 ms por até 3 quadros. A correção vai para a Sprint 15: pôr a música de volta no primeiro quadro que estiver 1 quadro inteiro fora.
- **A voz dos clipes de 25 fps** tem a mediana em até 23,7 ms. Falta estudar se ela deve mirar mais cedo.
- **`__stageDump` no pacote de produção.** A função global da medida do S14-A3 fica no bundle, como a `__colourMeasurement` da Sprint 9. Ela só lê o palco: não muda nada e não é chamada pela interface.
- **Fontes com descrições de cor diferentes.** Um celular marcado BT.709 e uma gravação de tela sem marca continuam sem emenda por cópia, com o erro explícito de antes (ADR 0027, item 12). Resolver exige converter tudo para um espaço de cor só, legendas incluídas.
- **Player de um vídeo no app real.** Nenhuma sonda o mede no WebView2. A falha de `crossOrigin` dele é inferida.
- **Música e sobreposições de cada vídeo** na prévia e na exportação da sequência: Sprint 15.

## Arquivos criados e alterados

Contagem de `git diff --name-status main...HEAD`: 25 arquivos criados (este relatório, as métricas, `docs/ANDAMENTO.md` e o ADR 0028 incluídos) e 55 alterados.

**Criados:**

- App: `features/frame/stage.ts` e o teste; `features/player/clipStage.ts`, `sequenceSounds.ts`, `voiceFollower.ts` e os testes; `features/tracks/bufferMusic.ts` e o teste; `SequenceMusic.test.tsx`; `features/probe/SequenceProjectProbe.tsx`, `StageMeasurement.tsx`, `projectProbe.ts` e o teste.
- e2e: `sequence-stage.spec.ts`, `sequence-colour.spec.ts`, `voice-sync.spec.ts`.
- Medição e documentos: `xtask/src/sprint14.rs`, `scripts/s14-a4-analise.py`, `docs/adr/0027-decisoes-da-sprint-14.md`, `docs/adr/0028-ressalva-s14-a4.md`.

**Alterados (principais):**

- Núcleo: `ae-batch` (`sequence.rs` com `sequence_preview`, teste da emenda com cor), `ae-export` (`export.rs`), `ae-media` (`transcode.rs` com `source_colour` e `segment_marks`).
- App (Rust): `sequence.rs`, `probe.rs`, `stream.rs`, `frame.rs`, `captions.rs`, `audio.rs`, `effects.rs`, `tracks.rs`, `lib.rs`.
- App (frontend): `SequencePlayer.tsx`, `sequenceEngine.ts`, `sequencePlayback.ts`, `Player.tsx`, `CaptionLayer.tsx`, o worker de legendas, `musicPreview.ts`, os painéis de áudio, legendas e imagem, `AppShell.tsx`, `main.tsx`, `bindings.ts`, `backend.ts`, `store/app.ts`, `pt-BR.json`.
- Medição: `xtask/src/accept.rs`, `main.rs`, `sprint04.rs`, `sprint09.rs`, `sprint13.rs`.
- Documentos: `docs/DECISOES.md`, `docs/SPRINTS.md`, `docs/PROGRESSO.md`, `docs/usuario/sequencia.md`.

## Auditoria

- **1º ciclo: REPROVADA.** Os pontos levantados e o que foi feito em cada um:
  1. S14-A4 reprovado sem ADR: o item 13 do ADR 0027 tem agora o resultado, as causas separadas e uma proposta de critério.
  2. Números do S14-A4 errados: recontados pela regra do xtask, no item 8 do ADR, neste relatório e no guia.
  3. O aviso do item 2 não estava na prévia: feito em 698ae1d.
  4. O esclarecimento do S14-A1 afrouxava a regra: a conta usa a legenda do motor nativo, com o controle da captura vazia (c15c518, 2a90d42).
  5. Esclarecimentos gravados depois das rodadas: registrado no topo deste relatório. No 2º ciclo, cada esclarecimento tem commit antes da rodada.
  6. O S14-A2-camadas não via camadas que falham: corrigido em 45e61d9.
  7. Sem testes dos pontos de chamada: `clipStage.test.ts` tem 4 testes, e os 4 reprovam com as mutações (`logs/s14-stage-mutation.log`).
  8. `PROGRESSO.md` desatualizado: atualizado.
  9. `__stageDump` e o nome da variável da sonda: anotado nas pendências e no item 10 do ADR.
- **2º ciclo: REPROVADA**, só pelo S14-A4. A auditoria confirmou as contagens e a ordem dos esclarecimentos (`logs/audit14c2-accept.log`, `logs/audit14c2-verify.log`). Os pontos levantados e o que foi feito:
  1. A proposta não se sustentava: o quadro do pulo não tinha sido medido, o item 6 contradizia o item 13, as faltas da voz e as "outras" da música não tinham causa, e a medida da música dependia do próprio código. Agora o quadro do pulo foi medido pelo `presentationTime` e pelo `presentedFrames`; o item 6 foi conciliado; as duas causas estão nomeadas; e a frase "mais estrita" foi corrigida (ADR 0027, item 13, esclarecimento do 3º ciclo, d2c378a).
  2. Erro engolido ao criar o `AudioContext` e ao retomar a saída: agora vai para o log e para o usuário, com 2 testes.
  3. A contagem "22 métricas: 21 aprovadas" estava errada: são 20, com 19 aprovadas.
  4. O `ANDAMENTO.md` exagerava o resultado do S14-A4: corrigido com os números.
  5. "Só 2 das 7" estava errado: eram 3 das 8.
  6. A lista de arquivos não tinha o `ANDAMENTO.md`: corrigida.
  7. Higiene de processo: o commit 84904b8 levou métricas parciais, e as rodadas w1 a w3 rodaram sobre código não commitado. Isso fica registrado aqui, e a rodada d1 do 3º ciclo é só diagnóstico.
- **3º ciclo: REPROVADA.** A medição real e as causas do ADR 0028 se sustentaram, recontadas pelo auditor. Os outros critérios e C1 a C5 passaram, e o `verify` dele saiu com exit 0. Os pontos:
  1. O critério da primeira versão do ADR 0028 (≥ 99 % de todas as amostras) deixava passar um clipe inteiro fora de sincronia, e o limite de 99 % não tinha justificativa própria. Ele foi trocado pela guarda por clipe e por som, com controle por clipe (8863aef e este commit).
  2. "4 das 8" no ADR 0027: são 3 das 8, porque o `jump_bound` somava voz e música. O código foi alinhado, e o ADR 0028 registra que a proposta pré-registrada reprovou nas c3f1 a c3f5.
  3. A coluna dos clipes abaixo de 95 % contava só a música. Ela foi recontada pela voz ou pela música.
  4. a 7. A contagem de arquivos, a pendência, a última verificação em `PROGRESSO.md`, o próximo passo em `ANDAMENTO.md` e a frase dos "48 dos 51" foram corrigidos.
- **Fechamento:** pela regra dos 3 ciclos do `CLAUDE.md`, a sprint fecha como CONCLUÍDA COM RESSALVAS, com o ADR 0028. As correções feitas depois do 3º veredito não foram auditadas, e a auditoria da Sprint 15 deve conferi-las.
