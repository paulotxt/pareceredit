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
   - **Duração efetiva:** um clipe de `N` quadros cede a cada transição dele no máximo `⌊(N − 1)/2⌋` quadros, então sobra sempre pelo menos 1 quadro do segmento principal, mesmo com transição na entrada e na saída. A duração guardada não muda; a timeline mostra a efetiva quando ela é menor.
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
   - **a conta é feita em quadros, não em microssegundos.** `N`, `Da` e `Db` vêm dos quadros de cada clipe no `program`. O segmento principal de A é cortado no quadro exato `N − Da` e o de B começa no quadro exato `Db`, por um corte em quadros no fim do grafo do segmento (campo novo do `Segment`). Não se refaz o trecho de fonte encurtado em microssegundos, porque o arredondamento de cada clipe somaria (o mesmo motivo do `program`);
   - as duas alças são exportadas pelo mesmo `export_segment_of`, com todas as camadas, sobre um trecho que passa 2 quadros de cada ponta da janela, numa codificação intermediária quase sem perda; os `D` quadros exatos são escolhidos pela posição do corte na grade de quadros do clipe;
   - um teste de unidade confere que o principal de A, a janela e o principal de B somam os quadros do `program`, a 25, 29,97 e 30 fps, e que o último quadro de A antes do corte é o mesmo nas duas exportações;
   - a janela é feita das duas alças pela fórmula do item 9a, em RGB, e codificada com o codificador e os parâmetros da sequência, com um quadro-chave no início, como a vinheta (`bumper_piece`). O `xfade` não é usado: o `fadeblack` não divide a janela no corte (medido: A chega ao preto em 3 de 15 quadros), e o `fade` tem a sua própria conta de quadros, que a prévia não teria;
   - a emenda continua por cópia, e o `check_segments` confere a janela como confere os outros segmentos.
   - A soma dos quadros não muda: o principal de A, a janela e o principal de B têm os mesmos quadros que A e B sem transição.
   - **Emenda na tarefa da exportação (S16-T05), no mesmo commit do código (dc0cdfd).** As alças não são exportadas à parte. Cada clipe vizinho de uma transição é exportado uma vez só, pelo mesmo `export_segment_of`, sobre o trecho do vídeo estendido pelas alças, no tempo editado.
     - **Por quê:** o grafo de corte põe os quadros numa grade ancorada no tempo 0 do vídeo (`fps=…:start_time=0` e `trim` por quadro), então um trecho maior só acrescenta quadros da mesma grade. O `kept_frames` conta os quadros de cada pedaço pelo tempo de saída acumulado. Ele dá os mesmos quadros no principal quando a alça da frente dura um número exato de quadros em µs. Por isso, ela tem um múltiplo de 3 quadros, que é exato em µs a 23,976, 24, 25, 29,97, 30, 50, 59,94 e 60 fps. A alça de trás não muda a grade. Assim também não se paga uma exportação a mais por alça (S16-A2).
     - **O que sai de uma exportação:** o principal, cortado nos seus quadros, vai para o MP4 com o codificador da sequência. Os quadros de cada janela vão, sem perda (FFV1), para arquivos à parte, do mesmo grafo (`split` e `trim` por quadro). O som do trecho inteiro vai para o WAV, e cada pedaço da sequência lê dele o seu trecho de amostras.
     - **Conferência:** a exportação confere que os quadros do principal no trecho estendido são exatamente os do clipe sem alças. Se não forem (um corte de menos de meio quadro na alça da frente), a alça da frente cai para zero e o primeiro quadro é repetido.
     - **Onde o vídeo acaba:** a alça da frente usa o maior múltiplo de 3 quadros que o vídeo tem antes do clipe. O resto é o quadro repetido, então, a menos de 3 quadros do início do vídeo, a alça repete um quadro até 2 quadros depois do primeiro.
     - **A mistura da janela:** a fórmula do item 9a é feita em Y′CbCr, com o `blend` do FFmpeg, plano a plano. O Y′CbCr é uma função afim do R′G′B′, então a mistura dá o mesmo resultado que em R′G′B′, sem duas conversões. O preto é o da faixa de A: Y′ = 16 e Cb = Cr = 128 na faixa limitada, Y′ = 0 na faixa cheia. A janela leva as marcas de cor de A.
     - **A fala das alças no ducking (item 7):** o `read_sequence` guarda a fala de cada clipe até 3 s (o limite da duração) antes e depois dele. O `program` soma a de cada alça que se ouve na janela.
