# ADR 0027 — Decisões da Sprint 14 (prévia completa da sequência)

- **Status:** aceito
- **Data:** 2026-12-18
- **Contexto:**
  - O usuário pediu para continuar depois da versão 2.1.0 (`DECISOES.md`, item 16).
  - Hoje a prévia da sequência mostra só a imagem e o som dos proxies (ADR 0025, item 12), enquanto a exportação da sequência leva as camadas de cada vídeo.
  - Este ADR é escrito antes de qualquer código. Ele parte do mapa do código atual: o motor da sequência (`sequenceEngine.ts`), as camadas do player de um vídeo (`Player.tsx`, `CaptionLayer.tsx`, `colourGl.ts`, `effects/preview.ts`, `tracks/musicPreview.ts`), o `clip_edits` da exportação e as sondas do S2, do S4, do S9 e do S13.

## Decisões

### Uma fonte só para as camadas de cada clipe

1. **O que o Rust entrega.** Um comando novo, `sequence_preview`, devolve para cada clipe o que a exportação usa para o segmento dele, pela mesma função (`clip_edits`). Assim a prévia e a exportação não podem divergir.
   - **Legendas:** a cena deslocada e cortada para o clipe (`shifted_scene`), no tempo de saída do clipe. Vêm também o tamanho do plano do vídeo e os quadros mantidos do clipe, no mesmo formato do `CaptionsView`.
     - A taxa é a **da sequência**, não a do vídeo: a exportação dá a cada clipe os quadros na taxa da sequência (`clip.cuts.kept_frames(taxa da sequência)`), e a prévia usa a mesma grade.
     - Num clipe de um vídeo de 25 fps numa sequência de 30, o quadro esperado de um instante da fonte é o quadro de saída, a 30 fps, que a exportação mostra nele.
   - **Imagem:** o formato de saída do vídeo, as janelas de enquadramento e zoom e a cor (a tabela e o tamanho), no mesmo formato do `PlayerFrame`.
   - **Som:** o endereço da voz tratada do vídeo (o mesmo arquivo da prévia de um vídeo, no tempo da fonte) e os efeitos sonoros do clipe, deslocados e cortados como na exportação.
   - **Música da sequência:** as regiões de ducking no tempo da sequência, pelo mesmo `regions_in_output` da exportação. O frontend só avalia o ganho (`gain.ts`), como na prévia de um vídeo.
   - A visão é recalculada quando a sequência, os cortes ou as camadas de um vídeo da sequência mudam, como as outras visões.
   - A montagem fica numa função da biblioteca (`ae-batch`). O comando do app e o `xtask` das sondas chamam a mesma função. As sondas partem de um projeto real montado pelo `xtask`, não de cenas feitas à mão.
2. **Vídeo não analisado.** Sem a análise de voz de um vídeo, a música da sequência toca sem abaixar no trecho dos clipes dele. A seção da música avisa o nome do vídeo na prévia, e a exportação continua recusando (item 18 do ADR 0025). O aviso antecipado na seção é uma entrega da Sprint 15, mas o texto já entra aqui para a prévia não fingir um ducking que não existe.

### Palco por elemento

3. **Um palco para cada um dos dois `<video>`.** O motor continua com os dois elementos alternados (ADR 0025, item 12). Cada elemento ganha um palco com:
   - a imagem;
   - a tela da cor;
   - a camada de legendas.
   O palco aparece e some junto com o seu elemento, na mesma troca de opacidade. As camadas do clipe que entra são carregadas quando o motor estaciona o elemento nele, antes da emenda. Assim a troca não espera nada.
   - O elemento só conta como estacionado (`ready`) quando as camadas do palco também estão prontas:
     - o worker confirmou a cena do clipe;
     - a tabela da cor foi carregada;
     - a voz chegou ao `canplay` na entrada.
   - Sem isso, a emenda acontece como no controle sem espera: carrega primeiro e depois troca.
4. **Geometria.** A caixa de cada palco é o formato de saída do vídeo do clipe, encaixado no formato da sequência e centrado, sem cortar: a mesma conta do `fit_filter` da exportação (escala para caber e barras). Dentro dela valem o transform CSS das janelas e a tela da cor do player de um vídeo. Essa parte sai do `Player.tsx` para um módulo comum, usado pelos dois players. O player de um vídeo não muda de comportamento.
5. **Legendas.** Uma `CaptionLayer` por palco, com a cena do clipe que o palco tem. São dois workers no máximo, como dois vídeos lado a lado. `show(mediaTime)` recebe o tempo da fonte do clipe e converte pelos quadros mantidos do clipe.

### Som

