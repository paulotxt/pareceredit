# ADR 0030 — Decisões da Sprint 16 (transições entre clipes)

- **Status:** aceito
- **Data:** 2026-12-19
- **Sprint:** 16
- **Contexto:**
  - A Sprint 16 fecha a pendência do ADR 0025, item 17: a sequência emenda os clipes por corte seco. As entregas e os critérios S16-A1 a S16-A7 estão em `docs/SPRINTS.md`. O pedido está em `DECISOES.md`, item 18.
  - Este ADR é escrito antes de qualquer código. Ele parte do código atual:
    - o modelo da sequência (`ae-core/src/sequence.rs`: `ClipParams`, `SequenceClip`, `SequenceMap`) e os comandos (`ae-sequence/src/lib.rs`);
    - a exportação por segmentos (`ae-batch/src/sequence.rs`: `export_sequence_edits`, `program`, `bumper_piece`, `check_segments`);
    - o player da sequência (`apps/desktop/src/features/player/sequenceEngine.ts` e `SequencePlayer.tsx`), que já tem dois palcos completos, cada um com vídeo, cor, sobreposições, voz e legendas, mas toca um de cada vez;
    - a exportação para outros editores (`ae-interop`) e o seu teste de ida e volta (`tests/roundtrip.rs`, S13-A3).

## Decisões

### O modelo (entrega 1)

1. **A transição é a entrada de um clipe.** Ela fica nos parâmetros do clipe que entra: `ClipParams { rank, entry: Option<Transition> }`, com `Transition { kind, duration_us }`.
   - Ao mover um clipe, a entrada dele vai junto.
   - O primeiro clipe da sequência não tem de onde entrar: a entrada dele é guardada, mas não vale nem aparece. Ela volta a valer se o clipe deixar de ser o primeiro.
   - O campo é opcional e tem `serde(default)`. Um projeto sem transição grava os mesmos parâmetros de antes, byte a byte.
2. **Tipos:** `dissolve` (dissolver: um clipe some enquanto o outro aparece) e `black` (passar pelo preto: o clipe que sai escurece até o corte e o que entra clareia depois dele).
3. **Duração.** Ela é guardada em microssegundos, como todo tempo do projeto (invariante 2). Na exportação, ela vira `D` quadros na taxa da sequência, arredondados para o mais próximo, com no mínimo 2.
   - Padrão: 500 ms.
   - Limites: de 2 quadros a 3 s.
   - **Duração efetiva:** cada clipe cede às transições no máximo metade dos seus quadros de cada lado. A duração guardada não muda; a timeline mostra a efetiva quando ela é menor.
4. **Comandos:** `set_transition(clip, kind, duration)` e `clear_transition(clip)`, no app e na CLI, cada um um passo do desfazer.
   - Dividir um clipe deixa a entrada na parte da esquerda; a da direita nasce sem entrada, porque ela agora segue a outra parte do mesmo vídeo.
   - Aparar, mover e trocar o trecho conservam a entrada. Hoje esses comandos refazem os parâmetros a partir do `rank` (`changed` em `ae-sequence`); eles passam a copiar a entrada.

### O tempo e de onde vêm os quadros (entregas 1 e 2)

5. **A transição é centrada no corte e não muda nenhuma posição.** A duração da sequência, a posição dos clipes, a música, o ducking e as legendas ficam onde estão.
   - Com `D` quadros, `Da = ⌊D/2⌋` ficam antes do corte e `Db = D − Da` depois.
   - Não se escolheu sobrepor os clipes, que encurta a sequência em `D` a cada transição. Essa opção moveria tudo o que vem depois, inclusive a música, as regiões do ducking e a medição da prévia das Sprints 14 e 15.