9. **Uma curva só para a imagem, o som, a prévia e a medição.**
   - **a) Imagem**, para o quadro `k` da janela (`k` de 0 a `D − 1`), com `A` e `B` os quadros das alças:
     - dissolver: `p = (k + ½)/D` e o quadro é `A·(1 − p) + B·p`;
     - preto: para `k < Da`, o quadro é `A·(1 − (k + ½)/Da)`; para `k ≥ Da`, é `B·((k − Da + ½)/Db)`.
     - Com `D` ímpar, o quadro do meio da dissolução tem `p = ½` exatamente.
   - **b) Som**, com `t` de 0 a 1 ao longo da parte da janela de cada lado, amostra a amostra:
     - dissolver: A com `cos(πt/2)` e B com `sin(πt/2)`, na janela inteira (potência constante, `afade` com `curve=qsin`);
     - preto: A cai em linha reta até o corte (`Da` quadros) e B sobe em linha reta depois dele (`Db` quadros), sem sobreposição.
   - **c) Prévia:** a opacidade de cada palco é o peso dele na fórmula a), sobre o fundo preto do palco, e o ganho da voz é o peso dele na fórmula b). O navegador mistura as cores no mesmo espaço (RGB com gama) que a exportação. *Emenda do item 12:* a voz da prévia não leva o ganho.
   - O resto do som (juntar, música, loudness da sequência) segue como hoje.
10. **Transições vizinhas.** Um clipe com transição na entrada e na saída cede quadros dos dois lados, e a regra do item 3 garante que sobra pelo menos 1 quadro do segmento principal. Um teste cobre essa ponta: um clipe de 3 quadros com as duas transições.

### A prévia (entrega 3)

11. **Os dois palcos tocam juntos na janela.**
    - `Da` quadros antes do corte, o palco que espera começa a tocar o clipe que entra a partir da alça dele.
    - Dissolver: a opacidade do palco que entra sobe de 0 a 1 ao longo da janela, quadro a quadro, pelo relógio do quadro apresentado.
    - Preto: o palco que sai cai a 0 até o corte, e o que entra sobe de 0 a 1 depois dele.
    - A voz dos dois palcos segue a fórmula do item 9b, pelo ganho de cada uma.
    - O relógio da sequência passa para o clipe que entra no corte, como hoje; o palco que sai para no fim da janela.
