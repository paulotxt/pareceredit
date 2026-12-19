# Sprint 15 — Faixas da sequência

- **Branch:** `sprint/15-sequence-tracks`, a partir de `main` com a Sprint 14
- **Período:** 2026-12-18 a 2026-12-19
- **Decisões:** [ADR 0029](../adr/0029-decisoes-da-sprint-15.md). As regras de medição foram fixadas antes de qualquer código, e os esclarecimentos dos itens 17 a 23 também, num commit próprio (9df7f6d). O resultado do A/B do item 11 foi acrescentado no fim do ADR, depois das rodadas.
- **Pedido:** `DECISOES.md`, item 16 (Sprints 14 e 15, a partir das pendências da Sprint 13)
- **Documentação do usuário:** [Sequência de vários vídeos](../usuario/sequencia.md), seções "A faixa de música na timeline" e "A música e as sobreposições de cada vídeo"

## O que foi feito

1. **ADR (S15-T01).** O ADR 0029 fixou as decisões e as regras de medição. Red team: a faixa nova talvez não coubesse na altura da timeline da sequência. Conferido no código: a fila de clipes ocupa o que sobra. Descartado.
2. **Exportação (S15-T02, b189b15).**
   - A música, o ducking e as sobreposições de cada vídeo entram na exportação da sequência presos ao clipe (`clip_edits`), como os efeitos.
   - `inputs()` passa a nomear esses arquivos, e por isso a exportação nunca grava por cima de um deles.
   - Um vídeo não analisado, com a sua música ducked, é tratado assim:
     - na prévia, a música toca no nível normal e o vídeo é citado no aviso;
     - na exportação, ela é recusada com o nome do vídeo (itens 8 e 18).
3. **Ajustes de região da sequência (S15-T03, adb1457).**
   - Cada ajuste é uma operação `Ducking` da sequência, com a chave `region`. Ele fica preso ao vídeo e ao instante da fonte (item 17).
   - A leitura e a escrita das configurações do ducking ignoram essa operação.
   - O `program` põe cada ajuste em todo clipe do vídeo que contém aquele instante.
   - Comando novo: `adjust_sequence_duck_region`. As regiões passam a vir no `SequenceTracksView`.
4. **Prévia (S15-T04, a5495de).**
   - A música de cada clipe toca numa segunda `BufferMusic`, que usa o mesmo `AudioContext` da primeira (`sharedOutput`, item 22).
   - As sobreposições são desenhadas por `StageOverlays` no retângulo da imagem encaixada de cada palco (item 19).
5. **Faixa de música na timeline da sequência (S15-T05, d87cbb8).**
   - Desenho dos trechos, das batidas, dos fades e das regiões.
   - Gestos: mover e aparar com ímã, as alças de fade, a profundidade de uma região, o menu "Desligar nesta região" / "Voltar ao padrão", apagar, desfazer e refazer.
   - Um arquivo de áudio solto do Windows vai para a faixa; um vídeo vai para a importação.
   - A faixa e a seção "Música da sequência" leem o mesmo estado (`sequenceTracks` no store).
   - O e2e do S15-A3 cobre cada gesto.
6. **A música volta no primeiro quadro fora (S15-T06, fac56fe): medida e revertida.**
   - A regra do item 11 foi medida em A/B pela regra do item 20.
   - As faltas fora do quadro do pulo subiram, e a música dentro de 1 quadro caiu.
   - A mudança saiu, e o tocador segue com a regra de antes.
   - O script de análise ficou: `scripts/s15-reancoragem.py`.
7. **Aceite (S15-T07, 46a1676).**
   - `ae-batch --test sequence_tracks`, a exportação real do S15-A2.
   - A faixa de música no `sequence-fps.spec.ts`, com os trechos contados na tela.
   - As faixas novas no `compat_metric` do S13-A5.
   - O `xtask/src/sprint15.rs`.
8. **Guia do usuário (58f5daf).**

A entrega 2 de `SPRINTS.md`, o aviso de um vídeo não analisado, já tinha sido feita na Sprint 14 (ADR 0029, linha 8). Ela tem teste em `SequenceMusic.test.tsx`.

## Resultados

### `cargo xtask accept --sprint 15`, sobre 46a1676: exit code 0

O accept começou no código de 46a1676. O commit 58f5daf, feito durante a rodada, só mudou o guia do usuário.

São 18 métricas, todas aprovadas (`logs/accept-s15-final.log`, [`sprint-15-metricas.json`](sprint-15-metricas.json)).

