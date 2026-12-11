# Sprint 8 — Música, ducking e timeline multipista (v2)

- **Período:** 2026-12-11
- **Branch:** `sprint/08-music-multitrack`
- **Resultado:** CONCLUÍDA. `accept --sprint 8` com exit code 0 (9 de 9 métricas, `logs/accept08e.log`) e `verify` completo com exit code 0 (11 de 11 passos, `logs/verify08b.log`), os dois sobre o commit final, 80a9566. Auditoria: APROVADA no 3º ciclo.

## O que foi feito

Pela ordem das tarefas de `docs/PROGRESSO.md`. As decisões estão no ADR 0019, escrito antes de medir, com as notas de implementação dos itens 16 e 17.

1. **Regras e modelo (S8-T01).**
   - A âncora `Anchor::Timeline`, que agora leva o `asset_id`, prende uma operação à timeline editada: o intervalo dela fica em tempo de saída.
   - Música e sobreposições guardam uma referência ao arquivo (caminho e impressão digital), não um asset do projeto.
   - As regras de medição do S8-A1, do S8-A2 e do S8-A3 foram fixadas antes da primeira medição (8f5da81).
2. **Música (S8-T02).**
   - O crate novo `ae-tracks` tem a operação `Music`: adicionar, aparar, volume de −40 a +6 dB, fades de até 10 s e o ducking por trecho.
   - O FFmpeg decodifica a música em fluxo, direto para o bus estéreo em FLAC dos efeitos. Nenhum caminho de arquivo vai para biblioteca C.
   - Toda borda ganha um fade mínimo de 10 ms, contra estalos (eea131e).
3. **Ducking (S8-T03).**
   - O envelope é derivado da VAD e dos cortes atuais, nunca guardado: regiões de fala em tempo de saída, rampas em cosseno levantado, profundidade de 15 dB (6 a 30), ataque de 250 ms e soltura de 500 ms.
   - Os ajustes gerais ficam numa operação; os ajustes por região ficam presos ao ponto da fala na fonte, e sobrevivem a novos cortes.
   - O S8-A1 é medido sobre fala real nas três fixtures, com e sem cortes (f215c21).
4. **Batida (S8-T04, opcional).**
   - DSP próprio, sem modelo nem biblioteca nova: fluxo de energia em 4 bandas a 11 025 Hz, andamento por autocorrelação entre 60 e 180 BPM, fase pela soma do fluxo nas batidas.
   - A grade é achada ao adicionar a música e guardada com ela. A faixa mostra as batidas, o painel o andamento, e sobreposições e efeitos param na batida ao arrastar (`Alt` solta) (7ea5c38).
5. **Exportação e lote (S8-T05).**
   - A música e o ducking entram no passo 6 da ordem fixa, entre a modelagem da voz e o acabamento, e as duas medições de loudness os incluem.
   - A exportação recusa gravar por cima de uma música ou sobreposição. O lote e a CLI exportam o que o projeto tem e param com o nome de um arquivo ausente (b501607).
6. **Sobreposições (S8-T06).**
   - A operação `Overlay` (B-roll e logo) tem posição, largura, opacidade, camada de 0 a 3 e aparo.
   - No grafo, elas entram no passo 3, sobre a imagem e sob as legendas, no tempo de saída (09d5439).
7. **Timeline multipista e comandos do app (S8-T07, S8-T08).**
   - Seis faixas: vídeo, sobreposições (uma por camada), música com o envelope do ducking, efeitos e legendas. Só o trecho visível é desenhado, achado por bisseção em cada faixa.
   - Em todas as faixas: mover, aparar e excluir, com um comando no fim de cada gesto. Delete num bloco de legenda o esconde (flag `hidden`), sem perder o bloco.
   - 13 comandos no app (`tracks.rs`), com códigos de erro próprios (arquivo ausente, só na nuvem, mídia inválida, sobreposição, valor inválido), e a aba **Faixas**.
   - A prévia toca a música pela Web Audio com os ganhos da exportação e põe as sobreposições sobre o player, no relógio dos quadros (cc1bd73).
8. **Aceite, documentação e relatório (S8-T09).**
   - `xtask/src/sprint08.rs` faz as medições.
   - Página nova `docs/usuario/faixas.md`, com o sumário e os atalhos atualizados.
   - ADR 0019 aceito.

## Resultados

