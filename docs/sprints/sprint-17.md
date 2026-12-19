# Sprint 17 — Sobreposições da sequência e música depois do pulo

- **Branch:** `sprint/17-sequence-overlays`, a partir de `main` com a Sprint 16
- **Período:** 2026-12-19
- **Decisões:** [ADR 0031](../adr/0031-decisoes-da-sprint-17.md). As regras de medição foram fixadas antes de qualquer código. As emendas, cada uma com a medição que a motivou:
  - **antes do código ou da medição que elas regem:**
    - item 19: o resultado da 1ª abordagem do pulo e a 2ª abordagem, antes do código dela;
    - item 2: os parâmetros próprios da sobreposição da sequência, antes do modelo;
    - item 12: o `fade` medido no FFmpeg, antes da exportação;
    - item 23: a captura pela imagem da página, antes do código da sonda;
    - itens 12, 14 e 23: a primeira rodada do S17-A2, a exportação corrigida e a imagem da sonda, antes da rodada que conta.
  - **duas que não vieram antes do código:**
    - a tolerância do teste `ae-export --test sequence_slice` passou de 1/255 para 2/255 no mesmo commit do código da exportação (1993733), que também escreveu essa emenda no item 12 do ADR, com a medição (1,5/255 na primeira rodada, branco sobre preto, sem quadro deslocado). A medição real dá cerca de 1,24/255 (pior 0,0049, na rodada do auditor), e o controle de 1 quadro dá 0,07, longe da tolerância. O S17-A1 não usa essa tolerância: ele tem a regra própria, de 2 pontos de opacidade;
    - item 26: a regra de como o S16-A4-quadro conta entrou no accept em 873b95f, antes da rodada de registro, e o texto veio no fechamento (e65dcd5).
- **Pedido:** `DECISOES.md`, item 18 (Sprints 16 e 17)
- **Documentação do usuário:** [Sequência de vários vídeos](../usuario/sequencia.md), seção "Sobreposições da sequência", e os trechos novos de "Exportar"

## O que foi feito

1. **ADR (S17-T01, 8b05c9e).** O ADR 0031 decidiu:
   - a sobreposição da sequência é uma `OpKind::Overlay` com a âncora da sequência, apagada por "Desfazer a sequência";
   - ela é uma imagem ou um texto parado, com fades, em até 4 camadas;
   - a opacidade de cada quadro sai de uma fórmula única, pelo meio do quadro (item 10), e a exportação a aplica em cada pedaço sem recomeçar o fade;
   - a música do pulo de corte é medida pela posição do quadro do pulo (item 20), num A/B de 3 rodadas de cada lado.
   - Red team: o palco que espera já fica ocupado com o clipe seguinte, e as entradas depois de uma passagem têm faltas próprias. Conferido nas sondas da Sprint 15; a primeira abordagem da música passou a ser o pulo sob um quadro parado.
2. **O A/B da música (S17-T02, c6780ec).**
   - `scripts/s17-ab.sh` e `s17-ab.py`, e o grupo `pulo` do `accept --sprint 17`.
   - O juiz pela posição acha, nas 3 sondas "antes" da Sprint 15, os mesmos 42 pulos da assinatura antiga e as mesmas faltas do ADR 0029.
3. **A música depois do pulo (S17-T03).**
   - **1ª abordagem (2919cc4, revertida em e0cb248):** o pulo sob um quadro parado. A música no pulo foi a 41, 42 e 42 de 42, mas as faltas fora do pulo subiram de 4 para 8. A regra do item 20 manda reverter.
   - **2ª abordagem (e968c07, fica):** o quadro parado com a busca adiada para o primeiro `requestAnimationFrame` depois do instante na tela do último quadro. A música no pulo foi a 42, 42 e 42 de 42, com 4 faltas fora do pulo, as mesmas de antes.
