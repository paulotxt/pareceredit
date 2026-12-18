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
   - **Legendas:** a cena deslocada e cortada para o clipe (`shifted_scene`), no tempo de saída do clipe. Vêm também o tamanho do plano do vídeo, a taxa e os quadros mantidos do clipe (`clip.cuts.kept_frames`), no mesmo formato do `CaptionsView`.
   - **Imagem:** o formato de saída do vídeo, as janelas de enquadramento e zoom e a cor (a tabela e o tamanho), no mesmo formato do `PlayerFrame`.
   - **Som:** o endereço da voz tratada do vídeo (o mesmo arquivo da prévia de um vídeo, no tempo da fonte) e os efeitos sonoros do clipe, deslocados e cortados como na exportação.
   - **Música da sequência:** as regiões de ducking no tempo da sequência, pelo mesmo `regions_in_output` da exportação. O frontend só avalia o ganho (`gain.ts`), como na prévia de um vídeo.
   - A visão é recalculada quando a sequência, os cortes ou as camadas de um vídeo da sequência mudam, como as outras visões.
2. **Vídeo não analisado.** Sem a análise de voz de um vídeo, a música da sequência toca sem abaixar no trecho dos clipes dele. A seção da música avisa o nome do vídeo na prévia, e a exportação continua recusando (item 18 do ADR 0025). O aviso antecipado na seção é uma entrega da Sprint 15, mas o texto já entra aqui para a prévia não fingir um ducking que não existe.

### Palco por elemento

3. **Um palco para cada um dos dois `<video>`.** O motor continua com os dois elementos alternados (ADR 0025, item 12). Cada elemento ganha um palco com:
   - a imagem;
   - a tela da cor;
   - a camada de legendas.
   O palco aparece e some junto com o seu elemento, na mesma troca de opacidade. As camadas do clipe que entra são carregadas quando o motor estaciona o elemento nele, antes da emenda. Assim a troca não espera nada.
4. **Geometria.** A caixa de cada palco é o formato de saída do vídeo do clipe, encaixado no formato da sequência e centrado, sem cortar: a mesma conta do `fit_filter` da exportação (escala para caber e barras). Dentro dela valem o transform CSS das janelas e a tela da cor do player de um vídeo. Essa parte sai do `Player.tsx` para um módulo comum, usado pelos dois players. O player de um vídeo não muda de comportamento.
5. **Legendas.** Uma `CaptionLayer` por palco, com a cena do clipe que o palco tem. São dois workers no máximo, como dois vídeos lado a lado. `show(mediaTime)` recebe o tempo da fonte do clipe e converte pelos quadros mantidos do clipe.

### Som

6. **Voz tratada.** Um `<audio>` por palco, com a voz do vídeo do clipe e a mesma correção de deriva do player de um vídeo. Essa correção também sai para um módulo comum. O som do proxy do palco fica mudo enquanto a voz toca. "Antes/Depois" troca qual dos dois fica mudo, nos dois palcos.
7. **Efeitos sonoros.** O `EffectsPreview` de hoje toca os efeitos do clipe na tela, pelo tempo da fonte, e é reiniciado na emenda com os efeitos do clipe que entra.
8. **Música da sequência.** Um `MusicPreview` conduzido pelo tempo da sequência (`sequencePlayhead`), com o ganho das regiões do item 1.

### Controles

9. **O que volta a valer no modo sequência:**
   - "Antes/Depois" da voz (item 6);
   - a área segura das legendas, desenhada sobre o formato da sequência;
   - "Mostrar o quadro inteiro", que tira o enquadramento e a cor dos dois palcos.
   A dica `player.sequence.previewOnly` sai desses controles. O aviso da música e das sobreposições de cada vídeo, que ficam fora da sequência, continua até a Sprint 15.

## Regras de medição (fixadas antes de medir)

10. **S14-A1 [M], legendas (regra do S4-A1).**
    - Sonda nova do app, `PARECEREDIT_PROBE_SEQUENCE_CAPTIONS`. Ela monta uma sequência de 3 clipes de 3 fixtures com legendas, com uma emenda entre taxas diferentes (30 e 25 fps) e cortes dentro dos clipes.
    - 20 quadros amostrados: os dois lados de cada uma das 2 emendas (4 quadros) e 16 espalhados pelos clipes. Para cada quadro, a sonda posiciona o player da sequência e devolve o `capture()` da camada do palco na tela e o `atUs` que ela desenhou.
    - O `xtask` exporta a mesma sequência e decodifica os quadros correspondentes.
    - Para a comparação de pixels ser possível, os 3 vídeos têm o mesmo tamanho de saída do formato da sequência (1280 × 720). Assim o encaixe da exportação não muda a escala. O encaixe com barras é medido no S14-A3.
    - Passa quando:
      - a pior diferença é de até 0,5 % do quadro, com a tolerância por canal do S4-A1;
      - todo `atUs` é o começo do quadro esperado, no tempo do clipe.
    - Controle: comparado com o quadro anterior da exportação, todo quadro com legenda diferente precisa reprovar.
11. **S14-A2 [M], passagens e pulos.**
    - A sonda do S13-A1 (`PARECEREDIT_PROBE_SEQUENCE`) passa a montar os palcos com todas as camadas ligadas: legendas, voz e cor. A regra de julgamento é a mesma (`judge_passages`: pelo menos 50 emendas, 0 quadros errados, pelo menos 95 % com atraso de até 1 quadro). O controle sem espera continua só registrado.
    - Os clipes da sonda passam a ter cortes dentro deles. Os pulos são medidos pelo `measureJumps` e julgados pela regra do S2-previa-pulos: 0 quadros errados e pelo menos 95 % dentro de ± 1 quadro.
12. **S14-A3 [M], cor e enquadramento (regra do S9-A3).** O S9-A3 compara o shader da prévia com a exportação sobre o mesmo quadro decodificado. Ele não compara o decodificador do WebView, que difere do FFmpeg até 4 % (pendência da Sprint 9). Aqui vale o mesmo, por clipe de uma sequência de 3:
    - um vídeo 9:16 enquadrado numa sequência 16:9, com barras;
    - um com zoom de ênfase;
    - um com LUT e ajustes.
    O `xtask` exporta a sequência e decodifica 3 quadros de cada clipe. A sonda monta a imagem de prévia de cada quadro, a partir do quadro sem perdas da fonte, pelo código da prévia, numa tela do tamanho da sequência. Esse código é a geometria do palco (item 4) e o `ColourRenderer`.
    - Passa quando a diferença absoluta média é de até 1 % de 255 em todos os quadros.
    - Controles: a LUT do clipe vizinho e a geometria deslocada de 2 pixels precisam passar de 1 %.
13. **S14-A4 [M], som junto da imagem.**
    - Na sonda do item 11, a cada quadro apresentado, a sonda registra a posição do `<audio>` da voz do palco na tela, comparada com o tempo da fonte do quadro. Registra também a posição da música da sequência, comparada com o tempo da sequência do quadro.
    - Contam as amostras a partir do 3º quadro de cada clipe, depois de cada emenda.
    - Passa quando, em todo clipe, pelo menos 95 % das amostras da voz e da música estão a até 1 quadro (1/30 s) do esperado.
    - Controle: a mesma sonda com a voz deslocada de 100 ms precisa reprovar.
    - É a posição do elemento, não o som que sai da placa. É o mesmo limite da medida da voz na prévia de um vídeo.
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