6. **Voz tratada.** Um `<audio>` por palco, com a voz do vídeo do clipe e a mesma correção de deriva do player de um vídeo. Essa correção também sai para um módulo comum. O som do proxy do palco fica mudo enquanto a voz toca. "Antes/Depois" troca qual dos dois fica mudo, nos dois palcos.
   - A voz do palco que entra é estacionada na entrada do clipe, como o vídeo, e começa a tocar junto com ele.
   - Antes do código da voz, o S14-T04 mede, numa prova, a distância entre a voz e a imagem do 3º quadro em diante depois de começar a tocar.
     - A correção de deriva de hoje começa uns 50 ms atrasada, deixa ± 15 ms quieto e alcança no máximo 5 % por segundo.
     - Se a prova der mais de 1 quadro, a voz que entra passa a ser adiantada pelo atraso medido no início, antes de medir o S14-A4.
     - O resultado e o ajuste escolhido vão para uma nota neste item, antes da medição.
   - **Nota da prova (2026-12-18, antes do código da voz).**
     - A prova é `apps/desktop/e2e/voice-sync.spec.ts`, rodada de propósito com `SPIKE=1`; o resultado está em `logs/s14-voice-spike.json`.
     - A montagem: um vídeo de 30 fps e uma voz em WAV, os dois estacionados na entrada e postos para tocar juntos, como no palco que espera. São 73 amostras do 3º quadro em diante, 4 passadas por variante, no Chromium do Playwright.
     - **A correção de hoje, sem adiantar** (mira o `currentTime` do vídeo): a voz começa de 34 a 47 ms atrasada, a mediana fica entre 26 e 30 ms e o pior entre 76 e 82 ms. Só 58 % das amostras ficam a até 1 quadro. Passa de 1 quadro: o ajuste é necessário.
     - **Adiantar 50 ms, mirando o `currentTime`:** 81 % a 82 %. A correção puxa a voz para uns 30 ms atrás do quadro, porque o `currentTime` do vídeo, lido no callback do quadro, não é o tempo do quadro apresentado.
     - **Mirar o `mediaTime` do quadro, sem adiantar:** 52 % a 59 %. O atraso da partida domina.
     - **Adiantar 50 ms e mirar o `mediaTime` do quadro:** 100 % nas 4 passadas, com a mediana entre 8 e 9 ms e o pior entre 17 e 18 ms.
     - **Ajuste escolhido:** a voz do palco começa 50 ms à frente da imagem, e a correção de deriva do palco mira o `mediaTime` do quadro apresentado. O resto da correção não muda: média de 10 quadros, ± 15 ms quieto, até 5 % por segundo, e uma busca acima de 250 ms.
     - O módulo comum recebe o alvo e o adiantamento como parâmetros. O player de um vídeo continua com os valores de hoje (`currentTime`, sem adiantar), como diz o item 4: o comportamento dele não muda nesta sprint.
     - **Quando a voz é gerada.** A voz tratada só existe depois de gerada, e hoje isso acontece quando a cadeia muda ou quando o usuário pede no painel. A prévia da sequência marca os clipes cujo vídeo tem cadeia e ainda não tem a voz pronta. O app pede a geração uma vez por vídeo, como tarefa cancelável com progresso. Enquanto ela não fica pronta, o palco toca o som do proxy. Quando fica pronta, a prévia é lida de novo.
   - **Nota da sonda do app (2026-12-18, S14-T06).** A prova acima rodou no Chromium do Playwright, sem cortes. No WebView2 do app, a sonda do S14-A2 e do S14-A4, com 51 clipes e um corte em cada um, mediu valores diferentes:
     - a partida da voz custa 25 ms, e não de 34 a 47 ms. Com 50 ms à frente, a voz ficava 25 ms adiantada depois de cada partida;
     - o seek da voz no pulo de um corte, sem adiantar, também custa 25 ms. Porém o quadro em que a imagem pousa depois do pulo aparece cedo e fica na tela por dois quadros. (Leitura revista no 3º ciclo da auditoria, item 13: esse "aparece cedo" vem do `expectedDisplayTime` do quadro do pulo, que é o `presentationTime` dele e não o instante na tela. O instante real fica entre o callback e 1 refresh depois.) Com 25 ms à frente nesse seek, a voz ficava de 37 a 42 ms adiantada nesse quadro;
     - toda troca de velocidade da voz tirava uns 20 ms do `currentTime` por 4 quadros, e depois devolvia. Com a zona quieta de 15 ms, essas trocas faziam mais mal que bem.
     - **Valores adotados para os palcos (`STAGE_FOLLOW`):** 25 ms à frente na partida, 12 ms à frente no seek com a imagem tocando, e 25 ms de zona quieta. Continua mirando o `mediaTime` do quadro. Com eles, 663 amostras de 663 ficaram a até 1 quadro, com o pior em 32 ms.
     - O player de um vídeo continua com os valores de antes (`PLAYER_FOLLOW`), e um teste de unidade garante isso.
