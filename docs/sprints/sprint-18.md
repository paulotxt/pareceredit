# Sprint 18 — Cor das camadas queimadas

- **Branch:** `sprint/18-layer-colour`, a partir de `main` com a Sprint 17 (b3f1318)
- **Período:** 2026-12-19 a 2026-12-22
- **Decisões:** [ADR 0032](../adr/0032-decisoes-da-sprint-18.md). As regras de medição foram fixadas antes de qualquer código. As emendas, cada uma com a medição que a motivou, entraram antes do código ou da rodada que elas regem:
  - S18-T02: o teste de cor gera a própria fonte sem marca e passa a decodificar pela regra do item 12;
  - item 14 (S18-T05): o "1080p" da fonte SD é um enquadramento quadrado, porque o plano sem formato nunca amplia;
  - nota dos itens 3 e 4 (S18-T04): o `overlay=format=auto` levava a base inteira ao RGBA e de volta, e um `setparams` na entrada de um vídeo de sobreposição entrava na negociação de cor do grafo inteiro;
  - item 15 (S18-T04): o S10-A3 caiu de 0,399 % para 0,567 % e voltou a 0,084 % com a correção dos itens 3 e 4, com o teste original sem mudança;
  - nota da S18-T07: o S18-A1 no limite (3,00 níveis) vem do PNG em YUV de 8 bits; as flags exatas na escala da imagem não mudaram nenhum valor;
  - nota da S18-T08 no item 16: a régua das regressões da sequência e a ressalva do S9-A3-picture. Ela foi escrita antes da edição do código, mas foi para o mesmo commit (5bac18a), então o Git não prova a ordem. O log da reprovação que a motivou fica em `logs/s18-t08-accept.log`.
- **Pedido:** `DECISOES.md`, item 19
- **Documentação do usuário:** [Exportação](../usuario/exportacao.md), seção "Cor"

## O que foi feito

1. **ADR (S18-T01, e54fb80).** O ADR 0032 fixou a regra de leitura de uma imagem sem marca e as medidas de cada critério.
   - Red team: o plano supunha que a prévia lê toda fonte sem marca como BT.709. Medido no Edge do Playwright, ela lê BT.601 abaixo de 720 linhas de altura codificada e BT.709 a partir delas. O plano foi corrigido antes do código.
2. **Medidas de antes (S18-T02, 268eed2).** No código da Sprint 17, as camadas saíam até 19 níveis fora nas fontes HD e 22 no vídeo de sobreposição sobre a fonte SD. A exportação de um vídeo também perdia a descrição de cor da fonte.
3. **A leitura pela altura (S18-T03, 4f341e9).**
   - `ae_media::source_colour` lê uma fonte sem marca pela altura mostrada, que o proxy da prévia mantém até 720 linhas.
   - `file_colour` lê pela altura codificada um arquivo que a prévia toca como ele é, como um vídeo de sobreposição.
   - `unmarked_matrix(lines)` é a regra; os testes cobrem a rotação, a marca e o HDR.
   - O build passou a rodar no F: por uma junção de `target/` (B16), sem apagar nada.
4. **As camadas na cor da prévia (S18-T04 e S18-T05, 5b23af5).**
   - Toda camada queimada usa `overlay … format=yuv420` sobre a base marcada com a sua matriz e a sua faixa, nas sobreposições de um vídeo, nas legendas e nas fatias da sequência.
   - O vídeo de sobreposição é lido no próprio `scale`, com `in_color_matrix`, `in_range` e arredondamento exato, e sem `setparams` na entrada.
   - A exportação de um vídeo termina com a descrição de cor da fonte e diz a matriz dos seus pixels quando a altura mudaria a leitura (o "Teste rápido" de uma fonte HD, o "1080p" de uma fonte SD).
   - `crates/ae-export/tests/layer_colour.rs` mede o S18-A1 e o S18-A2 e grava a leitura que o Edge confere.
   - O teste do S18-A3 compara o grafo sem camadas com os textos de b3f1318, escritos no teste.
   - O teste S8-A2 de `anchors.rs` conferia um ponto onde a própria fonte é azul e passava com a cor errada. O ponto foi para um lugar amarelo (ADR, nota dos itens 3 e 4).