6. **As alças.** Na janela da transição, os dois clipes precisam ter imagem ao mesmo tempo:
   - o clipe que sai continua `Db` quadros depois da sua saída;
   - o que entra começa `Da` quadros antes da sua entrada.
   - Esse material, as **alças**, vem do mesmo vídeo, no tempo editado dele: os cortes do vídeo valem também nas alças.
   - Quando o vídeo acaba antes (ou começa depois), o último quadro (ou o primeiro) é repetido, e o som daquela parte é silêncio, como nos editores comuns.
   - As camadas do vídeo valem nas alças como no resto do clipe: legendas, enquadramento, cor, voz tratada, efeitos sonoros, música e sobreposições do vídeo.
7. **A fala nas alças conta para o ducking da sequência.** O `program` passa a levar, para cada transição, a fala das alças que se ouve na janela, para a música abaixar sob ela como sob o resto da fala.

### A exportação (entrega 2)

8. **Só a janela é codificada de novo.** Para cada transição entre os clipes A e B:
   - o segmento principal de A perde `Da` quadros no fim e o de B perde `Db` no começo, com o mesmo `export_segment_of` de hoje, sobre o trecho encurtado;
   - as duas alças (`D` quadros de A a partir de `fim − Da` e `D` quadros de B a partir de `entrada − Da`) são exportadas pelo mesmo `export_segment_of`, com todas as camadas, numa codificação intermediária quase sem perda;
   - a janela é feita delas com o `xfade` (`fade` para dissolver, `fadeblack` para o preto) e codificada com o codificador e os parâmetros da sequência, com um quadro-chave no início, como a vinheta (`bumper_piece`);
   - a emenda continua por cópia, e o `check_segments` confere a janela como confere os outros segmentos.
   - A soma dos quadros não muda: o principal de A, a janela e o principal de B têm os mesmos quadros que A e B sem transição.
9. **O som da janela.** As alças trazem o som de cada lado, já tratado como o do segmento.
   - Dissolver: `acrossfade` com a curva de potência constante (`qsin` nos dois lados), na janela inteira.
   - Preto: A cai até o corte (`Da` quadros) e B sobe depois dele (`Db` quadros), sem sobreposição.
   - O resto do som (juntar, música, loudness da sequência) segue como hoje.
10. **Transições vizinhas.** Um clipe com transição na entrada e na saída cede quadros dos dois lados. A regra do item 3 garante que sobra pelo menos 1 quadro do segmento principal; quando não sobra nenhum, as duas janelas ficam vizinhas, e o clipe não tem segmento principal.

### A prévia (entrega 3)

11. **Os dois palcos tocam juntos na janela.**
    - `Da` quadros antes do corte, o palco que espera começa a tocar o clipe que entra a partir da alça dele.
    - Dissolver: a opacidade do palco que entra sobe de 0 a 1 ao longo da janela, quadro a quadro, pelo relógio do quadro apresentado.
    - Preto: o palco que sai cai a 0 até o corte, e o que entra sobe de 0 a 1 depois dele.
    - A voz dos dois palcos segue as mesmas curvas do item 9, pelo ganho de cada uma.
    - O relógio da sequência passa para o clipe que entra no corte, como hoje; o palco que sai para no fim da janela.
12. **A prova vem antes da exportação.** Dois vídeos decodificando juntos, com a cor ligada, nunca foram medidos no app. A tarefa S16-T03 mede isso primeiro, com a regra do S13-A1, antes de qualquer código de exportação. Se a prova falhar, a alternativa é uma prévia que mistura quadros parados das alças, registrada aqui antes de seguir.

### A timeline (entrega 4)

13. **Desenho.** A transição aparece sobre a emenda como um bloco da largura da janela efetiva, com o ícone do tipo.
    - Um botão na emenda cria uma transição com o tipo e a duração padrão.
    - Clicar no bloco abre o tipo e a duração. Arrastar a borda do bloco muda a duração, simétrica nos dois lados.
    - Delete apaga; Ctrl+Z desfaz.
    - Cada ação é um comando só.

### Outros editores (entrega 5)