7. **Efeitos sonoros.** O `EffectsPreview` de hoje toca os efeitos do clipe na tela, pelo tempo da fonte, e é reiniciado na emenda com os efeitos do clipe que entra.
8. **Música da sequência.** Um `MusicPreview` conduzido pelo tempo da sequência (`sequencePlayhead`), com o ganho das regiões do item 1.
   - **Nota da sonda do app (2026-12-18, S14-T06).** Medido no WebView2 do app:
     - uma peça de música começa uns 33 ms atrasada;
     - toda troca de velocidade com o tom preservado (o esticamento de tempo do Chromium) tirava de 20 a 60 ms do `currentTime` do elemento;
     - todo pulo da imagem num corte custa uns 16 ms à música, mesmo sem tocar no elemento dela. O relógio do `AudioContext` acompanha o relógio de parede a ± 8 ms, então a saída de áudio não para. É o elemento que perde tempo.
     - Com a zona quieta de 40 ms, as perdas se acumulavam até a correção, e a correção afundava mais o atraso.
     - **Valores da sequência com o elemento (`SEQUENCE_MUSIC`, substituídos depois pela música por Web Audio, item 13):** 33 ms à frente na partida, 15 ms de zona quieta e `preservesPitch = false`. A correção vira reamostragem, de até 5 % por um instante, o que muda o tom em menos de 1 semitom enquanto dura.
     - O player de um vídeo continua com os valores de antes (`PLAYER_MUSIC`), e um teste de unidade garante isso.
   - **Rodadas da sonda do S14-A4 com o elemento (T06 e 1º ciclo da auditoria, 2026-12-18).** Cada rodada usa os 51 clipes da sonda do S14-A2. A contagem abaixo é a do xtask (`sound_shares`), refeita pelo `scripts/s14-a4-analise.py` corrigido: toda amostra a partir do 3º quadro conta, e o som parado conta como fora. Os números que a primeira versão deste item trazia (denominador 545, "ganho nas duas rodadas") vinham de um script que pulava as amostras paradas. Estavam errados, e a auditoria apontou isso.

     | Rodada | Música da sequência | Música a até 1 quadro | Clipes abaixo de 95 % | Voz a até 1 quadro | Cópia da sonda |
     |---|---|---|---|---|---|
     | r1 | pré-carregada, partida por relógio 100 ms antes | 502 de 546 | 16 | 661 de 663 | `logs/s14-a4-r1.json` |
     | r2 | sem pré-carga: 33 ms à frente, zona quieta de 15 ms | 530 de 546 | 8 | 657 de 663 | `logs/s14-a4-r2.json` |
     | r3 | média de 6 quadros, correção até 3 ms, 50 ms à frente | 533 de 546 | 6 | 663 de 663 | `logs/s14-a4-r3.json` |
     | r4 | a de r3, com 6 de velocidade por segundo de deriva | 494 de 546 | 14 | 662 de 663 | `logs/s14-a4-r4.json` |
     | r5 | a de r3, de novo | 536 de 546 | 7 | 661 de 663 | `logs/s14-a4-r5.json` |
     | final | a de r3 | 528 de 546 | 6 | 662 de 663 | `logs/s14-a4-final.json` |
     | auditoria | a de r3 | 506 de 546 | 9 | 662 de 663 | `logs/s14-a4-auditoria.json` |

     - A pré-carga (`1af72b2`) piorou e foi revertida (`f6caec9`). A média de 6 quadros (`fff2d6b`) ficou dentro do ruído entre rodadas, de 506 a 536, e também foi revertida (`7ef6ebc`). A correção mais forte (r4) piorou.
     - **Em toda rodada algum clipe falha.** Com 8 a 18 amostras por clipe, 95 % quer dizer nenhuma falta no clipe. As faltas não são só dos clipes de 25 fps: o clipe 9 (30 fps, começo do trecho de música) falha em todas, e os clipes 26, 41, 47 e 48, de 30 fps, também falham. A explicação "quase tudo é de 25 fps" da primeira versão vinha da contagem errada.
     - Esse caminho terminou com a música por Web Audio (esclarecimentos do item 13 e resultado abaixo, em "Resultado do 2º ciclo").

### Controles

9. **O que volta a valer no modo sequência:**
   - "Antes/Depois" da voz (item 6);
   - a área segura das legendas, desenhada sobre o formato da sequência;
   - "Mostrar o quadro inteiro", que tira o enquadramento e a cor dos dois palcos.
   A dica `player.sequence.previewOnly` sai desses controles. O aviso da música e das sobreposições de cada vídeo, que ficam fora da sequência, continua até a Sprint 15.

   **Nota da implementação (S14-T05):** "Mostrar o quadro inteiro" tira só a janela: a cor continua, como no player de um vídeo (`playerFrameOf`, de `frame/stage.ts`, é o mesmo nos dois). Tirar também a cor faria o mesmo controle mostrar coisas diferentes em cada player, e o quadro inteiro serve para ver o que a janela corta, não a cor. O e2e `sequence-stage.spec.ts` confere o quadro inteiro com a cor no primeiro clipe. A área segura é desenhada sobre a caixa do formato da sequência, a mesma em que os palcos se encaixam.

### Relógio da sequência (S14-T06, antes das sondas)

9a. **Qual relógio vale.**
   - **Medido.** Projeto das sondas do S14-A2: 51 clipes que alternam vídeos de 30, 25 e 30 fps, com um corte de 4 quadros dentro de cada. A sequência é de 30 fps. A prévia começa cada clipe no microssegundo do `SequenceMap`, e a exportação no quadro em que o segmento dele começa no arquivo (quadros acumulados, ADR 0025, item 18). A diferença cresce clipe a clipe até 3,4 quadros (`logs/accept-s14-clock.log`). Cada clipe de 25 fps dura um pedaço de quadro a mais na prévia do que os quadros inteiros que a exportação dá a ele.
   - **Decisão: vale o relógio da exportação**, como o ADR 0025 já fixou para a exportação.
     - O que é preso ao clipe não muda: legenda, voz, cor e efeitos seguem o tempo do clipe, iguais nos dois lados.
     - O que é posto no tempo da sequência, a música e o ducking, segue na prévia o tempo da exportação do quadro na tela: o início do segmento do clipe mais o tempo dentro do clipe.
     - A música vem deslocada como a exportação a desloca (com o clipe em que cai), e as regiões de ducking vêm da fala no tempo da exportação. A mesma função da biblioteca serve a prévia e a exportação.
   - **Por que não o contrário.** Mudar a exportação para o microssegundo da timeline obrigaria cada segmento a ganhar ou perder um quadro, refazendo o S13-A2. O player também não consegue encurtar um quadro do vídeo. A imagem da prévia continua no tempo real dos quadros de cada clipe, e a diferença dela para a exportação fica abaixo de 1 quadro em cada emenda, sem somar no que se ouve contra a imagem: a música é levada ao tempo da exportação a cada quadro.
   - O playhead e a timeline continuam no tempo do `SequenceMap`.
   - **Métrica auxiliar S14-relógio:** em todo clipe, o início usado pela prévia para a música é o início do segmento na exportação, contado pelo `xtask` com os quadros mantidos dos clipes anteriores. A diferença da timeline fica registrada.
     - Tolerância de 1 µs: a biblioteca conta em inteiros e o `xtask` em ponto flutuante.
     - Controle: a mesma conta com a posição de cada clipe na timeline precisa reprovar.
   - **O que isso muda nas regras de medição abaixo**, escrito antes de medir para que nenhum critério afrouxe em silêncio:
     - Itens 10 e 12 (S14-A1, S14-A3): o quadro da exportação de um quadro da prévia é achado pelo clipe e pelo quadro de saída dentro dele: os quadros mantidos dos clipes anteriores mais o quadro no clipe. Nunca pelo tempo da sequência vezes a taxa, que num clipe de 25 fps pode cair no quadro vizinho e reprovar uma prévia certa.
     - Item 13 (S14-A4): a posição esperada da música é o tempo da exportação do quadro na tela (o início do segmento do clipe mais o tempo dentro dele). Contra o tempo do `SequenceMap`, os últimos clipes reprovariam por até 3,4 quadros.
   - Se a exportação receber outra taxa de quadros que a da sequência, o relógio da prévia continua sendo o da taxa da sequência. A prévia mostra o caso comum, e essa diferença fica abaixo de 1 quadro por emenda.