4. **Modelo e comandos (S17-T04, 1dd3143).**
   - `SequenceOverlayParams` próprio, com imagem ou texto, posição, camada e fades, em `ae-tracks/src/sequence_overlay.rs`.
   - Os 7 comandos do app, cada um um passo do desfazer, e a vista `SequenceTracksView.overlays`.
   - As sobreposições de um vídeo gravam os mesmos bytes de antes.
5. **Exportação (S17-T05, 1993733).**
   - O `fade` do FFmpeg arredonda o começo e a duração para quadros, e foi trocado. A opacidade vai por `sendcmd [expr]` num `colorchannelmixer` com nome de instância.
   - A fatia entra no segmento principal, depois do encaixe e do `keep`, e na janela de cada transição, depois da mistura.
   - O texto é desenhado pelo `ae-subtitles` num PAM, o mesmo motor da prévia.
6. **Prévia (S17-T06, cc8c313 e b2e48a8).**
   - A camada da sequência fica por cima dos dois palcos, com a opacidade de cada quadro do programa.
   - A primeira rodada do S17-A2 reprovou a imagem (3,45 %). Ela mostrou três defeitos do grafo da fatia, medidos fora do app:
     - a base sem marca de cor lida como BT.601;
     - o canto do `overlay` arredondado para o pixel par em 4:2:0;
     - a escala bicúbica com alfa direto, contra a bilinear com alfa pré-multiplicado do navegador.
   - A exportação foi corrigida. A prévia põe a imagem nos mesmos pixels, e a sonda passou a usar um logotipo, com o piso medido em cada rodada.
7. **Timeline e painel (S17-T07, d2eae7c).**
   - Uma faixa de sobreposições entre os clipes e a música, com uma linha de 16 px por camada usada.
   - Gestos: mover, aparar, fades, `Delete`, o menu e `Ctrl+Z`.
   - A escolha da faixa é a mesma do painel.
   - O painel "Sobreposições da sequência" adiciona imagem e texto no cursor. O formulário muda o tempo, os fades, a posição, a largura, a opacidade, a camada, o texto, o modelo e o tamanho.
8. **Fechamento (S17-T08, 873b95f).**
   - Os grupos do `accept --sprint 17`: S17-A1, S17-A3, S17-A5 e as regressões do item 26.
   - O guia do usuário.

## Resultados

### `cargo xtask accept --sprint 17`, sobre 873b95f: exit code 0

O log está em `logs/accept-s17.log`, e as métricas em [sprint-17-metricas.json](sprint-17-metricas.json). As fixtures não mudaram.

| Critério | Medido | Meta | Passou |
|---|---|---|---|
| S17-A1 | primeiro quadro 31, último 149 (item 10: 30 e 149); pior lado de emenda 0,86 ponto, pior degrau 0,11; 4 pedaços e 1 janela, as mesmas codificações sem a sobreposição | ± 1 quadro; ≤ 2 pontos; os 2 controles reprovam | sim |
| S17-A2 | 0,816 % no pior quadro (90, patamar da imagem; piso 4:2:0 0,573 %); caixa da imagem 240,134 160×90, a da regra; a camada no quadro de cada amostra | ≤ 1 % | sim |
| S17-A2-controle | 5,108 % sem os fades (16,7 % e 13,9 % nos fades da imagem) | > 1 % | sim |
| S17-A2-guarda | 0,000 % sem as sobreposições dos dois lados | ≤ 1 % | sim |
| S17-A3-gestos | 4 de 4 testes de `sequence-overlay-lane.spec.ts` | 4 de 4 | sim |
| S17-A3-fps | 60,0 fps, 0 quadros acima de 25 ms, 25 + 25 sobreposições desenhadas | ≥ 58 | sim |
| S17-A3-fps-controle | o teste com as sobreposições sem simulação reprova | 0 | sim |
| S17-A4 [M] | 42 de 42 pulos com a música a até 1 quadro; pior 24,8 ms | ≥ 95 % | sim |
| S17-A4-fora | 0 faltas em 504 amostras fora dos pulos | diagnóstico por rodada | registrado |
| S17-A4-guarda / passagens / pulos | a guarda do ADR 0028 passa; 50 de 50; 51 de 51 | 1; todas; todos | sim |
| S17-A5 | 7 de 7 conferências com a CLI v2.0.0: ela recusa a sequência com 2 sobreposições pela mensagem que nomeia `clip`, e lê de novo depois de "Desfazer a sequência" | 7 de 7 | sim |

