# Imagem: formato, enquadramento, zoom e cor

A ferramenta **Imagem** fica na barra de ferramentas, ao lado de Legendas e Faixas. Ela muda o que a exportação mostra do quadro, sem tocar no vídeo original. Tudo o que você faz aqui pode ser desfeito com `Ctrl+Z`.

## Formato

Em **Proporção da saída**, escolha:

| Formato | Uso comum |
|---|---|
| Original | Mantém a proporção do vídeo. |
| 9:16 (vertical) | Reels, TikTok, Shorts. |
| 1:1 (quadrado) | Feed. |
| 4:5 (retrato) | Feed do Instagram. |

- A janela recortada fica no centro da imagem, a não ser que você fixe outro enquadramento (abaixo).
- A ferramenta mostra o tamanho de saída com o preset de exportação atual.
- O preset **Vertical** da exportação sempre sai em 9:16. Se você escolher outro formato aqui e exportar com o Vertical, a ferramenta avisa que vale o 9:16.
- **Seguir o rosto** ainda não está disponível: o programa não tem o modelo de detecção de rosto. Por isso a opção não aparece.

### Aviso de ampliação do formato

Um recorte 9:16 de um vídeo 1920×1080 tem 608 pixels de largura, e a saída vertical tem 1080. A imagem é ampliada 1,78 vez e perde nitidez. Quando isso acontece, a ferramenta mostra o fator ("A imagem será ampliada 1,78× para caber na saída"). O aviso não impede a exportação.

## Enquadramento fixo

Com um formato escolhido, **Fixar enquadramento no cursor** cria um trecho de 2 segundos a partir do cursor em que a janela fica onde você quiser.

- **Início** e **Fim** dizem o trecho.
- **Centro X** e **Centro Y** vão de 0 (esquerda ou topo) a 1 (direita ou base). O padrão é 0,5 e 0,5, o centro.
- Entre dois trechos, a janela desliza de um ponto ao outro.
- Para conferir, marque **Mostrar o quadro inteiro**: o player mostra o vídeo todo com um retângulo na janela que a exportação mantém.

## Zoom de ênfase

O zoom aproxima a imagem numa palavra. Ele precisa da transcrição.

- **Zoom nas palavras marcadas** põe um zoom automático em cada palavra marcada na transcrição: 1,12 para um destaque e 1,25 para um impacto. Rodar de novo troca só os zooms automáticos que ninguém mexeu. Um zoom que você apagou não volta.
- **Zoom na palavra do cursor** põe um zoom na palavra mantida que está no cursor.
- Em cada zoom:
  - **Escala** vai de 1,0 a 2,0. Um valor fora disso é recusado, não arredondado.
  - **Entrada:** **Suave** sobe até a palavra e desce depois dela; **Seco** entra de uma vez na palavra.
- Mexer num zoom automático o fixa: reprocessar não o muda mais.
- Se a palavra foi cortada, o zoom fica guardado, mas não aparece no vídeo. A ferramenta avisa.

### Aviso de resolução do zoom

O zoom recorta ainda mais a imagem. Quando o recorte final fica com menos pixels que a saída, e menos do que o formato já tinha, o zoom mostra "Passa da resolução disponível" com o fator de ampliação no pico. Exemplos:

- vídeo 4K em 9:16: zoom até 1,10 sem aviso; 1,15 já avisa;
- vídeo 1920×1080 em 9:16: qualquer zoom acima de 1,0 avisa;
- vídeo 1920×1080 sem formato, exportado em 1920×1080: qualquer zoom acima de 1,0 avisa.

O mesmo aviso aparece no diálogo de exportação, para o preset escolhido, e sai no relatório do lote e no JSON da linha de comando (campo `upscale`, com `format` e uma entrada em `zooms` por zoom, com o instante e o fator). Nenhum aviso impede a exportação.

## Cor

- **Importar LUT** abre um arquivo `.cube` (1D não é aceito, só 3D). O programa guarda uma cópia pelo conteúdo, então o arquivo original pode mudar de lugar.
- **Intensidade da LUT:** de 0 a 100%.
- **Exposição:** de −2 a +2 EV.
- **Contraste:** de −50 a +50.
- **Saturação:** de 0 a 200% (100% não muda nada).
- **Tirar a cor** volta tudo ao neutro. Uma cor neutra não passa pela exportação.

A prévia aplica a cor no player com a mesma tabela que a exportação usa. A diferença medida entre as duas fica abaixo de 1% em vídeos filmados. Em bordas de cor muito saturada, como barras coloridas, a exportação pode diferir um pouco mais da prévia, por causa da compressão de cor do H.264.

Vídeos HDR (HLG ou PQ) saem em SDR, com ou sem cor, e a ferramenta avisa. A prévia já mostra o vídeo em SDR.

## Onde ficam os arquivos

- As LUTs importadas ficam em `%APPDATA%\ParecerEdit\luts`, com o nome pelo conteúdo.
- As tabelas de cor calculadas ficam no cache, em `%LOCALAPPDATA%\ParecerEdit`. Elas podem ser apagadas: o programa as refaz.
- Na linha de comando, `--luts <pasta>` escolhe outra pasta de LUTs.

## Pela linha de comando

```powershell
ae process "C:\Vídeos\aula.autoedit" --reframe 9:16 --lut "C:\LUTs\quente.cube" --export "C:\Vídeos\editados" --export-preset vertical
```

- `--reframe 9:16`, `1:1` ou `4:5` grava o formato no projeto, com a janela no centro.
- `--lut <arquivo.cube>` importa a LUT e a aplica a 100%, sem mudar a exposição, o contraste e a saturação do projeto.
- As duas valem para o `ae process`. As receitas não guardam formato nem cor.