## Regras de medição (fixadas antes de medir)

10. **S14-A1 [M], legendas (regra do S4-A1).**
    - Sonda do app `PARECEREDIT_PROBE_SEQUENCE`, no modo `captions` (o nome `PARECEREDIT_PROBE_SEQUENCE_CAPTIONS` da primeira versão deste item não foi usado). Ela monta uma sequência de 3 clipes de 3 fixtures com legendas, com uma emenda entre taxas diferentes (30 e 25 fps) e cortes dentro dos clipes.
    - 20 quadros amostrados: os dois lados de cada uma das 2 emendas (4 quadros) e 16 espalhados pelos clipes. Para cada quadro, a sonda posiciona o player da sequência e devolve o `capture()` da camada do palco na tela e o `atUs` que ela desenhou.
    - O `xtask` exporta a mesma sequência e decodifica os quadros correspondentes.
    - Para a comparação de pixels ser possível, os 3 vídeos têm o mesmo tamanho de saída do formato da sequência (1280 × 720). Assim o encaixe da exportação não muda a escala. O encaixe com barras é medido no S14-A3.
    - Passa quando:
      - a pior diferença é de até 0,5 % do quadro, com a tolerância por canal do S4-A1;
      - todo `atUs` é o começo do quadro esperado, no tempo do clipe.
    - Controle: comparado com o quadro anterior da exportação, todo quadro com legenda diferente precisa reprovar.
    - **Esclarecimento (medido na T06, antes de mudar a regra).** O S4-A1 usava uma fonte cinza lisa. Aqui a imagem é a das fixtures, que têm ruído. Para tirar a imagem da comparação, a captura da camada é posta sobre o mesmo quadro de uma segunda exportação, sem legendas. Na qualidade padrão, as duas codificações H.264 do mesmo quadro diferem acima da tolerância em 1,08 % dos pixels, longe das legendas. Esse chão de ruído passa do limite de 0,5 % sozinho. Com qualidade constante 4, ele ficou igual (1,065 %): nenhum codificador do app (NVENC, QSV, AMF, Media Foundation, OpenH264) grava sem perdas. Fora do recorte da camada, a camada não desenha nada, e ali a comparação só mede a compressão da imagem. Por isso, dentro do recorte que a captura devolve, a conta segue a regra do S4-A1: a camada sobre o quadro sem legendas, contra o quadro com elas, tolerância 32. Fora do recorte, um pixel conta quando as exportações com e sem legendas diferem mais de 127 níveis. Isso só acontece onde a exportação queimou uma legenda que a prévia não desenhou. A fração é sempre sobre o quadro inteiro, como no S4-A1. O limite não muda. Mudaram, sim, a tolerância fora do recorte (de 32 para 127) e o critério do controle (abaixo). A frase da primeira versão, "o limite, a tolerância e o controle não mudam", estava errada. A suposição de que um quadro em que a prévia não desenhou nada (recorte 0 × 0) ainda reprova também não valia: o 1º ciclo da auditoria a derrubou (abaixo). Medido nos 20 quadros: a maior diferença fora do recorte foi de 98 a 129 níveis por quadro. Nos 4 quadros de recorte vazio, ela ficou entre 109 e 118, então a exportação também não tinha legenda. Os poucos pixels de 128 e 129 entram na conta e não mudam o resultado na terceira casa. O controle escolhe os quadros "com legenda diferente do anterior" dentro do mesmo recorte, pelo mesmo nível de 127. Pelo quadro inteiro, o ruído marcava todo quadro como mudado, e o controle cobrava reprovação de quadros em que a legenda não mudou.
    - **Esclarecimento do 1º ciclo da auditoria (gravado antes da rodada que o usa).** A auditoria mediu, nas exportações com e sem legendas, 23 de 459 quadros com legenda queimada (2 a 4 % dos pixels acima de 32) em que menos de 0,04 % dos pixels passam de 127. São os quadros de entrada da animação. Neles, uma prévia que não desenhasse nada passaria. O nível 127 sai da conta:
      - dentro do recorte da captura, a conta não muda (a camada sobre o quadro sem legendas, tolerância 32);
      - fora do recorte, um pixel conta quando o motor nativo de legendas, o mesmo da exportação (invariante 5), desenha a legenda daquele quadro nele, e as exportações com e sem legendas diferem mais que a tolerância de 32 do S4-A1. Onde o motor nativo não desenha nada, só há ruído de codificação, e nada conta;
      - **controle novo, `S14-A1-controle-vazio`:** em cada um dos 20 quadros em que o motor nativo desenha legenda, uma captura vazia precisa reprovar;
      - o controle do quadro anterior passa a escolher os quadros em que a máscara do motor nativo muda do quadro anterior para este (mais de 0,5 % dos pixels). Na emenda, o quadro anterior é o último do clipe de antes, com a cena dele.
    - **Bug achado pela medida.** Depois de um seek, e no quadro de entrada de cada emenda, o palco desenhava as camadas no tempo do seek, que fica no meio do quadro. Num clipe de 30 fps, a legenda mostrava a do quadro seguinte. Agora o palco desenha para o começo do quadro na tela (`frameStartSeconds`), como a reprodução já fazia.
