# Sprint 12 — Timeline de edição de um vídeo (tempo editado)

- **Período:** 2026-12-16
- **Branch:** `sprint/12-timeline-editor`, criado a partir de b1e721d (a correção da camada de legendas, ainda no PR #1)
- **Resultado:** CONCLUÍDA, em auditoria. Os três critérios de aceite passam pela regra fixada antes de medir.

Ampliação do escopo pedida pelo usuário depois da v2.0.0 (`DECISOES.md`, item 15). Ele testou o app à mão e pediu uma timeline "mais próxima de uma timeline de edição, bem mais dinâmica e mais fácil de usar". Entre três caminhos, escolheu vários vídeos em sequência, e aprovou o plano em duas sprints: esta, com um vídeo no tempo editado, e a 13, com a sequência.

## O que foi feito

Pela ordem das tarefas de `docs/PROGRESSO.md`. As decisões e as regras de medição estão no ADR 0024, escrito antes de qualquer código (7b2ede6) e ajustado no commit da timeline (e0530e2) com o que a implementação mostrou.

1. **Escopo e regras (S12-T01, 7b2ede6).**
   - Sprints 12 e 13 em `docs/SPRINTS.md`, com os critérios.
   - Item 15 em `DECISOES.md` e linha do ADR 0024 no índice.
   - ADR 0024: dois modos de tempo, clipes, divisões, edição, navegação, interface e as regras do S12-A1, do S12-A2 e do S12-A3.
2. **Geometria do tempo editado (S12-T02, 7255d41).**
   - `features/timeline/editedTime.ts`: os trechos mantidos encostados como clipes, divididos nas divisões, com conversão fonte↔editado por busca binária (O(log n) por ponto) e uma varredura só para uma fila de colunas.
   - O corte vizinho de uma borda de clipe, o aparar dentro dos limites de 40 ms, o desenho ao vivo dos cortes depois de um aparar e o ponto mais próximo do ímã.
   - Os testes comparam com as funções de referência de `timemap.ts`, que já eram iguais ao `TimeMap` do Rust.
3. **Timeline no tempo editado (S12-T03 a S12-T07, e0530e2).**
   - Um eixo só (`Axis`) para desenho e entrada nos dois modos. No modo Editado, música, sobreposições, ducking e legendas ficam em tempo de saída sem conversão; miniaturas, forma de onda, efeitos e playhead leem a fonte pelo mapa rápido.
   - A forma de onda pede o trecho da fonte por trás dos pixels, com mais pares quando os cortes removem parte dele (no máximo 8192, o limite do comando).
   - Clipes: clique escolhe e percorre; `Delete` corta o trecho do clipe (`cut_range`) e o resto encosta; arrastar a borda ajusta o corte vizinho (`adjust_operation`) ou corta a ponta da mídia, com o desenho ao vivo até os cortes novos chegarem; `S` ou `Ctrl+B` dividem no playhead, só na sessão.
   - Navegação: a roda desloca, `Ctrl` + roda aproxima; o ruler e o playhead percorrem o vídeo com no máximo um pedido de posição por quadro; o ímã (`N`) puxa a borda para bordas de clipe, playhead, bordas de peças e batidas, nunca para a própria peça.
   - Interface: nomes das faixas numa coluna HTML, menu do botão direito (`TimelineMenu.tsx`, sem dependência nova), botões do modo e do ímã, atalhos novos na tabela, no guia e no diálogo, textos em pt-BR.
   - Testes: `e2e/timeline-editor.spec.ts` (S12-A2) e o modo Editado em `e2e/timeline-fps.spec.ts` (S12-A3). Os testes antigos da timeline passam a escolher o modo Fonte e a aproximar com `Ctrl` + roda.
4. **Aceite, documentação e relatório (S12-T08, 062a5c5 e o commit deste relatório).**
   - `cargo xtask accept --sprint 12` (`xtask/src/sprint12.rs`), reaproveitando o Vitest da Sprint 9, a sonda de teto da Sprint 11, o relatório de quadros da Sprint 2 e o INV-dados da Sprint 0.
   - Guia do usuário: seção nova em `docs/usuario/faixas.md` (modo Editado e modo Fonte, navegar) e linhas novas em `docs/usuario/atalhos.md`.

## Resultados

Medições de `cargo xtask accept --sprint 12` (exit code 0, `logs/accept-s12.log`), gravadas em `docs/sprints/sprint-12-metricas.json`. As fixtures ficaram intactas (`fixtures_unchanged: true`).

| Métrica | Valor | Alvo | Resultado |
|---|---|---|---|
| S12-A1 (Vitest de `editedTime.test.ts`) | 12 testes, 0 falhas | ≥ 12, 0 falhas | passa |
| S12-A2 (Playwright de `timeline-editor.spec.ts`) | 4 testes, 0 falhas | = 4, 0 falhas | passa |
| S12-teto-fps (página vazia, diagnóstico) | 59,996 fps | sem limite | medido |
| S12-A3 (timeline no modo Editado) | 59,999 fps; 95% em até 16,9 ms, pior 17,0 ms, 0 quadros acima de 25 ms | ≥ 58 fps, até 5% acima de 25 ms | passa |
| S12-INV-dados | 0 entradas fora de `ParecerEdit` (139 arquivos dentro, perfil do WebView2 incluído) | = 0 | passa |

Outras rodadas da sprint:

- Vitest completo: 43 arquivos, 236 testes, 0 falhas (`logs/vitest1204.log`).
- Playwright completo: 28 testes, 0 falhas (`logs/e2e-all1.log`). Na mesma rodada, o modo Fonte da timeline de 2 h (regra do S2-A7) mediu 60,0 fps, sem quadro acima de 25 ms.
- O teste do S12-A2 passou 16 de 16 em quatro repetições do arquivo (`logs/e2e-editor4.log`).
- `cargo xtask verify --quick`: exit code 0 antes de cada commit de tarefa (`logs/vq1201.log`, `logs/vq1202.log`, `logs/vq1203.log`).
- `cargo xtask verify` completo: exit code 0, 11 de 11 passos (rustfmt, clippy, cargo test, eslint, typecheck, prettier, vitest, playwright, licenças npm, cargo deny, lista de terceiros), sobre a árvore de 062a5c5 (`logs/verify12.log`).

## Critérios de aceite

- **S12-A1:** passa. A conversão rápida dá o mesmo resultado que `toOutput` e `toSource` em 200 pontos sorteados e em todas as bordas de corte, em 500 projetos aleatórios de 0 a 200 cortes e de 1 s a 3 h. A ida e volta é exata em toda borda de clipe. O controle com erro de 1 ms num único trecho é apontado pelo mesmo teste.
- **S12-A2:** passa. Dividir e apagar o clipe da direita manda `cut_range` de 20 s (dentro de um pixel) a 30 s; `Delete` num clipe manda o `cut_range` do clipe; aparar o fim do clipe A e o começo do clipe C manda `adjust_operation` com as bordas novas do corte certo; `Ctrl+Z` depois de cada um manda `undo`. O desenho depois do corte é conferido pela posição da emenda.
- **S12-A3 [M]:** passa, 59,999 fps contra um teto de 59,996 fps da página vazia na mesma rodada.
- **C1:** o `verify` completo passa, 11 de 11 (`logs/verify12.log`).
- **C2:** a busca por `todo!()`, `unimplemented!()`, `TODO` e botões sem ação no código novo não acha nada; os botões novos (modo e ímã) e o menu têm ação.
- **C3:** as fixtures têm o mesmo hash antes e depois do `accept`.
- **C4:** este relatório e o `PROGRESSO.md` estão atualizados.
- **C5:** os textos novos (nomes das faixas, menu, botões, dicas, atalhos) passam pelo i18n; o teste da tabela de atalhos confere a tabela com os handlers e com `docs/usuario/atalhos.md`.

## Problemas encontrados

1. **Largura fracionária do canvas.** O rótulo do botão de modo ("Editado" e "Fonte") tem larguras diferentes. Na primeira rodada dos testes antigos, o canvas mudava de largura ao alternar e ficava com largura fracionária, o que deslocava os alvos em até 3 ms. A coluna dos botões passou a ter largura fixa.
2. **O ímã puxava a peça para onde ela estava.** As bordas originais da peça arrastada entravam nos pontos do ímã, e um efeito movido 50 px parava a 952 ms do ponteiro, numa borda próxima. A peça arrastada saiu dos próprios pontos (ADR 0024, item 13).
3. **Alternar o modo tirava a vista de "ver tudo".** A alternância mantinha o zoom do modo Editado (56 s na largura) no modo Fonte (60 s), e um teste antigo que contava com a vista inteira errava o alvo. Agora uma vista inteira continua inteira no outro modo (ADR 0024, item 1).
4. **Canvas mais estreito.** A coluna de nomes tira cerca de 130 px do canvas. Três alvos de testes antigos de faixas ficavam a frações de pixel de outro ponto do ímã ou do limite de 100 ms de uma peça: uma sobreposição a 230 ms e a 270 ms de duas batidas, e um efeito aparado 8 px que ficava abaixo de 100 ms. Os alvos ganharam folga, ou `Alt` onde o teste mede geometria e não o ímã, sem mudar o que verificam.
5. **Uma falha isolada do teste do menu.** Na primeira rodada, o teste do menu mandou o corte do clipe B em vez do A. A depuração não reproduziu a falha: o teste passou 3 de 3 e depois 16 de 16 em quatro repetições do arquivo, e a escolha do clipe no menu foi conferida com registro no console. Fica anotado para observar nas próximas rodadas.

## Pendências

- As divisões não sobrevivem ao fechamento do projeto. Elas viram clipes de sequência gravados na Sprint 13 (ADR 0024, item 4).
- Aparar com dois cortes aceitos sobrepostos ajusta só um deles (ADR 0024, item 8). O caso fica para quando houver um comando que ajuste o trecho removido inteiro.
- Arrastar um clipe para reordenar fica para a Sprint 13, junto com a sequência.

## Arquivos criados e alterados

Criados:

- `apps/desktop/src/features/timeline/editedTime.ts` e `editedTime.test.ts`: geometria do tempo editado e os testes do S12-A1.
- `apps/desktop/src/features/timeline/TimelineMenu.tsx`: menu do botão direito.
- `apps/desktop/e2e/timeline-editor.spec.ts`: e2e do S12-A2.
- `docs/adr/0024-decisoes-da-sprint-12.md`.
- `xtask/src/sprint12.rs`: `accept --sprint 12`.
- `docs/sprints/sprint-12.md` e `docs/sprints/sprint-12-metricas.json`.

Alterados:

- `apps/desktop/src/features/timeline/Timeline.tsx`: o eixo, os dois modos, os clipes, a edição, a navegação, os nomes das faixas e os botões.
- `apps/desktop/src/i18n/locales/pt-BR.json`: textos da timeline e dos atalhos.
- `apps/desktop/src/lib/shortcuts.ts` e `shortcuts.test.ts`: atalhos `split`, `magnet`, `scrub`, `wheel` e `menu`; o teste aceita teclas com e sem `Ctrl` na timeline.
- `apps/desktop/e2e/timeline-edit.spec.ts`, `timeline-tracks.spec.ts`, `timeline-fps.spec.ts`, `timeline-tracks-fps.spec.ts`: modo Fonte, `Ctrl` + roda e, no arquivo de quadros, o modo Editado.
- `docs/SPRINTS.md`, `docs/DECISOES.md`, `docs/PROGRESSO.md`.
- `docs/usuario/faixas.md` e `docs/usuario/atalhos.md`.
- `xtask/src/accept.rs` e `xtask/src/main.rs` (Sprint 12 registrada); `xtask/src/sprint02.rs`, `sprint09.rs` e `sprint11.rs` (relatório de quadros, Vitest e sonda de teto visíveis para a Sprint 12).

## Auditoria

(preenchido depois do veredito do auditor)