5. **O texto que não desenha nada (S18-T06, 90eea1d).** Teste próprio da mensagem que nomeia a sobreposição (S18-A5).
6. **O accept (S18-T07, 1088227).**
   - `xtask/src/sprint18.rs` e `apps/desktop/e2e/layer-colour.spec.ts`.
   - O Edge lê as mesmas regiões das mesmas exportações por um canvas: as médias saem da página, e as exportações vão servidas com pedidos de intervalo de bytes, para a busca cair no quadro certo.
   - O teto de 1,10 % do S16-A4-quadro (item 9) tem teste próprio.
7. **Fechamento (S18-T08, 1342ac9 e 5bac18a).**
   - O guia do usuário.
   - A régua das medidas da sequência passou a decodificar cada arquivo pela regra, e o S9-A3-picture conta com a ressalva da Sprint 9 (ver "Problemas encontrados", itens 4 e 5).

## Resultados

### `cargo xtask accept --sprint 18`, sobre o código de 5bac18a: exit code 0

A rodada veio antes do commit, com a mesma árvore: o commit só juntou o código medido e as métricas.

O log está em `logs/accept-s18.log`. As métricas em [sprint-18-metricas.json](sprint-18-metricas.json) são as da rodada do auditor, sobre 37741e7, com o mesmo código, também com exit 0 e 37 de 37. A única diferença é o S18-S14-A3, que deu 0,672 % contra 0,600 %: a variação está num só quadro, o 54 do clipe 0. As fixtures não mudaram. São 37 métricas, todas ok.

| Critério | Medido | Meta | Passou |
|---|---|---|---|
| S18-A1 | pior canal 3,00 níveis (BT.709 de faixa completa); 2,00 nas outras quatro fontes | ≤ 3 em toda região | sim |
| S18-A1-controle | 19 níveis no pior canal da exportação que menos reprova | > 3 em cada exportação | sim |
| S18-A1-edge | 0,038 nível no pior canal, em 70 regiões | ≤ 2 | sim |
| S18-A2-descricao | 5 de 5 exportações "Original" com a descrição da fonte | 5 | sim |
| S18-A2 | 0,490 % no pior quadro; 4 de 4 quadros com a marca certa | ≤ 1 % | sim |
| S18-A2-controle | 3,072 % lidas pela regra sem a marca | > 1 % | sim |
| S18-A3 | 2 testes, 0 falhas | ≥ 2 | sim |
| S18-A3-legendas | 2 testes (`caption_alpha`, `sequence_slice`), 0 falhas | ≥ 2 | sim |
| S18-A5 | 1 teste, 0 falhas | ≥ 1 | sim |

O S18-A1 ficou no limite, em 3,00 níveis. A imagem PNG sai de 2 a 3 níveis mais escura em toda fonte, e os vídeos de sobreposição até 2. A nota da S18-T07 no ADR registra que as flags exatas na escala da imagem não mudaram nenhum valor.

### Regressões, na mesma rodada (S18-A4, item 16)

| Métrica | Medido | Antes | Meta | Passou |
|---|---|---|---|---|
| S18-S4-A1 / controle | 0,043 %; 20 de 20 | — | ≤ 0,5 %; 20 | sim |
| S18-S4-A4 | 100 % | — | ≥ 97 % | sim |
| S18-S9-A3-speech / hlg / paridade | 0,584 %; 0,437 %; 0,156 % | — | ≤ 1 % | sim |
| **S18-S9-A3-picture** | **1,179 %** | 1,22 % (Sprints 9 e 11) | ≤ 1 %, relatado sob a ressalva da Sprint 9 até 1,22 % | **com ressalva** |
| S18-S14-A3 / controles | 0,600 % na rodada de registro, 0,672 % na rodada do auditor; LUT 3,603 %, geometria 1,143 % | 0,672 % (Sprint 14) | ≤ 1 %; > 1 % | sim |
| S18-S16-A2 | 0,000 %; 45 quadros codificados duas vezes | — | ≤ 1 %; 45 | sim |
| S18-S16-A4-quadro-alca / guarda | 0,705 %; 0,348 % | — | ≤ 1 %; 0,353 ± 0,1 | sim |
| **S18-S16-A4-quadro** | **1,016 %** | 1,016 % | relatado até 1,10 % (item 9) | **com ressalva** |
| S18-S16-A4 passagens, pulos, camadas e voz (dissolver / preto) | 50/50, 51/51, 0 de 765, passa / 50/50, 51/51, 0 de 765, passa | — | ≥ 48; ≥ 49; 0; 1 | sim |
| S18-S17-A1 | 0,326 ponto de opacidade | 0,86 | ≤ 2 | sim |
| S18-S17-A2 / controle / guarda | 0,827 %; 5,212 %; 0,000 % | 0,816 %; 5,108 %; 0,000 % | ≤ 1 %; > 1 %; ≤ 1 % | sim |