11. **S14-A2 [M], passagens e pulos.**
    - A sonda do S13-A1 (`PARECEREDIT_PROBE_SEQUENCE`) passa a montar os palcos com todas as camadas ligadas: legendas, voz e cor. A regra de julgamento é a mesma (`judge_passages`: pelo menos 50 emendas, 0 quadros errados, pelo menos 95 % com atraso de até 1 quadro). O controle sem espera continua só registrado.
    - Os clipes da sonda passam a ter cortes dentro deles. Os pulos são medidos pelo `measureJumps` e julgados pela regra do S2-previa-pulos: 0 quadros errados e pelo menos 95 % dentro de ± 1 quadro.
    - **Troca das camadas.** A cada quadro apresentado do palco na tela, a sonda registra três números do clipe:
      - o da cena que o worker de legendas desenhou;
      - o da tabela de cor na tela da cor;
      - o da voz que toca.
      Passa só com 0 quadros em que um desses é diferente do clipe da imagem. Assim, uma legenda, uma cor ou uma voz do clipe anterior que fica 1 ou 2 quadros depois da emenda reprova.
    - **Esclarecimento (medido na T06, antes de mudar o código do motor).** A sonda do projeto alterna 3 vídeos em 2 elementos. Por isso, cada carga de espera troca o `src` do elemento escondido. Ao carregar, esse elemento apresenta o quadro 0 do vídeo novo antes do seek até a entrada, e o gancho da sonda marca esse quadro com o clipe que vem. A sonda do S13 nunca trocava o `src` e não via isso. Nas emendas reprovadas da primeira rodada, o "quadro depois" foi sempre esse quadro 0 (`afterUs` 0), uns 2 quadros antes da emenda. Um quadro que ninguém vê não faz parte da passagem. A sonda grava em cada quadro se o elemento era o da tela naquele momento (`shown`), e o `measureSeams` deixa de fora os quadros com `shown: false`. Um teste de unidade garante que o mesmo quadro contado como visto reprova. O `judge_passages` e a regra do S13 não mudam, e os quadros da S13 (sem o campo) contam como vistos.
    - **Esclarecimento do 1º ciclo da auditoria (gravado antes da rodada que o usa).** A auditoria achou três falhas na contagem das camadas, que a tornavam mais fraca do que este item diz:
      - uma cor ou uma voz que falhavam ao carregar marcavam o clipe mesmo assim;
      - o palco "na tela" era o elemento que o motor chama de ativo, não o que a opacidade mostra;
      - nenhum controle provava que a conta reprovaria.

      Agora:
      - uma camada que falha recebe a marca `FAILED_LAYER` (−2), que nunca é o clipe da imagem, e o quadro conta como errado. Isso vale para a cor, para a carga da voz, para o seek dela e para o buffer da entrada;
      - cada amostra grava a opacidade dos dois palcos. O quadro conta como errado quando o palco dele está com opacidade 0 ou o outro não está;
      - **controle `S14-A2-camadas-controle`:** na rodada sem espera, que já existe e é só registrada, a voz do clipe 10 recebe um endereço que não existe. Os quadros desse clipe precisam contar como errados (pelo menos 1). A rodada com espera, a que vale para o S14-A2 e o S14-A4, não muda.