`cargo xtask accept --sprint 8`, rodada sobre o commit final, 80a9566, depois das correções do 3º ciclo de auditoria (log em `logs/accept08e.log`, métricas em `docs/sprints/sprint-08-metricas.json`):

| Critério | Medição | Alvo | Resultado |
|---|---|---|---|
| S8-A1 | menor queda 14,6 dB, em `fala-base.mp4` com cortes; 6 medições (3 fixtures, com e sem cortes), 15 regiões | ≥ 10 dB | ok |
| S8-A1 (cliques) | pior −69,5 dB acima de 2 kHz, em `fala-ruido-snr10.mp4` sem cortes; o controle em degraus fica em −11,4 dB ou mais | ≤ −50 dB | ok |
| S8-A2 | 1 teste, 0 falhas (modelo e exportação real do mesmo projeto) | ≥ 1 | ok |
| S8 (ordem de renderização) | 1 teste, 0 falhas | ≥ 1 | ok |
| S8 (música e sobreposições no projeto) | 8 testes, 0 falhas | ≥ 8 | ok |
| S8 (música no lote) | 4 testes, 0 falhas | ≥ 4 | ok |
| S8 (batida) | 4 testes, 0 falhas: 120 BPM com erro máximo de 0,9 ms por batida, 96 BPM com 5,4 ms, 120 BPM sob ruído tão alto quanto os cliques; nenhuma batida em 60 ruídos de 30 s e 50 ruídos de 4,5 a 12 s, de seed fixa | ≥ 4 | ok |
| S8 (gestos nas faixas) | 7 testes Playwright, 0 falhas | ≥ 7 | ok |
| S8-A3 | 60,0 fps; 300 quadros, 95% em até 16,8 ms, pior 16,9 ms, nenhum acima de 25 ms | ≥ 58 fps, ≤ 5% acima de 25 ms | ok |

As fixtures não mudaram (hash BLAKE3 antes e depois). O S8-A1 roda com `AE_REQUIRE_FIXTURES=1`, e os testes de exportação com `AE_REQUIRE_H264=1`: sem a fixture ou sem encoder, eles falham, em vez de passar vazios.

A primeira rodada do `accept` (`logs/accept08.log`) reprovou S8-A2 e as duas métricas de música. Nenhum teste falhou: os mínimos tinham sido contados com `grep -c '#[test]'`, que também pegava a linha de comentário sobre a isenção do clippy em cada arquivo de teste. Os mínimos passaram a ser o número real de funções de teste (1, 8 e 4), e a segunda rodada passou.

`cargo xtask verify` completo sobre o commit final, 80a9566 (log em `logs/verify08b.log`; a rodada anterior, `logs/verify08.log`, era de antes das correções da auditoria): rustfmt, clippy, cargo test, eslint, typecheck, prettier, Vitest, Playwright, licenças npm, cargo deny e lista de terceiros, todos ok. O log do `verify` não traz as contagens do frontend; a última rodada isolada do Vitest deu 194 testes em 35 arquivos.

## Critérios de aceite

- **S8-A1 [M]:** pela regra do ADR 0019, item 19. Um seno constante fica sob toda a edição de cada fixture de fala, com e sem os cortes do Equilibrado. O bus passa pelo caminho da exportação (FLAC) e é lido de volta pelo FFmpeg. A janela de 50 ms mais alta da música durante a fala fica a pelo menos 10 dB da mediana das janelas com a música de volta. Depois de um passa-altas de 2 kHz, o que sobra fica a no máximo −50 dB do pico do seno. O mesmo bus com envelope em degraus e sem fades passa de −50 dB, o que prova que a medida enxerga um clique.
- **S8-A2:** `ae-batch --test anchors`. No modelo: um B-roll em 10 s e uma legenda em 12,1 s; depois de um corte de 2 a 5 s, o B-roll continua em 10 s e a legenda vai para 9,1 s. Numa exportação real: o azul do B-roll está em 10,5 s e em 10,9 s, e não em 9,5 s.
- **S8-A3 [M]:** `e2e/timeline-tracks-fps.spec.ts`, pela regra do S2-A7: pelo menos 58 quadros por segundo e no máximo 5% dos quadros acima de 25 ms, em 300 quadros com zoom e rolagem a cada quadro. O projeto simulado tem 2 h e as seis faixas cheias.

## Problemas encontrados