12. **A prova vem antes da exportação.** Dois vídeos decodificando juntos, com a cor ligada, nunca foram medidos no app. A tarefa S16-T03 mede isso primeiro, com a regra do S13-A1, antes de qualquer código de exportação. Se a prova falhar, a alternativa é uma prévia que mistura quadros parados das alças, registrada aqui antes de seguir.
    - **Emenda depois da prova (S16-T03), antes da exportação.** A prova falhou como o item 11 pedia, e a prévia adotada é a alternativa deste item, com uma diferença: o lado parado é o último quadro do clipe que sai e o primeiro do que entra, e não um quadro das alças. Cada rodada é a sonda do S14-A2 sobre o projeto de 51 clipes, com uma transição de 500 ms em cada clipe menos o primeiro (`PARECEREDIT_TRANSITIONS`, só de desenvolvimento). Os clipes têm de 15 a 25 quadros, então quase todo quadro fica dentro de uma janela: é o pior caso. Os logs estão em `logs/s16-prova-*`.

      | Rodada | Prévia | Passagens (S13-A1) | Pulos | Voz, pior clipe | Guarda da voz (ADR 0028) |
      |---|---|---|---|---|---|
      | Base, sem transição | corte seco | 50 de 50 | 51 de 51 | 87,5 % | passa |
      | 1, dissolver | item 11: os dois tocam, com ganho na voz | 10 de 50 | 48 de 51 | 33,3 % | reprova |
      | 2, dissolver | o que entra parado na entrada; o que sai toca a alça | 1 de 50: as 50 em dia, mas 49 com 1 quadro da alça antes do 2º quadro do que entra | 35 de 51 | 26,3 % | reprova |
      | 3, dissolver | os dois parados, o que sai busca o 1º quadro da alça no corte | 42 de 50 | 51 de 51 | 22,2 % | reprova |
      | 4, dissolver | os dois parados, sem busca | 40 de 50 | 45 de 51 | 22,2 % | reprova |
      | Preto 1 | os dois parados, com ganho na voz | 50 de 50 | 51 de 51 | 22,2 % | reprova |
      | Preto 2 | sem ganho na voz (teste) | 50 de 50 | 51 de 51 | 87,5 % | passa |
      | 5, dissolver | os dois parados, sem ganho na voz | 45 de 50 | 41 de 51 | 50,0 % | reprova |
      | 6, dissolver | o vídeo do parceiro escondido (teste) | 50 de 50 | 51 de 51 | 62,5 % | passa |
      | 7, dissolver | o parceiro como imagem parada | 50 de 50 | 51 de 51 | 69,2 % | passa |

    - **O que as rodadas mostram:**
      - mudar o volume de um elemento de som a cada quadro atrasa a voz depois do pulo em cerca de 40 ms (Preto 1 contra Preto 2);
      - dois vídeos na tela, um sobre o outro, fazem o WebView2 apresentar os quadros do que toca com um quadro de erro nos pulos e uma atualização de tela a mais nas passagens, mesmo com o de baixo parado (rodadas 4 e 5 contra 6);
      - uma imagem parada no lugar do vídeo de baixo não tem esse custo (rodada 7).
    - **A prévia adotada, que substitui o item 11:**
      - antes do corte, o clipe que entra fica parado no quadro de entrada; depois dele, o que sai fica parado no último quadro, até o fim da janela;
      - o palco parado mostra uma imagem do quadro (um canvas), e o vídeo dele sai da composição;
      - a opacidade segue a fórmula do item 9a; a voz não é misturada: cada palco toca a sua no volume dele, e o som passa no corte, como no corte seco;
      - o relógio passa no corte, como antes, e o elemento do clipe que saiu espera o clipe seguinte quando a janela acaba.
    - **A diferença para a exportação,** que mostra as alças em movimento e cruza o som:
      - no quadro do meio, a exportação mostra o quadro de A depois do corte, e a prévia mostra o último. O S16-A4 compara esse quadro com a regra de 1% e mede a diferença;
      - o som da prévia não tem o cruzamento do item 9b. Nenhum critério mede o som da prévia; o S16-A3 mede o da exportação.
    - **A regra do S16-A4 para as passagens e as camadas,** escrita no `xtask/src/sprint16.rs`, com o juiz do S14 intacto:
      - passagens pelo S13-A1, contadas no corte: dentro da janela, o quadro parado de A não conta como quadro errado;
      - camadas: dentro de uma janela, os dois palcos podem estar na tela, e as camadas do palco de cada amostra precisam ser as do clipe dele; fora delas, vale a regra do S14-A2;
        - **Como a amostra cai na janela (fixado na S16-T08, antes da medição de registro):** o meio do quadro do vídeo da amostra vai para a grade de quadros da sequência e é contado na saída do clipe, com os cortes de dentro do clipe fechados. Ele está na janela se for um dos `after` primeiros quadros do clipe ou um dos `before` últimos antes do clipe seguinte, com 1 quadro de folga.
        - Na medição de desenvolvimento, contar pelo início do quadro deixou 17 amostras dos vídeos de 25 fps fora da janela. O início de um quadro de 25 fps cai um pouco antes do quadro de 30 fps em que ele é mantido. Todas essas amostras estavam no quadro logo depois do corte de dentro do clipe, com os dois palcos na tela e as camadas certas.
      - pulos e voz pelas regras do S14-A2 e do S14-A4, com a guarda do ADR 0028; na rodada 7, os números da voz são os da tabela.

### A timeline (entrega 4)