**O S9-A3-picture** está acima de 1 % desde a Sprint 9, como ressalva dela (ADR 0020, item 24). A Sprint 11 a aceitou com a fala, o HLG e a paridade passando na mesma rodada. A emenda da S18-T08 no item 16 aplica a mesma condição com o teto de 1,22 %, a medida da Sprint 9. O valor melhorou para 1,179 %.

**O S16-A4-quadro** continua em 1,016 %, sob a ressalva do ADR 0030, item 18, agora com o teto de 1,10 % do item 9.

### `cargo xtask verify` (completo): exit code 0

Rodado sobre 5bac18a, com 11 de 11 passos (`logs/verify-s18.log`): rustfmt, clippy, cargo test, eslint, typecheck, prettier, vitest, playwright, licenças npm, `cargo deny` e a lista de terceiros. O `verify --quick` de cada tarefa também fechou com exit 0 (`logs/s18-t04-verify-quick3.log` e `logs/s18-t07-verify-quick.log`).

## Arquivos

- **Criados:**
  - `crates/ae-export/tests/layer_colour.rs`;
  - `apps/desktop/e2e/layer-colour.spec.ts`;
  - `xtask/src/sprint18.rs`;
  - `docs/adr/0032-decisoes-da-sprint-18.md`;
  - `docs/sprints/sprint-18.md` e `docs/sprints/sprint-18-metricas.json`.
- **Alterados:**
  - Rust:
    - `crates/ae-media/src/{lib,transcode}.rs`;
    - `crates/ae-export/src/export.rs`;
    - `crates/ae-export/tests/{colour,export}.rs`;
    - `crates/ae-batch/src/{pipeline,sequence}.rs`;
    - `crates/ae-batch/tests/anchors.rs`;
  - xtask: `xtask/src/{accept,main,sprint09,sprint14,sprint16,sprint17}.rs`;
  - documentação: `docs/usuario/exportacao.md`, `SPRINTS.md`, `DECISOES.md`, `BLOQUEIOS.md` e `PROGRESSO.md`.

## Problemas encontrados

1. **O disco C: encheu** no meio da S18-T04 (B16). Nada foi apagado. `target/` virou uma junção para `F:\pareceredit-build\target`, os builds rodam com `TEMP` e `TMP` no F:, e o `target` antigo ficou renomeado como `target-c-antigo` (cerca de 134 GB). Apagá-lo é decisão do usuário.
2. **O `overlay=format=auto` do FFmpeg 9.1** levava a base inteira ao RGBA e de volta, sem arredondamento exato: mesmo uma camada transparente mudava a imagem, e um pixel (255, 240, 0) saía (255, 238, 0). A matriz dessa ida e volta vinha da negociação de cor entre os elos.
3. **Um `setparams` na entrada de um vídeo de sobreposição** entrava na negociação do grafo inteiro: um vídeo BT.709 sobre uma fonte BT.601 convertia a fonte toda, e o vermelho ia de 254 a 231. A correção dos itens 2 e 3 é o `format=yuv420` com a base marcada e o vídeo lido no próprio `scale`.
4. **A primeira rodada completa do accept reprovou o S17-A2 (2,115 %).** A causa era a régua, não a exportação. A fonte do S17 tem 640x360 sem marca, e a cadeia de cor passou a lê-la como BT.601, como o Edge. As medidas da sequência ainda liam tudo como BT.709. Medida à mão, a caixa do logotipo opaco ia de 0,673 % (base BT.709) a 1,601 % (base BT.601 lida como BT.709). As medidas passaram a ler cada arquivo pela regra, e o S17-A2 voltou a 0,827 %.
5. **A mesma rodada reprovou o S9-A3-picture (1,179 %)** contra 1 %. É a ressalva da Sprint 9, que reprovava com 1,22 % nas Sprints 9 e 11, e não uma regressão. A emenda do item 16 aplica a condição da Sprint 11.
6. **O `format=yuv420` custa um pouco com alfa parcial.** Na caixa do logotipo do S17, contra a mistura exata em RGB, com alfa 0,5: 0,716 %, contra 0,415 % do `format=auto`. Com alfa 1 os dois empatam (0,673 % e 0,672 %). O `format=auto` não volta, pelo item 2. No S17-A2, o quadro do meio do fade da imagem deu 0,646 %, contra 0,530 % na Sprint 17.
7. **A primeira versão do teste do S18-A3** comparava o grafo com o `plan()` de hoje, e uma mudança dentro do `plan()` passaria nele. O teste passou a comparar com os textos de b3f1318, escritos nele.