- **Sobreposição em vídeo vertical (09d5439).** O teste procurava o B-roll no canto, mas a saída é vertical, e um B-roll 16:9 vira uma faixa no meio. A conferência passou a olhar a faixa, a meia altura.
- **Tipos dos floats nos bindings (cc1bd73).** O specta tipa `f32` e `f64` como `number | null`. A conversão `tracksFrom()` troca um null pelo valor neutro num ponto só.
- **Tempo da timeline (cc1bd73).** A timeline já estava no tempo da fonte, como o player e os cortes. Em vez de mudá-la, os itens em tempo de saída são desenhados pelo mapa dos cortes, e os arrastes calculam em tempo de saída (ADR 0019, nota do item 16).
- **Batida em ruído (2º ciclo de auditoria).** O detector às vezes achava uma grade em ruído rosa puro, e o teste, sem seed, falhava em cerca de 1 rodada em 4. Limiares medidos numa sonda (ADR 0019, nota do item 17) e teste com 60 ruídos de seed fixa.
- **Andamento dobrado na batida (7ea5c38).** Em 120 BPM, o período cai em 21,5 quadros, entre dois atrasos inteiros, e a autocorrelação escolhia 60 BPM. Suavizar o fluxo em 5 quadros antes da autocorrelação resolveu. Um tom contínuo também dava uma grade falsa, e uma força mínima nas batidas a recusa.

## Pendências

- **Alinhar cortes à batida:** não foi feito. Nenhum controle dele existe na interface (ADR 0019, nota do item 17).
- **Erro de oitava na batida:** uma música a 170 BPM pode sair com 85 BPM, pela preferência por andamentos perto de 120. A grade ainda cai nas batidas, uma sim, uma não (ADR 0019, nota do item 17).
- **Trocar o caminho (relink) de uma música ou sobreposição:** não foi feito (ADR 0019, item 3). Por enquanto, o usuário exclui o item e adiciona o arquivo de novo. O item ausente aparece com o caminho esperado.
- **Som do B-roll:** não entra na mixagem (ADR 0019, item 11). O B-roll cobre a imagem enquanto a fala do vídeo principal continua.
- **Bloqueios B5 e B6** (`docs/BLOQUEIOS.md`): continuam abertos e não dependem desta sprint.

## Arquivos criados e alterados

- **Novos:**
  - `crates/ae-tracks/`: `music`, `ducking`, `mix`, `overlay`, `reference`, `beats`, `common` e os testes `music`, `ducking`, `overlay`, `beats`;
  - `crates/ae-batch/tests/`: `music.rs`, `anchors.rs`;
  - `apps/desktop/src-tauri/src/tracks.rs`;
  - `apps/desktop/src/features/tracks/` (`TracksPanel`, `OverlayLayer`, `musicPreview`, `gain`, `timemap`, `types` e testes);
  - `apps/desktop/src/features/timeline/lanes.ts` e teste;
  - `apps/desktop/e2e/timeline-tracks.spec.ts` e `timeline-tracks-fps.spec.ts`;
  - `xtask/src/sprint08.rs`;
  - `docs/adr/0019-decisoes-da-sprint-8.md`;
  - `docs/usuario/faixas.md`.
- **Alterados:**
  - `ae-core`: a âncora `Timeline` passa a levar o `asset_id`;
  - `ae-store`: `read_edits` com música, ducking e sobreposições;
  - `ae-media`: leitura estéreo em fluxo (`StereoStream`) para a música, entrada de imagem no grafo (`PictureInput`);
  - `ae-effects`: bus com a música;
  - `ae-export`: sobreposições no passo 3, música no bus, trava contra gravar por cima;
  - `ae-batch`: música e sobreposições no lote;
  - `ae-captions`: flag `hidden` dos blocos;
  - app: `dto`, `commands`, `captions`, `effects` (deslocamento na visão), `lib`;
  - frontend: `Timeline`, `AppShell`, `Player`, store, `backend`, i18n, blocos de legenda; `features/effects/EffectsPanel.test.tsx` e `features/effects/preview.test.ts` (campo `offsetMs`);
  - mocks dos seis arquivos do e2e;
  - `ae-media`: `proxy.rs` e `transcode.rs` (o campo novo `picture_inputs: &[]` nas chamadas);
  - `xtask`: `accept.rs` e `main.rs` (registro da Sprint 8), `sprint07.rs` (`tests_metric` passou a `pub(crate)`), `sprint02.rs`, `sprint03.rs` e `sprint04.rs` (o campo novo `overlays: &[]` em `Edits` e um auxiliar de teste do S3); nenhum limite de aceite mudou;
  - `docs/DECISOES.md` (índice do ADR 0019);
  - testes de outros crates: `crates/ae-captions/tests/blocks.rs` (flag `hidden`), `crates/ae-export/tests/export.rs` (sobreposições), `crates/ae-effects/tests/export.rs` (campo novo de `Edits`);
  - `apps/desktop/src-tauri/Cargo.toml` (dependência `ae-tracks`), `apps/desktop/src/bindings.ts` (gerado) e `Cargo.lock`;
  - documentação do usuário.