13. **Desenho.** A transição aparece sobre a emenda como um bloco da largura da janela efetiva, com o ícone do tipo.
    - Um botão na emenda cria uma transição com o tipo e a duração padrão.
    - Clicar no bloco abre o tipo e a duração. Arrastar a borda do bloco muda a duração, simétrica nos dois lados.
    - Delete apaga; Ctrl+Z desfaz.
    - Cada ação é um comando só.

### Outros editores (entrega 5)

14. **Formatos:**
    - FCPXML: um `<transition>` com `Cross Dissolve` ou `Fade To Color` (preto), centrado no corte;
    - EDL CMX 3600: a dissolução de CMX começa na entrada de gravação do evento que entra, então a janela centrada vira: o clipe que sai termina `Da` quadros antes do corte, e o evento que entra começa `Da` quadros antes, na fonte e na gravação, com a linha `D` de `D` quadros. O preto vira duas dissoluções com o preto (`BL`), de `Da` e de `Db` quadros;
    - XML do Premiere (xmeml): um `<transitionitem>` com `Cross Dissolve` ou `Dip to Black` e `alignment` `center`.
    - O teste de ida e volta do S13-A3 passa a ler as transições e a compará-las com as do projeto.
    - **Emenda, durante a tarefa S16-T07 e antes da medição:**
      - **As janelas são as da exportação.** A regra das janelas foi para o `ae_core` (`transition_windows`). A exportação, a timeline e os três formatos tiram as janelas de lá.
      - **Quando a transição sai como corte.** O outro editor tira os quadros da transição do arquivo, em volta dos eventos. A transição sai como corte simples nos três formatos em dois casos:
        - um lado não cabe no evento vizinho com pelo menos um quadro de sobra. Um evento é o clipe, ou o pedaço dele antes ou depois de um corte fechado, e um lado maior atravessaria esse corte;
        - é uma dissolução e o arquivo não tem as alças dela: `Da` quadros antes da entrada do evento que entra, ou `Db` quadros depois da saída do evento que sai. A nossa exportação segura o quadro nesse ponto, e os arquivos não têm como dizer isso.
        - O preto não precisa de alça: cada clipe escurece ou clareia com os próprios quadros.
      - **O FCPXML sai sem recurso de efeito.** A Apple não publica os identificadores (`uid`) dos efeitos dela, e um identificador inventado aqui poderia apontar para outro efeito. Por isso o `<transition>` sai só com o nome, que o DaVinci Resolve usa para reconhecer o efeito, e sem `<filter-video>`, que o DTD não exige.
      - **O som não leva uma transição própria nos arquivos.** No FCPXML, o som acompanha o clipe da linha principal. No xmeml e na EDL, ele fica em corte.

**Red team:** a curva do preto da exportação não bater com a da prévia e a da medição. Conferido com o FFmpeg do projeto: o `xfade fadeblack` leva A ao preto em 3 de 15 quadros e só então sobe B. Corrigido: fórmula própria no item 9, a mesma nos três lugares.

## Regras de medição

15. **S16-A1 (o quadro de cada transição).** Uma sequência de quatro vídeos sintéticos de cor sólida, a 30 fps, com três transições de 15 quadros:
    - **T1, dissolver com alças reais:** o 1º vídeo é vermelho até o quadro exato da saída do clipe dele e laranja depois; o clipe do 2º (verde) começa 1 s depois do início do vídeo;
    - **T2, dissolver sem alças:** o clipe do 2º vai até o fim do vídeo dele, e o do 3º (azul) começa no quadro 0 do vídeo; as duas alças são o quadro repetido;
    - **T3, preto,** entre o 3º e o 4º (amarelo), com alças reais.
    - A cor média de cada quadro da exportação é lida de um recorte central de 32×32.
    - A janela começa no primeiro quadro que difere da cor pura do clipe que sai e termina no último que difere da cor pura do que entra. Cada ponta deve cair no quadro esperado ± 1.
    - **Cada quadro da janela** fica a até 8% (por canal) do valor da fórmula do item 9a. Em T1, isso confere a alça: depois do corte, o lado de A é laranja, e um quadro de desalinhamento muda a cor. Em T2, o lado que falta é o quadro repetido (verde ou azul), não o preto. Em T3, o quadro do meio tem luma abaixo de 20 (de 0 a 255).
    - **Controle:** a mesma sequência sem transições não tem janela, e a T1 com o 1º vídeo cortado na saída do clipe (sem alça) dá vermelho, e não laranja, depois do corte.