14. **Formatos:**
    - FCPXML: um `<transition>` com `Cross Dissolve` ou `Fade To Color` (preto), centrado no corte;
    - EDL CMX 3600: a linha `D` com a duração em quadros, no evento que entra;
    - XML do Premiere (xmeml): um `<transitionitem>` com `Cross Dissolve` ou `Dip to Black` e `alignment` `center`.
    - O teste de ida e volta do S13-A3 passa a ler as transições e a compará-las com as do projeto.

## Regras de medição

15. **S16-A1 (o quadro de cada transição).** Uma sequência de três vídeos sintéticos de cor sólida, a 30 fps, com dissolver de 15 quadros entre o 1º e o 2º e preto de 15 quadros entre o 2º e o 3º.
    - O 1º vídeo muda de cor 2 s depois da saída do clipe dele: as alças dele são reais. O 3º vídeo começa na entrada do clipe dele: a alça é um quadro repetido.
    - A cor média de cada quadro da exportação é lida de um recorte central de 32×32.
    - A janela começa no primeiro quadro que difere da cor pura do clipe que sai e termina no último que difere da cor pura do que entra. Cada ponta deve cair no quadro esperado ± 1.
    - No quadro do meio da dissolução, cada canal fica a até 8% do meio entre as duas cores. No quadro do meio do preto, a luma fica abaixo de 20 (em 0 a 255).
    - **Controle:** a mesma sequência sem transições não tem janela, e a mesma com a alça do 1º vídeo desligada (repetindo o quadro) dá outra cor depois do corte.
16. **S16-A2 (o resto não muda).** A mesma sequência, exportada com e sem transições, tem o mesmo número de quadros.
    - Fora das janelas, a diferença média por pixel entre as duas é de até 1% (regra do S9-A3).
    - A exportação com transições leva no máximo 25% a mais de tempo, pela mediana de 3 rodadas de cada.
    - O relatório da exportação conta os quadros de cada codificação: só os das janelas podem passar por duas (a alça intermediária e a janela).
    - **Emenda antes do código:** o rascunho do critério pedia quadros idênticos por hash. Isso não pode ser cumprido: o segmento principal fica mais curto, e o codificador olha quadros à frente (lookahead e B-frames), então os últimos quadros dele mudam alguns bits. A diferença de até 1% e a contagem das codificações medem a mesma coisa: o resto da sequência não é refeito.
17. **S16-A3 (o som).** O 1º vídeo tem um tom de 1 kHz e o 2º um de 1,7 kHz, sem correlação entre os dois, no mesmo nível.
    - Cliques: o resíduo do filtro passa-altas da regra do S15-A2 nas pontas e no meio da janela fica abaixo de −50 dB.
    - Nível: na janela da dissolução, nenhuma janela de 50 ms fica mais de 3 dB abaixo da mediana do som antes dela.
    - **Controle:** um corte seco entre os mesmos tons, com o som cortado sem rampa, dá um resíduo acima de −50 dB.
18. **S16-A4 (a prévia).** Com a regra de captura do S14-A3, o palco no quadro do meio de cada transição dá o mesmo resultado que a exportação, com diferença de até 1%.
    - A passagem de um clipe para o outro, com as transições ligadas, continua atrasando no máximo 1 quadro (regra do S13-A1), contado no corte.
19. **S16-A5, S16-A6 e S16-A7:** o e2e da timeline com IPC simulado, a timeline de 20 clipes com 19 transições (≥ 58 fps, regra do S13-A4, com o controle), o teste de ida e volta do S13-A3 com as transições e o teste de compatibilidade do S13-A5 com uma transição no projeto.

## Consequências

- O ADR 0025, item 17, deixa de valer para as transições. As sobreposições que atravessam clipes ficam para a Sprint 17.
- Uma versão anterior com sequência (2.1) abre um projeto com transições e as ignora, porque o campo novo é opcional. A v2.0 continua recusando com mensagem qualquer projeto com sequência (S16-A7).
- A janela é a única parte da imagem codificada duas vezes, e só ela tem a perda de uma segunda geração.