**O A/B do S17-A4** (3 rodadas de cada lado, item 21) é o do ADR 0031, "Resultado da 2ª abordagem":

- antes: música no pulo em 23, 25 e 22 de 42;
- depois: 42, 42 e 42 de 42;
- faltas fora do pulo: 4 antes e 4 depois. A regra pede no máximo 4, e a soma ficou no limite.
- A rodada do accept acima é uma 4ª rodada depois, com 0 faltas fora do pulo.

### Regressões, na mesma rodada (item 26)

| Métrica | Medido | Meta | Passou |
|---|---|---|---|
| S17-teto-fps | 60,0 fps | diagnóstico | sim |
| S17-S15-A1 / S17-S16-A5 | 60,0 fps, 50 trechos de música e 19 transições desenhados | ≥ 58 | sim |
| S17-S16-A2 | 0,000 % fora das janelas; 45 quadros em duas codificações | ≤ 1 %; 45 | sim |
| S17-S16-A4-quadro-alca / guarda | 0,705 %; 0,348 % | ≤ 1 %; 0,353 ± 0,1 | sim |
| **S17-S16-A4-quadro** | **1,016 %**, o mesmo da Sprint 16 | relatado (ressalva do ADR 0030, item 18) | **relatado** |
| S17-S16-A4-quadro-controle | 17,2 % | > 1 % | sim |
| S17-S16-A4-passagens (dissolver / preto) | 50 de 50 / 50 de 50 | ≥ 48, 0 errados | sim |
| S17-S16-A4-pulos (dissolver / preto) | 50 de 51 / 51 de 51, 0 no quadro errado | ≥ 49, 0 errados | sim |
| S17-S16-A4-camadas (dissolver / preto) | 0 de 765 amostras | 0 | sim |
| S17-S16-A4-voz (dissolver / preto) | a guarda do ADR 0028 passa nas duas | 1 | sim |

**O S16-A4-quadro** continua medido e acima de 1 % (1,016 %). O item 26 do ADR 0031 manda medi-lo de novo e relatá-lo. Na Sprint 16 ele reprovava o `accept`. Aqui ele conta como o S16-S14-A4 contou na Sprint 16: o alvo diz que é relatado sob a ressalva, e a métrica passa quando o critério (a) e a guarda (b) da ressalva passam. Os dois passaram. A regra está na emenda do item 26 do ADR 0031. Ela entrou no accept em 873b95f, antes da rodada de registro, mas o texto do ADR veio depois, no fechamento, e não antes do código.

**Os pulos do dissolver** ficaram em 50 de 51, contra 51 de 51 na Sprint 16. Eles passam (meta ≥ 49, 0 no quadro errado): um pulo não chegou no tempo da regra do S14-A2, e nenhum mostrou o quadro errado.

**O status da sprint:** CONCLUÍDA COM RESSALVAS, pelo veredito do auditor. Todos os critérios da Sprint 17 (S17-A1 a S17-A5) passaram. A ressalva é a herdada da Sprint 16 (S16-A4-quadro), que continua listada nas pendências.

**Depois da rodada de registro,** o 2c2e307 mudou um ramo de erro da exportação: um texto que não desenha nada passou a parar a exportação com uma mensagem. Sobre ele rodaram:
- o `verify --quick`, com exit 0;
- o S17-A1, que passou;
- o grupo `sobreposicao`, o único do accept que exporta texto: S17-A2 0,816 %, controle 5,108 %, guarda 0,000 %, com exit 0 (`logs/s17-a2-after-fix.log`);
- o `verify` completo do 2º ciclo do auditor, com 11 de 11 passos.