| Critério | Medido | Alvo |
|---|---|---|
| S15-A1 | 60,0 fps; 0 de 300 quadros acima de 25 ms; 95 % em até 16,8 ms; 50 trechos desenhados | ≥ 58 fps, ≤ 5 % acima de 25 ms, 50 trechos |
| S15-A1-controle | o teste reprovou com a música sem simulação | reprovar |
| S15-A2-começos | 6 de 6 no quadro exato (diferença 0) | 6 de 6, ± 1 quadro |
| S15-A2-controle-começos | reprovou com o esperado deslocado 3 quadros | reprovar |
| S15-A2-queda | 14,8 dB (sem fala −25,1 dB; pior de 49 janelas de fala −39,9 dB) | ≥ 10 dB |
| S15-A2-controle-queda | −0,02 dB com o ducking desligado | < 10 dB |
| S15-A2-cliques | −69,5 dB | ≤ −50 dB |
| S15-A2-controle-cliques | −33,1 dB (envelope em degraus) | > −50 dB |
| S15-A3 | 5 de 5 testes | 5 de 5 |
| S15-A4 | 7 de 7 verificações | 7 de 7 |

**Os começos do S15-A2, em quadros da sequência a 30 fps:**

| Vídeo | Música (esperado / medido) | Sobreposição (esperado / medido) |
|---|---|---|
| 1 | 30 / 30 | 45 / 45 |
| 2 | 150 / 150 | 120 / 120 |
| 3 | 225 / 225 | 270 / 270 |

**As verificações do S15-A4:** a CLI da v2.0.0, compilada da tag, contra projetos da versão nova.
1. Ela não tem o comando `sequence` (o controle).
2. Lê o projeto dela aberto na versão nova.
3. Lê os cortes editados pela versão nova.
4. Lê a música e a sobreposição de um vídeo escritas pela versão nova (13 operações, mesmo texto).
5. Recusa com mensagem o projeto com sequência. A sequência tem música com fades e um ajuste de região.
6. Volta a ler o projeto depois de "Desfazer a sequência", com as faixas do vídeo e sem as da sequência.
7. As fontes ficam intactas (SHA-256).

### Regressões (ADR 0029, item 16), na mesma rodada

| Medida | Resultado |
|---|---|
| Teto da máquina (página vazia) | 60,0 fps |
| S13-A4, a mesma rodada do S15-A1 | 60,0 fps |
| S13-A5, a mesma rodada do S15-A4 | 7 de 7 |
| Guarda da ressalva do ADR 0028 | passou: pior amostra 43,5 ms, pior mediana 19,8 ms, nenhum clipe reprovado |
| Controle da guarda | reprovou nos dois deslocamentos (100 e 40 ms) |
| S14-A4, só diagnóstico (não reprova a Sprint 15) | pior clipe 69,2 %. Música: 524 de 546 a até 1 quadro, pior 43 ms. Voz: 661 de 663, pior 35 ms. 18 clipes abaixo de 95 % na música |

- **A voz:** a rodada final da Sprint 14 teve 663 de 663, e esta teve 2 amostras a +34 ms, logo acima de 1 quadro. A guarda passa nessas 2.
- **A música:** fica na faixa das rodadas do ADR 0028, de 523 a 529.

### `cargo xtask verify` (completo): exit code 0

`logs/verify-s15-final.log`. Passos:
- rustfmt, clippy, cargo test;
- eslint, typecheck, prettier, vitest, playwright;
- npm licenses, cargo deny e a lista de terceiros.

### A/B da S15-T06 (ADR 0029, "Resultado do A/B")

| | Antes (3 rodadas) | Depois (2 rodadas válidas) |
|---|---|---|
| Música a até 1 quadro, de 546 | 530, 528, 525 | 514, 507 |
| Faltas no quadro do pulo | 16, 18, 20 | 28, 31 |
| Faltas fora do pulo | 0, 0, 1 | 4, 8 |
| Guarda do ADR 0028 | passou nas 3 | passou nas 2 |

- **A 3ª rodada depois** não mediu: a compilação do app falhou por um erro de tipo no `sequence-fps.spec.ts`, que estava sendo escrito ao mesmo tempo. Ela não mudaria a decisão: com 0 faltas nela, a média fora do pulo seria 4 por rodada, contra 0,33 antes.

## Arquivos