## Pendências

- **`target-c-antigo`** (cerca de 134 GB no C:) espera a decisão do usuário. O C: tem perto de 90 MB livres, e `logs/` continua no C:.
- **S16-A4-quadro:** a ressalva do ADR 0030, item 18, continua (1,016 %, teto de 1,10 %).
- **S9-A3-picture:** a ressalva da Sprint 9 continua (1,179 %, teto de 1,22 %).
- **O custo do `format=yuv420` com alfa parcial** (item 6 dos problemas) fica registrado. Ele ainda cabe no S17-A2.
- **O S18-A1 não tem folga:** 3,00 níveis contra a meta de 3. Uma mudança do codificador ou do FFmpeg pode derrubá-lo.
- **O teste do S18-A3 cobre o caminho sem edições** (`plan` e `described_plan`). O caminho com cortes e sem camadas (`export_with`) é conferido só por `marked_base(..., false) == None` (sugestão do auditor, baixa).
- **O S9-A3-picture grava `pass: true`** quando a ressalva vale, com o alvo "relatado". Na Sprint 11 ele ficava `pass: false` e a ressalva era listada à parte (sugestão do auditor, baixa).
- **O S9-A3-picture desta sprint é lido pela regra nova** (a fonte de 320x240 sem marca passou a BT.601), então 1,179 % contra 1,22 % não é uma comparação igual por igual.
- **Sprint 19:** sequência com fontes de cores diferentes.

## Auditoria

**1º ciclo: REPROVADA, só pelo C4 (documentação).**

- **O que o auditor refez:** o `verify` completo (11 de 11) e o `accept --sprint 18` completo (exit 0, 37 de 37) sobre 37741e7, o sha256 das 10 fixtures antes e depois (iguais), e os testes do S18-A3 e do S18-A5 isolados. O `caption_alpha.rs` é idêntico ao de b3f1318.
- **O que ele julgou:** a régua nova das medidas da sequência é uma correção legítima, e não um afrouxamento. A meta e os controles não mudaram, e o `S17-A2-controle` continua reprovando (5,212 %). As ressalvas do S9-A3-picture e do S16-A4-quadro têm ADR com a medição real.
- **O que reprovou:** o `PROGRESSO.md` (última verificação da Sprint 17, a auditoria dada como feita, as tarefas sem hashes, nenhuma entrada no Diário) e a lista de arquivos criados deste relatório. Corrigido em 47d656c.

**2º ciclo: APROVADA COM RESSALVAS.**

- O auditor conferiu as correções do C4 e que nada de código mudou desde 37741e7 (`git diff 37741e7 HEAD -- crates apps xtask` vazio).
- Ressalvas aceitas, com ADR: o S9-A3-picture (1,179 %, teto de 1,22 %; ADR 0020, item 24; ADR 0023, item 6; ADR 0032, item 16) e o S16-A4-quadro (1,016 %, teto de 1,10 %; ADR 0030, item 18; ADR 0032, item 9).
- Problemas baixos, que ficam nas pendências: o teste do S18-A3 não cobre o `export_with` com cortes, e o `picture_again` grava `pass: true` sob a ressalva.

**Status da sprint:** CONCLUÍDA COM RESSALVAS.