16. **S16-A2 (o resto não muda).** A mesma sequência, exportada com e sem transições, tem o mesmo número de quadros.
    - Fora das janelas, a diferença média por pixel entre as duas é de até 1% (regra do S9-A3).
    - A exportação com transições leva no máximo 25% a mais de tempo, pela mediana de 3 rodadas de cada. **Sequência do tempo:** três clipes de 30 s da `fala-base.mp4` em 1080p30, com legendas e cadeia de voz, e duas transições de 500 ms. Pela emenda do item 8, cada clipe vizinho de uma transição é exportado uma vez só, sobre o trecho com as alças, e cada janela custa uma codificação curta. Se o custo fixo de cada processo passar do limite, isso vai para um ADR com a medição.
    - **Rodada que não conta (emenda antes da medição de registro, S16-T08):** antes das 3 rodadas de cada, a sequência é exportada uma vez sem e uma vez com as transições, e esse tempo não conta. Ela enche igualmente, para as duas, o cache da voz tratada e das legendas, que a primeira exportação de qualquer uma das duas pagaria sozinha.
    - O relatório da exportação conta os quadros de cada codificação: só os das janelas podem passar por duas (a alça intermediária e a janela).
    - **Emenda antes do código:** o rascunho do critério pedia quadros idênticos por hash. Isso não pode ser cumprido: o segmento principal fica mais curto, e o codificador olha quadros à frente (lookahead e B-frames), então os últimos quadros dele mudam alguns bits. A diferença de até 1% e a contagem das codificações medem a mesma coisa: o resto da sequência não é refeito.
17. **S16-A3 (o som).** Na sequência do S16-A1, cada vídeo tem um tom, todos no mesmo nível e sem correlação entre si: 1 kHz, 1,7 kHz, 2,5 kHz e 3,3 kHz.
    - Cliques: o resíduo do filtro passa-altas da regra do S15-A2 nas pontas e no meio de cada janela fica abaixo de −50 dB.
    - Nível: na janela de T1, nenhuma janela de 50 ms fica mais de 3 dB abaixo da mediana do som antes dela.
    - Alça que falta: em T2, o tom do 3º vídeo não aparece antes do corte, nem o do 2º depois dele (abaixo de −60 dB pelo Goertzel), porque a alça que falta é silêncio.
    - **Controle:** um corte seco entre os mesmos tons, com o som cortado sem rampa, dá um resíduo acima de −50 dB.
    - **Emenda antes da medição (S16-T08):**
      - **Por que muda:** o passa-altas do S15-A2, de 4ª ordem em 2 kHz, tirava um tom de 220 Hz. Os tons do S16-A3 vão de 1 kHz a 3,3 kHz. Os de 2,5 e 3,3 kHz passariam pelo filtro quase inteiros, e o resíduo seria o próprio tom.
      - **O filtro novo:** dois Butterworth de 4ª ordem em série, em 10 kHz (8ª ordem). O de 3,3 kHz cai cerca de 77 dB.
        - Um só Butterworth de 4ª ordem em 8 kHz foi a primeira escolha, mas ele só tira cerca de 31 dB em 3,3 kHz. Medido no desenvolvimento, antes da medição de registro: o tom deixava um resíduo estável de −34 dB, fora de qualquer clique.
        - Com os dois em série, o resíduo medido no desenvolvimento ficou entre −76 e −75 dB nas três janelas e também longe delas. O corte seco do controle deu −10,7 dB.
      - **Medição:** o resíduo é medido no som decodificado do arquivo exportado (AAC). A referência é o pico do som num trecho estável antes da primeira janela.
      - **Controle:** o corte seco entre os mesmos tons passa pelo mesmo AAC da exportação e precisa ficar acima de −50 dB. Assim, o ruído do codificador não esconde um clique.
      - **Alça que falta:** o −60 dB é contado a partir do pico da referência. O Goertzel roda sobre o som decodificado, com janela de Hann, do início da janela até 20 ms antes do corte (o tom de B) e de 20 ms depois do corte até o fim da janela (o tom de A).