## Auditoria

### Ciclo 1: REPROVADA, só por C4

S8-A1, S8-A2, S8-A3, as entregas e os invariantes passaram. O auditor rodou de novo os testes Rust da sprint e as duas specs do Playwright (`logs/auditoria-08.log`), e confirmou que os mínimos de testes do `xtask` foram corrigidos na contagem, não afrouxados.

Bloqueantes:

1. `docs/PROGRESSO.md` desatualizado: o cabeçalho ainda citava a Sprint 7, as tarefas não tinham hash, e havia contagens erradas.
2. Este relatório incompleto: faltavam as pendências do relink e do som do B-roll, e 11 arquivos alterados. A linha do S8-A3 trazia números de uma rodada anterior.

Não bloqueantes:

3. O ADR 0019, item 2, prometia um teste para todos os leitores de `range`, mas o teste cobre só cortes e ganhos.
4. O e2e de gestos não cobria Delete na música e no efeito, nem o aparo de sobreposição e efeito.
5. `common::json` trocava um erro de serialização por parâmetros nulos.
6. A prévia indisponível da sobreposição não tinha teste.

Correções: os dois arquivos; nota no ADR 0019, item 2; `common::json` devolve `TracksError::Unstorable`; um 7º teste no e2e de gestos (o mínimo do `xtask` passou a 7); `OverlayLayer.test.tsx`, com o aviso único por arquivo.

### Ciclo 2: REPROVADA, por um defeito da batida

As seis correções do ciclo 1 foram confirmadas, e os números do relatório batiam com o JSON. O auditor rodou o `cargo test -p ae-tracks` 28 vezes sobre 5b92a6f: `noise_alone_has_no_beat` falhou 7 vezes. O ruído rosa, gerado sem seed, ganhava uma grade de 58,9 a 137,5 BPM. O defeito vinha de 7ea5c38, e o ciclo 1 não o pegou.

Achados menores: o Vitest citado como 192 (são 194), o controle do S8-A1 descrito por lados diferentes da faixa no PROGRESSO e aqui, e 6 arquivos alterados fora da lista.

Correção: limiares medidos numa sonda e teste com 60 ruídos de seed fixa, mais um caso de cliques sob ruído alto (ADR 0019, nota do item 17); o mínimo da métrica de batida passou a 3. Os achados menores foram corrigidos. `verify --quick` exit 0 (`logs/vq46.log`), `accept --sprint 8` 9 de 9, exit 0 (`logs/accept08d.log`).

### Ciclo 3: APROVADA

O auditor rodou o teste da batida 8 vezes (8 de 8), conferiu que a sonda reproduz a medição linha a linha e que os limiares ficam entre o ruído e os cliques. Ele também gerou 14 faixas sintéticas parecidas com música: todas as que têm batida ganharam grade, com folga sobre os limiares.

Achados, nenhum bloqueante:

1. (médio) Ruído curto ainda ganhava grade: 7,5% dos ruídos de 4,5 s, nenhum a partir de 8 s. A calibração tinha usado só 30 s.
2. O teste usava as mesmas seeds da calibração; fora da amostra, em 30 s, a confiança chegou a 0,196 e o contraste a 2,44, ainda abaixo dos limiares.
3. Erro de oitava conhecido: 170 BPM sai como 85.
4. Risco de perder a grade em música real: avaliado e aceitável.
5. O relatório citava um `verify` completo anterior às correções.
6. Faltavam hashes no PROGRESSO e 2 arquivos na lista.

Correções antes do merge (80a9566): a batida só é julgada em 10 s ou mais, e um teste confere ruídos de 4,5 a 12 s com seeds 101 a 110; os comentários citam os máximos fora da amostra; o guia do usuário diz o que a detecção não promete; o erro de oitava entrou nas pendências; o `verify` completo e o `accept` rodaram de novo sobre o commit final; o PROGRESSO e a lista de arquivos foram completados.
