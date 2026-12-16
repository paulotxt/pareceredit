# Sprint 12 — Timeline de edição de um vídeo (tempo editado)

- **Período:** 2026-12-16
- **Branch:** `sprint/12-timeline-editor`, criado a partir de b1e721d (a correção da camada de legendas, ainda no PR #1)
- **Resultado:** CONCLUÍDA. O 3º ciclo de auditoria aprovou sobre 0e979c4, sem ressalvas. O 1º ciclo reprovou (S12-A2, C4 e C5); as correções estão em ddc3666. O 2º ciclo ficou PENDENTE DE MEDIÇÃO só pelo B14 (teto do ambiente a 56 fps). Com o ambiente livre, sobre 1bfc0e6 (o código de ddc3666 mais documentação), o `verify` completo passou 11 de 11 e o `accept --sprint 12` 5 de 5: S12-A3 a 59,6 fps com a página vazia a 60,0.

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
5. **Correções do 1º ciclo de auditoria (ddc3666).**
   - `features/timeline/splits.ts`: as divisões saem de `Timeline.tsx` com um histórico próprio. `Ctrl+Z`, `Ctrl+Shift+Z`, os botões da barra e a paleta pegam esse histórico primeiro, enquanto o projeto continua na revisão da divisão (ADR 0024, item 4). Outro projeto começa sem divisões. Testes em `splits.test.ts` e no `AppShell.test.tsx`.
   - Uma vista que mostrava o vídeo inteiro continua inteira quando uma edição ou um desfazer muda o comprimento (ADR 0024, item 1). Era a causa da falha isolada do teste do menu.
   - O menu mostra as teclas pelo i18n (`shortcuts.keys.*`), e o rótulo acessível da timeline conta os clipes no modo Editado.
   - O e2e do S12-A2 confere as emendas depois de cada edição e de cada desfazer, e ganhou um quinto caso: desfazer e refazer a divisão e a junção sem o backend, e um corte depois da divisão desfeito antes dela.
   - O controle do S12-A1 erra num único trecho mantido e precisa ser pego em todos os conjuntos elegíveis.

## Resultados

### Sobre 1bfc0e6, com o ambiente livre (rodada final)

`cargo xtask accept --sprint 12` com exit code 0 (`logs/accept-s12c.log`), gravado em `docs/sprints/sprint-12-metricas.json`. As fixtures ficaram intactas. O código é o de ddc3666; 1bfc0e6 só muda documentação.

| Métrica | Valor | Alvo | Resultado |
|---|---|---|---|
| S12-A1 | 12 testes, 0 falhas | ≥ 12, 0 falhas | passa |
| S12-A2 | 5 testes, 0 falhas | = 5, 0 falhas | passa |
| S12-teto-fps (página vazia, diagnóstico) | 60,001 fps | sem limite | medido |
| S12-A3 | 59,599 fps; 95% em até 16,8 ms, pior 49,9 ms, 1 de 298 quadros acima de 25 ms | ≥ 58 fps, até 5% acima de 25 ms | passa |
| S12-INV-dados | 0 entradas fora de `ParecerEdit` | = 0 | passa |

- `cargo xtask verify` completo: exit code 0, 11 de 11 passos (`logs/verify12c.log`), com as três medições de quadros do Playwright aprovadas.
- Antes da rodada, a página vazia sozinha deu 59,999 fps (`target/accept/teto-s12b.json`; o log `logs/e2e-teto-s12b.log` só traz o resultado do teste).

### Sobre ddc3666, com o teto do ambiente a 56 fps (B14)

`cargo xtask accept --sprint 12` com exit code 1 (`logs/accept-s12b.log`), só pelo S12-A3, com o teto do ambiente abaixo do critério. As fixtures ficaram intactas.

| Métrica | Valor | Alvo | Resultado |
|---|---|---|---|
| S12-A1 | 12 testes, 0 falhas | ≥ 12, 0 falhas | passa |
| S12-A2 | 5 testes, 0 falhas | = 5, 0 falhas | passa |
| S12-teto-fps (página vazia, diagnóstico) | 56,040 fps | sem limite | medido |
| S12-A3 | 55,827 fps | ≥ 58 fps, até 5% acima de 25 ms | não medido de forma válida: teto abaixo de 58 (B14) |
| S12-INV-dados | 0 entradas fora de `ParecerEdit` | = 0 | passa |

- `cargo xtask verify` completo (`logs/verify12b.log`): 10 de 11 passos; o Playwright passou 26 de 29, e os três que falharam são as medições de quadros (56,2, 56,0 e 56,2 fps).
- Repetição logo depois (`logs/e2e-fps-retry.log`): página vazia 56,3 fps, os três testes de quadros 56,8.
- Vitest completo: 44 arquivos, 239 testes, 0 falhas (`logs/vitest1205.log`). O e2e do S12-A2 passou 20 de 20 em quatro repetições (`logs/e2e-editor-c2.log`). `verify --quick` com exit code 0 (`logs/vq1205.log`).

### Sobre d9ef1de (antes do 1º ciclo)

Medições de `cargo xtask accept --sprint 12` (exit code 0, `logs/accept-s12.log`). As fixtures ficaram intactas (`fixtures_unchanged: true`).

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

- **S12-A1:** passa. A conversão rápida dá o mesmo resultado que `toOutput` e `toSource` em 200 pontos sorteados e em todas as bordas de corte, em 500 projetos aleatórios de 0 a 200 cortes e de 1 s a 3 h. A ida e volta é exata em toda borda de clipe. O controle, com erro de 1 ms só no trecho mantido depois de um corte do meio, é apontado em todos os conjuntos elegíveis.
- **S12-A2:** passa, 5 de 5. Dividir e apagar o clipe da direita manda `cut_range` de 20 s (dentro de um pixel) a 30 s; `Delete` num clipe, pela tecla e pelo menu, manda o `cut_range` do clipe; aparar o fim do clipe A e o começo do clipe C manda `adjust_operation` com as bordas novas do corte certo; `Ctrl+Z` depois de cada um manda `undo`. Depois de cada edição e de cada desfazer, o teste confere a cor das emendas no lugar novo e a falta delas no lugar velho. A divisão e a junção se desfazem e se refazem sem mandar nada ao backend, e um corte feito depois da divisão é desfeito antes dela.
- **S12-A3 [M]:** passou sobre d9ef1de, 59,999 fps contra um teto de 59,996 fps da página vazia na mesma rodada. Sobre ddc3666, o teto ficou em 56,0–56,3 fps: pela regra (ADR 0024, item 20, e ADR 0023, item 7) é bloqueio de ambiente (B14), não falha nem critério novo. Com o ambiente livre, sobre 1bfc0e6: 59,599 fps, 1 de 298 quadros acima de 25 ms, com a página vazia a 60,001 na mesma rodada. Passa. As correções do ciclo 1 não mexem no desenho de cada quadro: o rótulo conta os clipes só quando os cortes ou as divisões mudam, e o `relayout` só roda numa edição.
- **C1:** passou sobre 062a5c5, 11 de 11 (`logs/verify12.log`). Sobre ddc3666, 10 de 11: só as medições de quadros falharam, com o teto abaixo do critério (B14). Sobre 1bfc0e6, com o ambiente livre, 11 de 11 (`logs/verify12c.log`).
- **C2:** a busca por `todo!()`, `unimplemented!()`, `TODO` e botões sem ação no código novo não acha nada; os botões novos (modo e ímã) e o menu têm ação.
- **C3:** as fixtures têm o mesmo hash antes e depois do `accept`.
- **C4:** este relatório, o `PROGRESSO.md` (sprint, tarefas e diário dos ciclos) e o `BLOQUEIOS.md` (B14) estão atualizados, com o diário dos três ciclos de auditoria.
- **C5:** os textos novos (nomes das faixas, menu e as teclas dele, botões, dicas, atalhos, nomes das ações de desfazer) passam pelo i18n; o teste da tabela de atalhos confere a tabela com os handlers e com `docs/usuario/atalhos.md`. As teclas do menu usam as mesmas chaves `shortcuts.keys.*` do diálogo de atalhos.

## Problemas encontrados

1. **Largura fracionária do canvas.** O rótulo do botão de modo ("Editado" e "Fonte") tem larguras diferentes. Na primeira rodada dos testes antigos, o canvas mudava de largura ao alternar e ficava com largura fracionária, o que deslocava os alvos em até 3 ms. A coluna dos botões passou a ter largura fixa.
2. **O ímã puxava a peça para onde ela estava.** As bordas originais da peça arrastada entravam nos pontos do ímã, e um efeito movido 50 px parava a 952 ms do ponteiro, numa borda próxima. A peça arrastada saiu dos próprios pontos (ADR 0024, item 13).
3. **Alternar o modo tirava a vista de "ver tudo".** A alternância mantinha o zoom do modo Editado (56 s na largura) no modo Fonte (60 s), e um teste antigo que contava com a vista inteira errava o alvo. Agora uma vista inteira continua inteira no outro modo (ADR 0024, item 1).
4. **Canvas mais estreito.** A coluna de nomes tira cerca de 130 px do canvas. Três alvos de testes antigos de faixas ficavam a frações de pixel de outro ponto do ímã ou do limite de 100 ms de uma peça: uma sobreposição a 230 ms e a 270 ms de duas batidas, e um efeito aparado 8 px que ficava abaixo de 100 ms. Os alvos ganharam folga, ou `Alt` onde o teste mede geometria e não o ímã, sem mudar o que verificam.
5. **Uma falha isolada do teste do menu.** Na primeira rodada, o teste do menu mandou o corte do clipe B em vez do A. A causa, achada no 1º ciclo de auditoria, era do produto: depois de apagar o clipe C e desfazer, a vista ficava aproximada no tamanho do vídeo curto. Quando o playhead, deixado em C, andava, a timeline o seguia e rolava, e o clique em "5 s" caía no clipe B. Agora uma vista inteira continua inteira quando o comprimento muda (ddc3666), e o teste confere as emendas antes de cada clique.
6. **A divisão sem desfazer (1º ciclo de auditoria).** A divisão não passava pela pilha de desfazer do projeto: `Ctrl+Z` logo depois dela desfazia a edição anterior, já gravada. Corrigido com o histórico próprio das divisões (ddc3666).
7. **Emenda escondida no teste.** Depois de apagar um clipe, o playhead fica sobre a emenda nova, e o contorno de um clipe escolhido cobre a emenda vizinha. O teste leva o playhead pelo ruler, que não escolhe nada, antes de conferir as cores.
8. **Teto do ambiente abaixo do critério (B14).** Sobre ddc3666, a página vazia deu 56,0–56,3 fps e as três medições de quadros 55,8–56,8. Sobre d9ef1de, meia hora antes (accept às 20:24Z contra 20:55Z), a página vazia deu 60,0. Com os programas fechados pelo usuário, a rodada sobre 1bfc0e6 deu 60,0 na página vazia e passou em tudo (B14 resolvido).

## Pendências

- As divisões não sobrevivem ao fechamento do projeto. Elas viram clipes de sequência gravados na Sprint 13 (ADR 0024, item 4).
- Aparar com dois cortes aceitos sobrepostos ajusta só um deles (ADR 0024, item 8). O caso fica para quando houver um comando que ajuste o trecho removido inteiro.
- Arrastar um clipe para reordenar fica para a Sprint 13, junto com a sequência.
- Recomendação do 2º ciclo de auditoria, sem efeito no critério: conferir por pixel a linha da divisão no e2e (hoje a divisão é vista pelo rótulo acessível, que vem do React, e não pela cena do canvas). Fica para a Sprint 13, que reescreve as divisões como clipes de sequência.

## Arquivos criados e alterados

Criados:

- `apps/desktop/src/features/timeline/editedTime.ts` e `editedTime.test.ts`: geometria do tempo editado e os testes do S12-A1.
- `apps/desktop/src/features/timeline/TimelineMenu.tsx`: menu do botão direito.
- `apps/desktop/src/features/timeline/splits.ts` e `splits.test.ts`: as divisões e o histórico delas.
- `apps/desktop/e2e/timeline-editor.spec.ts`: e2e do S12-A2.
- `docs/adr/0024-decisoes-da-sprint-12.md`.
- `xtask/src/sprint12.rs`: `accept --sprint 12`.
- `docs/sprints/sprint-12.md` e `docs/sprints/sprint-12-metricas.json`.

Alterados:

- `apps/desktop/src/features/timeline/Timeline.tsx`: o eixo, os dois modos, os clipes, a edição, a navegação, os nomes das faixas e os botões.
- `apps/desktop/src/i18n/locales/pt-BR.json`: textos da timeline, dos atalhos e das ações de desfazer da divisão.
- `apps/desktop/src/features/layout/AppShell.tsx` e `AppShell.test.tsx`: desfazer e refazer pegam primeiro o histórico das divisões.
- `apps/desktop/src/lib/shortcuts.ts` e `shortcuts.test.ts`: atalhos `split`, `magnet`, `scrub`, `wheel` e `menu`; o teste aceita teclas com e sem `Ctrl` na timeline.
- `apps/desktop/e2e/timeline-edit.spec.ts`, `timeline-tracks.spec.ts`, `timeline-fps.spec.ts`, `timeline-tracks-fps.spec.ts`: modo Fonte, `Ctrl` + roda e, no arquivo de quadros, o modo Editado.
- `docs/SPRINTS.md`, `docs/DECISOES.md`, `docs/PROGRESSO.md`, `docs/BLOQUEIOS.md` (B14).
- `docs/usuario/faixas.md` e `docs/usuario/atalhos.md`.
- `xtask/src/accept.rs` e `xtask/src/main.rs` (Sprint 12 registrada); `xtask/src/sprint02.rs`, `sprint09.rs` e `sprint11.rs` (relatório de quadros, Vitest e sonda de teto visíveis para a Sprint 12).

## Auditoria

### Ciclo 1 (sobre d9ef1de): REPROVADA

S12-A1 e S12-A3 passaram pela medição; S12-A2, C4 e C5 falharam. Os apontamentos e as correções (ddc3666) estão no diário do `PROGRESSO.md` e nos itens 5 a 7 de "Problemas encontrados":

1. a divisão não se desfazia;
2. o e2e conferia o desenho só no primeiro caso;
3. as teclas do menu estavam fora do i18n;
4. o `PROGRESSO.md` estava desatualizado;
5. o relatório não tratava a falha do menu e não citava "Juntar";
6. o controle do S12-A1 era fraco (recomendação).

### Ciclo 2 (sobre 1bfc0e6): PENDENTE DE MEDIÇÃO

As seis correções do 1º ciclo foram conferidas, e nenhuma regra do ADR 0024 afrouxou. S12-A1, S12-A2 (30 de 30 em seis repetições, rodadas pelo auditor), C2, C3 e C5 passaram. O auditor concluiu que as correções não mudam o custo por quadro: o modo Fonte e a página vazia caíram na mesma medida, e o laço de desenho não foi tocado. Faltavam só a medição com o ambiente livre (B14) e dois ajustes de documentação:

1. o `PROGRESSO.md` não registrava a rodada sobre ddc3666 nem o B14;
2. "uma hora antes" no B14 e no problema 8; pelos logs foi meia hora.

Os dois foram corrigidos, e a medição foi feita com o ambiente livre (ver "Resultados"). A recomendação sobre a linha da divisão está em "Pendências".

### Ciclo 3 (sobre 0e979c4): APROVADA

Sem ressalvas. O auditor conferiu:
- o `verify` completo sobre 1bfc0e6, 11 de 11, com as três medições de quadros aprovadas;
- o `accept`, 5 de 5, com o teto a 60,001 fps e o S12-A3 a 59,599 fps (1 de 298 quadros acima de 25 ms, contra o limite de 15);
- as fixtures intactas;
- que nada fora de `docs/` mudou desde ddc3666;
- o B14 resolvido e os ajustes de documentação.

Três imprecisões menores, que não bloqueavam, foram corrigidas no commit de fechamento:
- a fonte do teto medido antes da rodada;
- o C4, que citava só o ciclo 1;
- a frase do diário sobre "meia hora".