- **Criados:**
  - `crates/ae-batch/tests/sequence_tracks.rs`;
  - `apps/desktop/src/features/player/stageOverlays.ts`;
  - `apps/desktop/src/features/timeline/sequenceMusicLane.ts` e o seu teste;
  - `apps/desktop/e2e/sequence-music-lane.spec.ts`;
  - `xtask/src/sprint15.rs`;
  - `scripts/s15-reancoragem.py`;
  - `docs/adr/0029-decisoes-da-sprint-15.md`.
- **Alterados:**
  - Rust: `crates/ae-batch/src/{pipeline,sequence}.rs`, `crates/ae-tracks/src/ducking.rs`;
  - comandos do app: `apps/desktop/src-tauri/src/{lib,sequence,tracks}.rs`, `bindings.ts`;
  - prévia: `SequencePlayer.tsx`, `clipStage.ts`, `sequenceSounds.ts`, `bufferMusic.ts`;
  - timeline: `SequenceTimeline.tsx`, `Timeline.tsx`, `lanes.ts`;
  - faixas e estado: `SequenceMusic.tsx`, `TracksPanel.tsx`, `tracks/types.ts`, `store/app.ts`, `lib/backend.ts`;
  - textos: `pt-BR.json`;
  - e2e: `sequence-fps`, `sequence-stage`, `sequence-timeline`;
  - xtask: `xtask/src/{accept,main,sprint13,sprint14}.rs`;
  - documentação: `docs/usuario/sequencia.md`, `DECISOES.md`, `PROGRESSO.md`.

## Problemas encontrados

1. **S15-A2, a música do vídeo que fala.** Na 1ª rodada, ela foi achada 6 quadros cedo: um "s" da voz subia 25 dB acima da mediana no tom de 6 kHz. Correções:
   - o tom desse vídeo passou para 12 kHz, onde a voz fica abaixo de 18 dB acima da mediana;
   - o começo agora exige 3 blocos seguidos acima do limiar. O tom dura 1 s; uma consoante dura poucos blocos.
2. **S15-A2, os cliques.** O passa-altas aplicado no meio do tom tocava sozinho (−7,6 dB no teste e no controle). Agora ele é aplicado desde a 1ª amostra, onde o seno começa no zero, como no S8-A1.
3. **Testes que travavam outros testes.**
   - Os testes da seção "Música da sequência" falhavam porque o automock do Vitest executa o código de topo do `backend.ts`.
   - Os testes de fps falhavam porque as faixas eram carregadas sem sequência.
   - Correção: a assinatura do store só carrega as faixas quando a sequência tem clipes.
4. **Plural.** O nome acessível dizia "0 trecho". Ganhou a forma `music_zero`, "nenhum trecho".

## Pendências

- **ADR 0028, causa 3: continua aberta.** É a música lida a mais de 1 quadro logo depois de um pulo de corte.
  - A tentativa da S15-T06 piorou a medida e foi revertida.
  - A ressalva da Sprint 14 continua valendo enquanto a guarda passar, e ela passou nesta sprint.
- **Fora do escopo (`SPRINTS.md`):** as transições entre clipes e as sobreposições que atravessam clipes. As duas exigem uma segunda codificação.
- **O A/B da S15-T06** teve 2 rodadas válidas depois, e não as 3 que o item 20 pede. O script `logs/s15-ab.sh` copiou a sonda da rodada 2 por cima da 3, que não compilou: na próxima vez, ele deve parar quando o accept falha. A versão "depois" do código não foi commitada; ela está descrita no ADR 0029.

## Auditoria

**1º ciclo: APROVADA**, sem achado que bloqueie.
- **O que o auditor refez:**
  - `cargo test -p xtask`: 44 passaram;
  - o teste de exportação do S15-A2, com a mesma linha METRIC byte a byte;
  - o e2e da faixa: 5 passaram;
  - as 15 rodadas da guarda do ADR 0028 com Web Audio e o seu controle, que conferem com o ADR, como o ADR 0028 pedia.
- **Achados, nenhum bloqueante:**
  1. A persistência de 3 blocos ou quadros nos começos do S15-A2 não estava no item 13. Foi registrada como emenda no ADR 0029; a leitura literal dá os mesmos 6 começos.
  2. O A/B teve 2 rodadas válidas depois (veja "Pendências").
  3. O controle do S15-A1 reprova pelo aviso de erro, antes da contagem dos trechos. Registrado no ADR 0029 como melhoria.
  4. Textos: o status da sprint no `PROGRESSO.md`, a ordem dos ADRs no `DECISOES.md` e o commit da rodada do accept neste relatório. Os três foram corrigidos.
  5. O aviso "media error 4" no log das passagens já aparece nos logs da Sprint 14 e não afeta as métricas.