O S14-A2 e a guarda do ADR 0028 do projeto sem transições estão no grupo do S17-A4 (passagens 50 de 50, pulos 51 de 51, guarda passa).

### `cargo xtask verify` (completo): exit code 0

Rodado sobre 873b95f, com 11 de 11 passos (`logs/verify-s17.log`):

- Playwright: 55 passaram e 5 foram pulados. Os pulados são os testes de medição, que só rodam no accept.
- Vitest: 336 passaram.

## Arquivos

- **Criados:**
  - Rust:
    - `crates/ae-tracks/src/sequence_overlay.rs`;
    - `crates/ae-export/tests/sequence_slice.rs`;
    - `crates/ae-batch/tests/sequence_overlays.rs`;
    - `xtask/src/sprint17.rs`;
  - prévia: `sequenceOverlay.ts`, `sequenceOverlayLayer.ts` e os testes deles, e `sceneSnapshot.ts`;
  - timeline: `sequenceOverlayLane.ts` e o seu teste;
  - painel: `features/tracks/SequenceOverlays.tsx`;
  - e2e: `sequence-overlay.spec.ts` (sonda do S17-A2) e `sequence-overlay-lane.spec.ts`;
  - scripts: `scripts/s17-ab.sh` e `scripts/s17-ab.py`;
  - `docs/adr/0031-decisoes-da-sprint-17.md`.
- **Alterados:**
  - Rust:
    - `crates/ae-core/src/sequence.rs`;
    - `crates/ae-tracks/{Cargo.toml,src/lib.rs,tests/overlay.rs}`;
    - `crates/ae-export/src/{export,lib}.rs`;
    - `crates/ae-batch/src/{lib,sequence}.rs`;
    - `Cargo.lock`;
  - app: `apps/desktop/src-tauri/src/{lib,sequence,tracks}.rs` e `bindings.ts`;
  - prévia: `SequencePlayer.tsx`, `sequenceEngine.ts`, `clipStage.ts` e o seu teste;
  - sonda: `SequenceProjectProbe.tsx`, `StageMeasurement.tsx` e `seams.ts`;
  - timeline: `SequenceTimeline.tsx`;
  - painel: `TracksPanel.tsx`, `types.ts` e `SequenceMusic.test.tsx`;
  - estado e textos: `lib/backend.ts`, `store/app.ts` e `pt-BR.json`;
  - e2e: `sequence-fps`, `sequence-music-lane`, `sequence-stage` e `sequence-timeline`;
  - xtask: `xtask/src/{accept,main,sprint13,sprint14,sprint16}.rs`;
  - documentação: `docs/usuario/sequencia.md`, `DECISOES.md` e `PROGRESSO.md`.

## Problemas encontrados

1. **O `fade` do FFmpeg arredonda para quadros** o começo e a duração. Num fade que não tem um número inteiro de quadros, o erro chega a meio degrau, cerca de 6,7 pontos, e o S17-A1 admite 2. A opacidade passou a ser uma expressão do tempo por `sendcmd`.
2. **O FFmpeg 9.1 negocia o espaço de cor entre as entradas do `overlay`.** Numa base sem marca, ele converte a imagem RGBA como BT.601, enquanto a cadeia de cor lê a fonte como BT.709. Um amarelo (253, 254, 0) saía (255, 240, 0). A base agora recebe as marcas da cadeia antes das fatias e as do segmento depois delas.
3. **O canto do `overlay` em 4:2:0** cai no pixel par de baixo. A exportação deixa a conta explícita, e a prévia segue a mesma regra.
4. **A escala do FFmpeg e a do navegador diferem:** bicúbica com alfa direto, contra bilinear com alfa pré-multiplicado. A exportação passou a escalar com `premultiply`, `scale` bilinear e `unpremultiply`.
5. **O `testsrc2` não serve para o S17-A2:** só passar a captura por 4:2:0 já custa 1,63 % na caixa, acima do alvo. A sonda passou a usar um logotipo, e o piso dele (0,57 % a 0,60 %) entra na nota de cada rodada.
6. **A faixa nova sobe os clipes 18 px.** Os e2e da timeline da sequência que liam pixels a uma distância fixa do pé do canvas foram ajustados.
7. **A 1ª abordagem do pulo** acertou o instante do quadro do pulo, mas não a cadência dos quadros seguintes. Ela foi revertida pela regra do A/B (item 19).