12. **S14-A3 [M], cor e enquadramento (regra do S9-A3).** O S9-A3 compara o shader da prévia com a exportação sobre o mesmo quadro decodificado. Ele não compara o decodificador do WebView, que difere do FFmpeg até 4 % (pendência da Sprint 9). Aqui vale o mesmo, por clipe de uma sequência de 3:
    - um vídeo 9:16 enquadrado numa sequência 16:9, com barras;
    - um com zoom de ênfase;
    - um com LUT e ajustes.
    O `xtask` exporta a sequência e decodifica 3 quadros de cada clipe.
    - A sonda usa o próprio palco da página: o mesmo componente, com o mesmo transform CSS e a mesma tela da cor.
    - A única troca é a entrada da tela da cor: no lugar do `<video>`, o quadro sem perdas da fonte, decodificado pelo FFmpeg. É o que o S9-A3 faz para tirar o decodificador do WebView da medida. Num clipe sem cor, a tela da cor desenha a tabela identidade.
    - A imagem é capturada da página: o Playwright tira a foto do palco com `devicePixelRatio` 1, numa janela em que o formato da sequência ocupa o tamanho exato da exportação.
    - Com isso, a medida vê o que a página mostra, não uma cópia da conta.
    - A ordem é a mesma nos dois lados: a cor vem antes da escala (na exportação, a LUT entra antes da escala bicúbica do `fit_filter`; na prévia, a tela da cor é desenhada e depois escalada pelo CSS). A diferença dos filtros de escala é parte da medida.
    - Passa quando a diferença absoluta média é de até 1 % de 255 em todos os quadros.
    - Controles: a LUT do clipe vizinho e a geometria deslocada de 2 pixels precisam passar de 1 %.
    - **Esclarecimento (medido na T06 com o FFmpeg, antes de montar a medida).** Cada quadro de 1280 × 720 foi codificado como a exportação codifica (NVENC, qualidade 20), contra a mesma conta sem perdas, com escala bilinear no lugar do CSS:
      - Na fixture girada (a única vertical), o codec sozinho dá 0,41 a 0,49 % no quadro inteiro, e 1,16 a 1,41 % dentro da imagem do clipe. Com as barras em 68 % do quadro, a imagem deslocada 2 px dá só 0,75 a 0,91 % no quadro inteiro. Com essa fixture, o controle de geometria não reprova, e a medida dentro da imagem reprova por causa do codec.
      - Na fixture 16:9 com o formato 9:16 do app (o enquadramento que o usuário usa para pôr um vídeo vertical numa sequência 16:9): 0,60 a 0,62 % dentro da imagem, e 1,55 a 1,61 % com o deslocamento de 2 px.
      - Na fixture 16:9 com zoom de 1,25: 0,60 a 0,73 % no quadro, e 1,37 a 1,53 % com o deslocamento.
    - Por isso:
      - o clipe com barras é a fixture 16:9 com o formato 9:16;
      - cada quadro é medido em duas regiões, a imagem do clipe e as barras, e as duas precisam ficar em até 1 %. Isso é mais rígido que o quadro inteiro, onde as barras diluem o erro da imagem. Os controles são medidos na imagem do clipe;
      - os 3 vídeos são de 30 fps, como a sequência. Assim o quadro da fonte de cada quadro da exportação é o mesmo, sem a conversão de taxa, que o S14-A1 já cobre.
    - **Bug achado pela medida (exportação da sequência, desde a Sprint 13, v2.1.0 incluída).** A primeira exportação do projeto da medida falhou: "segment 2 cannot be joined by copy", com só o hash do extradata diferente. A cadeia de cor marca os pixels como BT.709 de faixa limitada, e o codificador grava essa marca no SPS. Um clipe com cor não emendava com um clipe de fonte sem marca, então **uma sequência com cor em alguns clipes e não em outros não exportava**. O item 14 do ADR 0025 fixou os parâmetros iguais em todo segmento, mas não a descrição da cor.
      - Primeira tentativa, descartada antes do commit: marcar todo segmento como BT.709. Medido: a sobreposição das legendas converte o RGBA com BT.601 quando a fonte não tem marca (um vermelho 224, 16, 32 volta 223, 15, 31 lido como BT.601 e 241, 37, 29 lido como BT.709). Marcar BT.709 mudaria a cor das legendas queimadas em toda sequência.
      - Correção adotada: todo segmento sai com a descrição de cor da sua fonte (`setparams`), ou `unknown` quando a fonte não diz nada; uma fonte HDR sai em BT.709, como o mapeamento de tom já faz. A cadeia de cor mantém a matriz e a faixa da fonte, então essa descrição é a dos seus pixels. Clipes com e sem cor da mesma fonte, ou de fontes sem marca, emendam como na v2.1.0 emendavam os sem cor.
      - Pendência registrada: fontes com descrições diferentes (por exemplo, um celular marcado BT.709 e uma gravação de tela sem marca) continuam sem emenda por cópia, com a mensagem de erro de antes. Resolver exige converter tudo para um espaço só, legendas incluídas, e fica para uma sprint própria.
      - Teste de exportação real: um clipe com cor e outro sem. Ele reprova sem a correção, com o mesmo erro.
    - **Leitura dos quadros (medido na T06).** O FFmpeg lê uma fonte sem marca como BT.601, e a cadeia de cor do app a lê como BT.709. Lidos pelo FFmpeg, a fonte e a exportação de um clipe com LUT não usavam a mesma conta. A medida lê os quadros da fonte e os da exportação como BT.709 de faixa limitada, a leitura da cadeia de cor. O palco recebe o quadro assim lido.
    - **Imprecisão da prévia achada pela medida.** O palco encaixava o clipe pelo aspecto exato: 9:16 dava 405 px a partir de 437,5. A exportação tem 406 px a partir de 436, porque o `pad` arredonda o deslocamento para baixo até par. Esse meio pixel borrava cada quadro do clipe 9:16 (2,7 % de diferença). O palco agora encaixa o clipe pelo tamanho de saída dele, com as mesmas regras de arredondamento do `fit_filter` (`exportFitBox`).