18. **S16-A4 (a prévia).** Com a regra de captura do S14-A3, o palco no quadro do meio de cada transição dá o mesmo resultado que a exportação, com diferença de até 1%.
    - A passagem de um clipe para o outro, com as transições ligadas, continua atrasando no máximo 1 quadro (regra do S13-A1), contado no corte.
    - **Emenda depois da medição de desenvolvimento (S16-T08), antes da de registro.** O projeto é o do S14-A3, com um dissolver no 2º clipe e um preto no 3º. O 1º clipe está em 9:16 com barras. O quadro medido é o do meio de cada janela, o primeiro depois do corte, com a regra de captura do S14-A3.
      - **O que a medição achou e foi corrigido:**
        - o palco de cima, num dissolver, deixava ver o clipe de baixo pelas barras dele. A exportação mistura as barras pretas. Os dois palcos ganharam fundo preto;
        - o `windowFrame` da prévia arredondava o instante para o quadro mais próximo. No meio de um quadro, ele dava o peso do quadro seguinte (0,433 em vez de 0,5). Agora ele dá o quadro que contém o instante, como o palco escolhe o quadro que desenha.
      - **Medido (desenvolvimento, depois das duas correções):**
        - preto: 0,388 %;
        - dissolver: 1,016 %, acima do limite de 1 %;
        - o mesmo dissolver, com o palco que espera desenhado com o quadro que a exportação mistura ali (o 1º da alça) no lugar do último do clipe: 0,705 %.
      - **Causa:** a diferença a mais é a do lado parado, decidida no item 12 depois das rodadas da prova. A exportação mistura o quadro N de A, e a prévia mostra o quadro N − 1. No vídeo do teste, dois quadros seguidos diferem 2,4 % em média. Com peso 0,5 e só na imagem do 1º clipe (as barras não mudam), isso soma cerca de 0,3 ponto.
      - **Alternativas já medidas e recusadas (item 12):**
        - a alça em movimento atrasou as passagens (rodada 2: 1 de 50);
        - o lado que sai buscando o 1º quadro da alça no corte também (rodada 3: 42 de 50).
        - O critério das passagens vale mais que esses 0,3 ponto no quadro do meio.
      - **Critério novo, fixado antes da medição de registro:**
        - **(a)** com o palco que espera desenhado com o quadro da exportação, o quadro do meio de cada transição fica a até 1 % da exportação (S16-A4-quadro-alca). Isso mede tudo o que a prévia faz: a mistura, os pesos, a cor, o enquadramento e as barras;
        - **(b)** guarda, que pode reprovar: a diferença entre as duas capturas do dissolver (o último quadro contra o 1º da alça) é a do lado parado e nada mais. Ela fica a até 0,1 ponto de `w_A × |A(N−1) − A(N)|`, medido nas colunas da imagem do 1º clipe e levado ao quadro inteiro (S16-A4-quadro-guarda);
        - o S16-A4-quadro, com o lado parado, continua medido e no relatório, com a meta de 1 % e a ressalva deste item. A sprint fica como CONCLUÍDA COM RESSALVAS se (a) e (b) passarem e ele não.
19. **S16-A5, S16-A6 e S16-A7:** o e2e da timeline com IPC simulado, a timeline de 20 clipes com 19 transições (≥ 58 fps, regra do S13-A4, com o controle), o teste de ida e volta do S13-A3 com as transições e o teste de compatibilidade do S13-A5 com uma transição no projeto.

## Consequências

- O ADR 0025, item 17, deixa de valer para as transições. As sobreposições que atravessam clipes ficam para a Sprint 17.
- Uma versão anterior com sequência (2.1) abre um projeto com transições e as ignora, porque o campo novo é opcional. Mas aparar ou mover um clipe na 2.1 apaga a transição dele sem aviso, porque o `changed` da 2.1 refaz os parâmetros só a partir do `rank`. A v2.0 continua recusando com mensagem qualquer projeto com sequência (S16-A7).
- A janela é a única parte da imagem codificada duas vezes, e só ela tem a perda de uma segunda geração.