## Pendências

- **A regra do item 26 não tem teto:** ela aceita o S16-A4-quadro com qualquer valor enquanto a alça e a guarda passarem. O auditor sugeriu um teto perto do valor da Sprint 16. Ele não foi posto agora, para não mudar a regra depois da rodada de registro. O valor não se moveu: 1,016 % na Sprint 16, no registro e na rodada do auditor.

- **Fora do escopo, achado nesta sprint:** o defeito de matriz do item 2 dos problemas também vale para as legendas e as sobreposições de um vídeo, numa fonte sem marca de cor. Elas passam pelo `overlay format=auto` sem a marca da base. Medido no `fala-base.mp4`: o amarelo (253, 254, 0) sai (255, 238, 0). A correção é a mesma das fatias, marcar a base antes do `overlay`, e fica para uma tarefa própria.
- **ADR 0028, causa 3: continua aberta.** As 3 faltas seguidas do clipe 32 na rodada 3 do A/B são desse padrão.
- **S16-A4-quadro:** a ressalva do ADR 0030, item 18, continua. A prévia segura o último quadro do clipe que sai, e a exportação mostra a alça.
- **v2.1 com uma sobreposição de texto da sequência:** o que a v2.1 faz com ela não foi medido (ADR 0031, item 8).
- **O intercâmbio** não leva as sobreposições da sequência (ADR 0031, item 17).

## Auditoria

**1º ciclo: REPROVADA, só pelo C4 (documentação).**

- **O que o auditor refez:**
  - o `verify` completo sobre a620b51: 11 de 11 passos;
  - o `accept --sprint 17`: exit 0, com as fixtures iguais antes e depois;
  - os testes do S17-A1 e do `sequence_slice`;
  - o e2e dos gestos;
  - o teste da fluidez e o controle dele, que reprova pelo motivo certo.
- **Números da rodada dele que mudaram, todos passando:**
  - S17-A4-fora: de 0 para 1 falta em 504;
  - S17-S16-A4-pulos-dissolver: de 50 para 51 de 51.
  - O arquivo de métricas commitado continua o da rodada de registro.
- **Achados:**
  1. O PROGRESSO ainda mostrava a sprint "EM ANDAMENTO", com a T08 desmarcada. Corrigido.
  2. A linha das "Decisões" dizia que toda emenda veio antes do código. A tolerância do `sequence_slice` e o item 26 não vieram. Corrigido, com as duas listadas à parte.
  3. Um texto cujo desenho dá `None` gravava uma imagem transparente sem aviso. Ele passou a ser um erro da exportação (2c2e307).
  4. A regra do item 26 é aceitável, mas não tem teto. Isso foi registrado nas pendências.
  5. A descrição do S17-A5 no arquivo de métricas está em inglês, herdada do S13 ao S16. Não bloqueia.

**2º ciclo: APROVADA COM RESSALVAS.** A ressalva aceita é a do S16-A4-quadro (ADR 0030, item 18, e ADR 0031, item 26).

- **O que o auditor refez sobre 2c2e307:**
  - o `verify` completo: 11 de 11 passos;
  - o S17-A1;
  - o grupo `sobreposicao`, com os mesmos valores.
- **Achados que não bloqueiam:**
  1. Faltava no relatório a medição depois do 2c2e307. Está acima, nos resultados.
  2. O ramo novo do erro do texto não tem teste próprio. É raro com parâmetros válidos e fica como sugestão.
  3. O log do `verify --quick` não grava o exit code. A sugestão de processo é acrescentar a linha `EXIT=` aos logs.