13. **S14-A4 [M], som junto da imagem.**
    - Na sonda do item 11, a cada quadro apresentado, a sonda registra a posição do `<audio>` da voz do palco na tela, comparada com o tempo da fonte do quadro. Registra também a posição da música da sequência, comparada com o tempo da sequência do quadro.
    - Contam as amostras a partir do 3º quadro de cada clipe, depois de cada emenda.
    - Passa quando, em todo clipe, pelo menos 95 % das amostras da voz e da música estão a até 1 quadro (1/30 s) do esperado.
    - Controle: a mesma conta com o esperado deslocado de 100 ms precisa reprovar. O deslocamento é no esperado, não na voz: um salto na voz seria puxado de volta pela correção.
    - É a posição do elemento, não o som que sai da placa. É o mesmo limite da medida da voz na prévia de um vídeo.
    - **Contagem.** Cada clipe tem de 8 a 18 amostras a partir do 3º quadro. Então "pelo menos 95 % em todo clipe" quer dizer nenhuma amostra fora de 1 quadro em nenhum clipe. Uma amostra com o som parado conta como fora (`sound_shares`).
    - **Esclarecimento do 1º ciclo da auditoria (gravado antes da rodada que o usa).** A música da sequência deixa de ser um `<audio>` corrigido e passa a tocar por Web Audio. Cada trecho é um `AudioBufferSourceNode` com o arquivo decodificado, agendado no relógio do `AudioContext` (`start(quando, posição)`). O item 8 mediu que esse relógio acompanha o de parede a ± 8 ms; o elemento era o que perdia tempo. Sem elemento, a posição da música passa a ser medida assim:
      - a sonda pega o tempo do contexto em que o quadro aparece na tela: `getOutputTimestamp()`, chamado por ela mesma, mais o `expectedDisplayTime` do quadro;
      - a posição ouvida é a do trecho agendado nesse instante: posição de início + (tempo − quando) × velocidade;
      - antes do início agendado, ou sem trecho, a amostra conta como som parado.
      
      - **Esclarecimento depois da 1ª rodada (`logs/s14-a4-w1.json`, gravado antes da 2ª).** Ela mostrou dois defeitos, um da medida e um do código:
        - no quadro do pulo de um corte, o `expectedDisplayTime` vem até 16 ms antes do próprio callback, e antes do quadro anterior. Por exemplo, no clipe 11 o quadro 8,500 s esperava 19 702,2 ms, e o 8,333 s esperava 19 712,4 ms. Um quadro não aparece antes de ser entregue. Nesse caso, a sonda e a música usam o instante do callback (`now` do `requestVideoFrameCallback`), o mais cedo possível. Quando o quadro só aparece no refresh seguinte, isso põe a música até 1 refresh adiantada contra ele;
        - quando a música é posta de volta, o trecho velho continua tocando até o novo começar. A sonda passa a ler o último trecho agendado que já começou no instante ouvido, e não só o mais novo;
        - a música só é posta de volta com o desvio em 2 quadros seguidos. Um desvio de 1 quadro só, como o do pulo, não move mais nada.
      
      - **Esclarecimento depois da 3ª rodada (`logs/s14-a4-w3.json`, gravado antes da 4ª).** A 2ª rodada não mediu a regra acima: o `SequencePlayer` não repassava o tempo do callback para a sonda. A 3ª mediu, e cada quadro passou a gravar `callbackTime`. Nela, 16 das 19 faltas da música são o quadro do pulo de um corte, com −33 a −37 ms. Outra falta é o 1º quadro de um trecho, que veio antes do início agendado e contou como som parado. Duas mudanças valem a partir da 4ª rodada:
        - **No código:** um trecho começa 8 ms antes do seu 1º quadro. A regra do pulo não muda: o quadro do pulo continua medido pelo callback, e as faltas dele ficam como estão.
        - **Linha de base (só para desenvolvimento, como `PARECEREDIT_ACCEPT_ONLY`):** com `PARECEREDIT_S14_SO_30`, a mesma sequência troca o vídeo de 25 fps por `fala-duas-faixas.mp4`, de 30 fps e com o mesmo tamanho e a mesma duração. Ela separa o que é da cadência de 25 fps numa tela de 60 Hz. A medida é a mesma, e o accept de registro nunca liga essa troca.
        - A rodada do player de um vídeo só a 25 fps fica **não medida**: a sonda dele não mede a música.
      
      A primeira versão desta frase dizia que a medida era "mais estrita que a do elemento", porque a latência de saída "entra na conta". Estava errada, como apontou o 2º ciclo da auditoria: a música agenda e a sonda mede com o mesmo `max()` e o mesmo `contextAt`, então um erro do navegador no `getOutputTimestamp()` se cancela. A métrica mede o agendamento da música contra o relógio de saída **como o navegador o informa**, na hora em que cada quadro aparece. A voz continua medida pelo elemento, como antes. Uma medida acústica (o som que sai de fato da placa) fica **não medida**.
    - **Resultado do 2º ciclo (2026-12-18, sobre `b587040`, cópias da sonda em `logs/s14-a4-f1..f5.json` e `logs/s14-a4-b30-1..2.json`, logs `logs/accept-s14-a4-*.log`).** A contagem é a do xtask, e a nota do S14-A4 agora lista cada falta.

      | Rodadas | Música a até 1 quadro (mín / mediana / máx) | Clipes abaixo de 95 % | Voz a até 1 quadro | Faltas da música no quadro do pulo / paradas / outras |
      |---|---|---|---|---|
      | f1 a f5, a sequência da sonda | 523 / 526 / 528 de 546 | 17 / 20 / 20 | 659 / 662 / 663 de 663 | 17 a 20 / 0 / 0 a 3 |
      | b30-1 e b30-2, só 30 fps | 512 e 509 de 546 | 34 e 34 | 663 e 661 de 663 | 34 / 0 / 0 e 3 |

      O S14-A4 **reprova em todas as rodadas**. Cada causa, separada:
      - **A, a partida do trecho** (o clipe 9 falhava em toda rodada com o elemento): resolvida. São 0 amostras paradas nas 7 rodadas.
      - **B, o acúmulo depois das emendas** (+35 a +70 ms sustentados com o elemento a 0,95 de velocidade): resolvida. Não há mais desvio sustentado. No quadro seguinte a um pulo, a música fica de −18 a +14 ms.
      - **C, a cadência de 25 fps num monitor de 60 Hz:** não é o que reprova a música. A sequência só de 30 fps tem mais clipes reprovados (34) que a mista (17 a 20).
      - **D, o quadro do pulo de um corte, a causa que sobra.** Em toda rodada há 42 quadros de pulo com amostra de música. Neles, o `expectedDisplayTime` vem antes do callback, e o callback (a regra do esclarecimento acima) cai no mesmo instante em que o quadro anterior apareceu (mediana 0,0 ms, de −0,4 a +16,9 ms). Assim, a medida põe o quadro do pulo na tela junto com o quadro anterior, 1 quadro do clipe adiantado por construção: −33,3 a −34,1 ms a 30 fps e −36,6 a −37,6 ms a 25 fps, logo acima do limite de 33,3 ms. O instante real em que esse quadro aparece o WebView2 não informa.
      - **O que sobra fora disso:** de 0 a 3 amostras de música por rodada, de +33 a +43 ms, com a música adiantada depois de um quadro segurado (clipes 10, 25, 42 e 47). Na voz, de 0 a 4 por rodada, de +34 a +42 ms, quase sempre no clipe 22 (25 fps).
      - **Proposta de critério novo do 2º ciclo (não aplicada, substituída abaixo):** o quadro do pulo sairia da conta. A contagem desta linha, "só 2 das 7 rodadas", estava errada contra a proposta: contando a rodada de registro, eram 3 das 8 (f5, registro e b30-1). O 2º ciclo da auditoria a reprovou, porque "o WebView2 não informa" não tinha sido testado.
    - **Esclarecimento do 3º ciclo da auditoria (gravado antes das rodadas que o usam).**
      - **O quadro do pulo, medido** (`logs/s14-a4-d1.json`, rodada de diagnóstico sobre código ainda não commitado, que grava `presentationTime` e `presentedFrames`). Nos 51 quadros de pulo:
        - o `expectedDisplayTime` é igual ao `presentationTime` em todos. O navegador não dá, para esse quadro, a previsão de refresh que dá aos outros;
        - o `presentedFrames` sobe de 1 em 1 em todos: nenhum quadro deixou de ser entregue;
        - em 48 dos 51, o quadro do pulo foi entregue no mesmo instante (até 0,4 ms) que o esperado do quadro anterior, ou antes dele. Só 23 são estritamente antes.
        
        O instante na tela fica então limitado a 1 refresh: no mais cedo, o primeiro refresh a partir do callback (onde a sonda o põe hoje); no mais tarde, 1 refresh depois. O refresh é medido nos outros quadros (`expectedDisplayTime` − callback, mediana 16,7 ms). Nas rodadas f1 a f5, registro e b30, a música fica fora de 1 quadro em 17 a 34 quadros de pulo na ponta cedo, e em 0 na ponta tardia. O limite de 1/30 s cai dentro da faixa, e a medida não decide de que lado está o quadro.
      - **O item 6, conciliado:** o "aparece cedo e fica por dois quadros" é uma leitura possível dos mesmos dados (a ponta cedo), e não uma medida do instante na tela.
      - **As faltas da voz:** nas 8 rodadas, todas as 11 faltas caem em quadros cujo callback rodou atrasado, a menos de 8 ms do quadro aparecer, em vez de 1 refresh antes. São 22 % das amostras. A voz é lida no callback, e o callback atrasado a lê 1 refresh mais tarde no mesmo quadro. No clipe 22, que fica de +20 a +27 ms nos quadros normais, esse refresh a mais passa de 33 ms. Medir a voz no instante em que o quadro aparece somaria 1 refresh a todo quadro normal e pioraria o clipe 22: isso muda a referência, não o tremor. A regra da voz não muda.
      - **As outras faltas da música:** cada uma vem depois de uma imagem segurada (56,8 ou 66,8 ms entre dois quadros a 30 fps, 100 ms a 25 fps). A música segue, fica de +33 a +43 ms por uns 3 quadros e só é posta de volta depois de 2 quadros fora. É um desvio real da imagem, e a sonda passa a anotar a latência de saída do contexto (`baseLatency`, `outputLatency`).
      - **A medida nova, só diagnóstico:** a métrica `S14-A4-pulo` relata, em cada rodada, os quadros de pulo fora nas duas pontas, as faltas da voz pelo atraso do callback e a conta pela proposta abaixo. Ela não reprova. O S14-A4 continua com a regra de hoje, e com ela continua reprovando.
      - **Proposta de critério novo do 3º ciclo (só se a auditoria a aceitar, num ADR de ressalva):** um quadro de pulo conta como falta só se a música estiver fora de 1 quadro nas duas pontas, e é relatado à parte quando a faixa atravessa o limite. Os demais quadros e a voz ficam na regra de hoje. Recontadas assim, sobre os dados salvos, com voz e música separadas e ≥ 95 % por clipe: passam f5, registro e b30-1, **3 das 8**. As outras reprovam pela voz lida com o callback atrasado (f1, f2, f4 e b30-2) e, em f1, f3, f4 e b30-2, por uma imagem segurada. A primeira versão deste texto dizia "4 das 8", porque o `jump_bound` somava voz e música num denominador só e deixava a f3 passar. A proposta reprovou depois nas 5 rodadas c3, e o critério da ressalva ficou no ADR 0028.
14. **S14-A5 [M], legenda animada (regra do S4-A4).** A sonda do item 10, com um template animado, toca 15 s da sequência 4 vezes, alternando a camada ligada e desligada.
    - Passa quando a pior passada com a camada ligada apresenta pelo menos 97 % dos quadros mantidos esperados, com pelo menos 20 redesenhos.
    - Junto, vale a métrica irmã do S4: pelo menos 95 % dos quadros apresentados têm o seu quadro de saída desenhado pelo worker.
15. **Métricas auxiliares:**
    - o teto da página vazia, como no S13;
    - o S13-A4 de novo (timeline da sequência a ≥ 58 fps), porque o player muda;
    - o S13-A5 de novo, porque nada nesta sprint grava operação nova.

## Consequências

- A prévia da sequência passa a mostrar o que a exportação mostra, menos a música e as sobreposições de cada vídeo, que ficam fora da exportação também (Sprint 15).
- O `Player.tsx` perde o código de enquadramento, cor e deriva da voz para módulos comuns. Os testes da Sprint 9 e da Sprint 5 que cobrem esse código continuam valendo para o player de um vídeo.
- Nenhuma operação nova é gravada: um projeto feito nesta sprint abre na 2.1.0 igual.
