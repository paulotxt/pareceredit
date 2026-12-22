# ADR 0032 — Decisões da Sprint 18 (cor das camadas queimadas)

- **Status:** aceito
- **Data:** 2026-12-19
- **Sprint:** 18
- **Contexto:**
  - A Sprint 18 fecha o defeito achado na Sprint 17 (relatório, "Pendências"; ADR 0031, item 23, emendado): numa fonte sem marca de cor, as legendas e as sobreposições de um vídeo passam pelo `overlay format=auto` sem a marca da base. O FFmpeg 9.1 converte então o RGBA como BT.601, enquanto a cadeia de cor e a prévia leem a imagem como BT.709. Medido no `fala-base.mp4`: o amarelo (253, 254, 0) sai (255, 238, 0).
  - As entregas e os critérios S18-A1 a S18-A5 estão em `docs/SPRINTS.md`. O pedido está em `DECISOES.md`, item 19.
  - O S4-A1 nunca pegou o defeito: ele conta um pixel como igual com até 32 níveis de diferença por canal (`PIXEL_TOLERANCE`), e o defeito é de 16.
  - Este ADR é escrito antes de qualquer código. Ele parte do código atual:
    - `ae-media/src/transcode.rs`: `source_colour` (a matriz e a faixa com que a cadeia de cor lê a fonte; BT.709 limitada quando a fonte não diz nada) e `segment_marks` (a descrição de cor de um segmento);
    - `ae-export/src/export.rs`: `overlay_graph` (sobreposições de um vídeo), a sobreposição das legendas (entrada `1:v`), `sequence_slice_graph` (as fatias da sequência, que já marcam a base, ADR 0031, item 23) e `colour_filter`;
    - `ae-batch/src/pipeline.rs`: a montagem das `Overlay` a partir das `FileRef`.

## O que foi medido antes do ADR (red team)

A falha mais provável do plano era supor que a prévia lê toda fonte sem marca como BT.709, como diz o comentário de `source_colour` ("as the players read a source in high definition"). Checagem: vídeos sem marca, de um amarelo convertido em BT.601 limitada (Y, U, V = 209, 16, 145), lidos no Edge do Playwright (o mesmo motor do WebView2) por um `<canvas>`:

| Tamanho codificado | Lido pelo Edge | Matriz |
|---|---|---|
| 640x480, 720x576, 960x540, 1024x576, 1280x704, 1280x716 | 252, 255, 0 | BT.601 |
| 1280x720, 1024x768, 1920x1080, 720x1280, 540x960, 1080x1920 | 255, 239, 0 | BT.709 |
| 1280x544 com rotação de 90° (mostrado 544x1280) | 252, 255, 0 | BT.601 |

O Edge escolhe pela **altura codificada**: abaixo de 720 linhas, BT.601; a partir de 720, BT.709. A rotação não entra. Resultado: o plano foi corrigido (item 1). Sem isso, uma fonte SD sem marca, que hoje sai certa por acaso, passaria a sair errada.

## Decisões

### A matriz de uma imagem sem marca (entrega 1)

1. **Uma imagem sem marca de matriz é lida como o WebView a lê:** BT.601 quando a altura codificada do que a prévia toca é menor que 720, BT.709 a partir de 720. A faixa sem marca continua limitada.
   - Para a fonte de um vídeo, a prévia toca o proxy, que tem a altura mostrada da fonte limitada a 720 (`PROXY_HEIGHT`). Então a regra usa a **altura mostrada da fonte**: ela é menor que 720 exatamente quando a do proxy é.
   - Para um vídeo de sobreposição (B-roll), a prévia toca o próprio arquivo (`OverlayLayer.tsx`). Então a regra usa a **altura codificada do arquivo**.
   - `source_colour` passa a receber a altura que vale. Toda conta que a usa segue a regra: a cadeia de cor (`colour_filter`), as camadas queimadas (itens 3 a 5) e as fatias da sequência (ADR 0031, item 23).
   - Uma fonte com a matriz marcada não muda. Uma fonte HDR continua mapeada para BT.709.
2. **Nenhuma fixture de `tests/fixtures` muda:** todas têm 720 linhas ou mais (1280x720 e 3840x2160). A regra só muda o resultado de fontes SD sem marca. Para elas, a cadeia de cor e as fatias da sequência passam a usar a matriz que a prévia já usava.
   - **Emenda (S18-T02, antes do código):** o teste de cor (`ae-export/tests/colour.rs`) gera a sua própria fonte, `imagem colorida.mp4`, de 320x240 e sem marca. Ela alimenta a guarda do S9-A3 e o despejo do `e2e/colour-parity.spec.ts`. Com a regra, a cadeia de cor dela passa a ser BT.601, como o Edge a lê. Esses testes passam a decodificar cada arquivo pela regra do item 12, e não mais sempre por BT.709. O critério deles (1 %) não muda.
   - **Medido na S18-T02:** com LUT, a cadeia de cor deixa na saída `color_space` com a matriz dela e `color_range=tv`, e as primárias e a transferência sem marca (`com cor a.mp4` do teste de cor: `tv, bt709, unknown, unknown`). Sem LUT, a saída de uma fonte sem marca sai sem marca.

### As camadas queimadas (entrega 2)

3. **A base é marcada antes da primeira camada** com a matriz e a faixa dos seus pixels (item 1), por `setparams=colorspace=…:range=…`, como nas fatias da sequência. O `overlay` converte o RGBA pela marca da base.
   - Isso vale para as sobreposições de um vídeo (`overlay_graph`) e para as legendas (a entrada `1:v`), na exportação de um vídeo e em cada segmento da sequência.
   - A marca entra uma vez só, antes da primeira camada. As fatias da sequência mantêm a sua, porque vêm depois do encaixe no quadro da sequência, que pode ter perdido as marcas.
4. **Um vídeo de sobreposição é lido pela sua própria descrição.** Antes do `format=rgba`, a entrada recebe `setparams` com a matriz e a faixa dele (item 1, pela altura codificada dele). Assim, a conversão para RGBA lê o vídeo como a prévia o mostra.
   - A descrição dele vem de um `ffprobe` na hora da exportação, junto com a conferência do arquivo que já existe (`ae_tracks::check`). Nada muda no projeto gravado: `FileRef` continua igual.
   - Uma imagem (PNG, JPEG, WebP) já é RGB e não muda.
   - **Emenda dos itens 3 e 4 (S18-T04, medida antes de mudar o código).** A primeira rodada do S18-A1 com os itens 3 e 4 escritos (`logs/s18-t04-tests2.log`) deu 5 níveis nas fontes HD e de 22 a 23 nas outras. A legenda saía certa nas fontes HD e convertida pela BT.709 nas BT.601, e a faixa completa saía limitada. O grafo, refeito à mão no FFmpeg 9.1, mostrou duas causas:
     - **O `overlay=…:format=auto` com uma camada RGBA converte a base inteira para RGBA e de volta** (`auto_scale` yuv420p → rgba → yuv420p, sem `accurate_rnd`). Mesmo uma camada transparente muda a imagem: um pixel (255, 240, 0) de `fala-base.mp4` sai (255, 238, 0). A matriz dessa ida e volta vem da negociação de cor dos links do grafo, e não da marca da base.
     - **Um `setparams=colorspace=…` na entrada de um vídeo de sobreposição entra nessa negociação.** Com o B-roll marcado BT.709 sobre uma fonte BT.601, a imagem inteira da fonte passou a ser convertida pela BT.709: o vermelho (254, 0, 0) da fonte saiu (231, 0, 1).
     - **O que muda:**
       - todo `overlay` de camada queimada passa a usar `format=yuv420`, porque a base já é `yuv420p` (o plano termina em `format=yuv420p`). A base não sai mais de YUV, e só a camada é convertida, pela marca da base (item 3, que continua);
       - o vídeo de sobreposição é lido pela sua descrição no próprio `scale`, com o arredondamento exato (`scale=…:in_color_matrix=…:in_range=…:flags=bicubic+accurate_rnd+full_chroma_int`), sem `setparams` na entrada (substitui o mecanismo do item 4; a regra é a mesma). Sem essas flags, o amarelo do B-roll perdia quase 3 níveis (251,4 no lugar de 253); com elas, sai exato. A conversão da camada RGBA para YUV que o `overlay` insere não mudou com elas (o PNG dá 252, 252, 0 nos dois casos), então o grafo não ganha `sws_flags`.
       - **Nota (S18-T07, accept parcial `logs/s18-t07-accept-parcial.log`):** o S18-A1 passou com 3,00 níveis, no limite. Os vídeos de sobreposição saem a até 2 níveis, e o PNG sai de 2 a 3 níveis mais escuro em toda fonte: (252, 252, 0) no lugar de (253, 254, 0), e (221, 15, 30) e (13, 31, 223) no lugar de (224, 16, 32) e (16, 32, 224) na faixa completa. Pôr as flags exatas também no `scale` da imagem foi tentado e não mudou nenhum valor, então o código ficou como estava. O vídeo é comparado com a leitura do próprio arquivo, que já tem o arredondamento do YUV de 8 bits, e a imagem com o RGB exato do arquivo. O desvio da imagem vem da ida de uma cor RGB exata ao YUV de 8 bits com croma 4:2:0 e da volta; as flags exatas não o mudam, e nenhum outro parâmetro do grafo foi achado que o tire. A guarda do Edge lê o mesmo (0,038 nível). O critério de 3 níveis não muda.
     - Isso vale para as sobreposições de um vídeo, para as legendas e para as fatias da sequência. O grafo sem camadas não muda (item 7).
     - **Um teste da Sprint 8 dependia da cor errada.** O `ae-batch/tests/anchors.rs` (S8-A2) confere que o B-roll azul ainda não está na tela aos 9,5 s, num ponto (0,5; 0,3) onde a própria fonte (`testsrc2`) é azul (0, 0, 254) naquele instante. Com o `format=auto`, a ida e volta pelo RGBA deixava esse ponto (19, 23, 77) e o teste passava. Com a correção, ele sai (9, 0, 255), fiel à fonte: o quadro inteiro de cima fica a 2,57 de diferença média da fonte, contra 5,46 antes. A checagem dos 9,5 s passa para um ponto em que a fonte é amarela (0,4; 0,3). As checagens do B-roll na tela (10,5 s e 10,9 s) não mudam.
     - **Medido à mão sobre o grafo da fonte BT.601 e da HD sem marca:** a fonte fica igual pixel por pixel fora das camadas, como (254, 0, 0); o vídeo de sobreposição sai (253, 254, 1), o mesmo que a prévia mostra; o amarelo do PNG sai (252, 252, 0), a 2 níveis.
5. **A descrição de antes volta depois da última camada.** A imagem sai das camadas com a descrição que tinha antes delas:
   - num segmento da sequência, `segment_marks` da fonte, como hoje no fim do segmento. A emenda por cópia continua vendo a mesma descrição em todo segmento;
   - numa exportação de um vídeo, também `segment_marks` da fonte (veja a emenda abaixo). Uma exportação de um vídeo sem marca continua saindo sem marca (salvo o item 6). Com LUT, ela saía marcada `bt709` e limitada (item 2, medido na S18-T02), e passa a sair sem marca: as duas são lidas como BT.709 numa imagem de 720 linhas ou mais.
   - **Emenda (S18-T02, antes do código da correção).** A medida do S18-A1, rodada no código de hoje, achou um defeito maior: **a exportação de um vídeo perde a descrição de cor da fonte.** As cinco exportações saem sem marca nenhuma, inclusive as das fontes marcadas BT.601 e BT.709 de faixa completa (`ffprobe`: `unknown` em matriz, faixa, primárias e transferência). Um player lê então a imagem inteira de uma fonte BT.601 como BT.709, e a de faixa completa como limitada. Por isso, **a exportação de um vídeo passa a terminar sempre com `segment_marks` da fonte**, como cada segmento da sequência já termina. A cadeia de cor mantém a matriz e a faixa da fonte, então essa descrição continua sendo a dos pixels quando há LUT. Com isso, o teste do S18-A2 sobre as exportações "Original" passa a medir também esse defeito.
6. **A descrição da saída de um vídeo (entrega 3).** A saída sem marca é lida pelo tamanho dela (item 1). Quando a fonte não tem marca de matriz e a regra do item 1 dá matrizes diferentes para a fonte e para a saída, a saída é marcada com a matriz dos seus pixels (`colorspace`, com a faixa limitada; primárias e transferência continuam sem marca).
   - O caso real é o "Teste rápido" (lado menor 540) de uma fonte HD sem marca: os pixels são BT.709, e uma saída de 960x540 sem marca seria lida como BT.601.
   - O caso contrário também vale: uma fonte SD sem marca levada a 1080 linhas sai marcada BT.601.
   - Isso vale só para a exportação de um vídeo. Na sequência, todo segmento tem o tamanho da sequência, e a mistura de descrições é a Sprint 19.
7. **Sem mudança onde não há camada e a regra não muda nada:** o grafo de uma exportação de uma fonte HD, sem legendas e sem sobreposições, é o mesmo de antes, texto por texto, mais o `setparams` final com as marcas da fonte (emenda da S18-T02, item 5). Um teste confere isso para uma fonte sem marca, uma BT.709, uma BT.601 e uma HDR.
   - **Emenda (S18-T04, antes do código):** a primeira redação dizia "o mesmo de antes", sem o `setparams` final. A emenda da S18-T02 fez toda exportação de um vídeo terminar com as marcas da fonte, então o grafo ganha esse único filtro. O teste confere que o resto do grafo não muda.

### Pendências pequenas (entrega 4)

8. **O texto que não desenha nada** (Sprint 17, 2c2e307): ganha um teste que confere a mensagem de erro, sem exportação real.
9. **O teto do S16-A4-quadro.** A regra do ADR 0031, item 26, aceita o S16-A4-quadro com qualquer valor quando a alça e a guarda passam. A partir desta sprint, ele passa com a ressalva só até **1,10 %**. Isso é o valor da Sprint 16 (1,016 %) com folga para o ruído medido entre as rodadas. O teto vale para a regressão do accept desta sprint e das seguintes. Ele aperta a regra e não a afrouxa.

## Como os critérios são medidos (regras fixadas antes do código)

10. **As fontes da medida.** Geradas pelo FFmpeg em `target/accept/sprint18/`, a partir de um quadro de cores sintético (`testsrc2`). As mídias do usuário não entram. A imagem colorida é de propósito: o controle do S18-A2 compara a imagem inteira, e uma cena de pouca cor esconderia a troca de matriz. São cinco fontes de 3 s, a 30 fps:
    - `sem-marca-hd`: 1920x1080, sem marca;
    - `bt709`: 1920x1080, marcada BT.709 de faixa limitada;
    - `bt601`: 1920x1080, marcada `smpte170m` de faixa limitada, com os pixels convertidos em BT.601;
    - `sem-marca-sd`: 640x480, sem marca, com os pixels em BT.601;
    - `bt709-completa`: 1920x1080, marcada BT.709 de faixa completa (`pc`).
11. **As camadas.** Cada fonte é exportada uma vez, com:
    - uma legenda de um modelo com caixa de fundo sólida, numa cor fixada no teste;
    - uma imagem PNG com 3 retângulos sólidos (um amarelo, um vermelho e um azul saturados);
    - um vídeo de sobreposição de 3 retângulos sólidos, em duas versões: sem marca (1920x1080) e marcado BT.601. As duas aparecem em instantes diferentes da mesma exportação.
12. **Como a exportação é lida:** como o WebView a lê. A matriz e a faixa vêm das marcas do arquivo exportado; sem marca, da regra do item 1 pela altura codificada. O FFmpeg decodifica o quadro com essa matriz explícita para RGB de 8 bits.
13. **S18-A1 [M], cor das camadas.**
    - Em cada exportação, cada retângulo e a caixa da legenda são medidos pela média de uma região interna, a pelo menos 8 px de qualquer borda (fora do borrão do 4:2:0).
    - **O esperado:**
      - para a legenda e o PNG, a cor RGB que a prévia desenha (a do modelo e a do arquivo);
      - para o vídeo de sobreposição, o próprio arquivo lido como o WebView o lê (item 12).
    - **Meta:** a diferença em cada canal é de no máximo 3 níveis (de 255), em toda região de toda exportação.
    - **Controle:** as mesmas regiões, lidas com a outra matriz (BT.601 no lugar de BT.709 e vice-versa), precisam reprovar a meta em pelo menos uma região de cada exportação. Isso mostra que a medida separa as duas leituras.
    - **Guarda da leitura:** um teste de Playwright, só no accept, abre cada exportação no Edge e lê as mesmas regiões por um `<canvas>`. A leitura do item 12 precisa concordar com a do Edge em até 2 níveis por canal. Isso confere a regra do item 1 no próprio arquivo exportado.
    - O valor de antes da correção é medido uma vez, no início da S18-T02, e vai para o relatório. **Medido (S18-T02, `logs/s18-t02-antes.log`):** 19 níveis no pior canal das fontes HD (o amarelo do PNG sai 255, 236, 0); 22 níveis no vídeo de sobreposição HD sobre a fonte SD; a legenda da fonte SD sai certa (1 nível), por acaso, como o item 1 previa.
14. **S18-A2 [M], descrição da saída.** Pelo `ffprobe`:
    - as cinco exportações do item 11, no formato "Original", saem com a descrição da fonte (`color_space`, `color_range`, `color_primaries`, `color_transfer`);
    - uma exportação "Teste rápido" de `sem-marca-hd` sai com `color_space=bt709`;
    - uma exportação "1080p" de `sem-marca-sd` sai com `color_space=smpte170m`;
    - lida pelo item 12, a imagem inteira de cada uma dessas duas saídas, escalada para o tamanho da outra exportação da mesma fonte, difere dela em até 1 % (regra do S9-A3). Controle: lidas pela matriz da regra sem a marca, as duas reprovam.
    - **Emenda (S18-T05, antes do código do teste):**
      - O "1080p" nunca amplia uma fonte sem reenquadramento: `Frame::MaxShortSide` mantém os 640x480. Só com um formato (`reframed_size`) o lado menor vai a 1080. A exportação "1080p" de `sem-marca-sd` é então feita no formato quadrado (1:1, janela no meio): sai com 1080x1080 a partir de uma janela de 480x480. A comparação usa a mesma janela recortada da exportação "Original" (x = 80).
      - Das duas imagens comparadas, a maior é escalada para o tamanho da menor (`area`). Ampliar a menor somaria à medida o borrão da ampliação, que não é cor. No "Teste rápido", a "Original" desce a 960x540; no "1080p", o quadrado desce a 480x480.
15. **S18-A3, sem mudança onde não deve:** o teste do item 7, e os testes das fatias da sequência e das legendas, que continuam passando.
    - **Nota (S18-T04, medida):** o teste do S10-A3 (`ae-export/tests/caption_alpha.rs`) caiu de 0,399 % (Sprints 10 e 11) para 0,567 % (teto 0,5 %; `logs/s18-t04-tests.log`) com os itens 3 e 4 na primeira forma. Marcar a base sem marca do teste antes do `overlay` foi tentado e não mudou nada (0,561 % contra 0,564 % sem a marca), então não era a causa. A causa era a ida e volta da base inteira pelo RGBA no `overlay=…:format=auto` da exportação com legendas: longe das legendas, um pixel (255, 240, 0) saía (255, 238, 0). Com a emenda dos itens 3 e 4 (`format=yuv420`), o teste original, sem mudança nenhuma, mede **0,084 %**. O teste fica como estava, e o critério (0,5 %) e os dois controles não mudam.
16. **S18-A4 [M], regressões, na mesma rodada:**
    - S4-A1 e S4-A4 (prévia e exportação das legendas, com a regra deles);
    - S9-A3 (cor);
    - S14-A3 (cor e enquadramento da sequência);
    - S17-A1 e S17-A2 (sobreposições da sequência);
    - S16-A2, e S16-A4 com a regra do item 9 para o S16-A4-quadro.
    - **Emenda (S18-T08, accept `logs/s18-t08-accept.log`, antes do código):** duas regressões reprovaram na primeira rodada completa.
      - **S17-A2: 2,115 %** (0,816 % na Sprint 17). A causa é a régua. A fonte do S17 tem 640x360 e não traz marca de cor. Pelo item 1, a cadeia de cor a lê como BT.601, como o Edge, e a exportação converte o logotipo com essa matriz. As medidas da sequência (`decode_bt709` de `xtask/src/sprint14.rs`, usada pelos S14-A3, S16-A2, S16-A4 e S17-A2) ainda decodificam a fonte e a exportação sempre por BT.709.
        - Medida à mão sobre o quadro 90 da mesma exportação, com o logotipo opaco, comparando a caixa do logotipo com a mistura exata em RGB: com a base marcada BT.709, 0,673 %; com a base marcada BT.601 e lida como BT.709, 1,601 %.
        - A exportação fica como está. Essas medidas passam a decodificar cada arquivo pela regra do item 12, como já fazem os testes de cor (emenda S18-T02):
          - a fonte, pela leitura da cadeia de cor (`source_colour`);
          - a exportação, pelas suas marcas ou, sem elas, pela altura codificada (`file_colour`).
        - O critério de cada uma e os seus controles não mudam. O `S17-A2-controle` continua tendo de reprovar.
        - Custo medido do `format=yuv420` com alfa parcial, na mesma caixa, contra a mistura exata em RGB: com alfa 0,5, 0,716 %, contra 0,415 % do `format=auto`; com alfa 1, 0,673 % contra 0,672 %. O `format=auto` não volta, porque leva a base inteira ao RGBA e de volta (itens 3 e 4).
      - **S9-A3-picture: 1,179 %**, acima de 1 %. Não é regressão: nas Sprints 9 e 11 a medida deu 1,22 % e reprovou. Ela ficou como a ressalva da Sprint 9 (ADR 0020, item 24, nota da S9-T07), e a Sprint 11 a aceitou com a mesma condição (ADR 0023, item 6).
        - Esta rodada aplica a mesma ressalva: a medida conta como aceita com ressalva quando a fala, o HLG e a paridade do S9-A3 passam na mesma rodada e o valor não passa de **1,22 %**, a medida da Sprint 9.
        - O critério de 1 % não muda, e o valor aparece no relatório.
17. **S18-A5:** o teste do item 8 e o teste do item 7 passam, e o `verify` completo fecha com exit code 0.

## Consequências

- As legendas e as sobreposições queimadas de uma fonte sem marca passam a ter a cor que a prévia mostra. A exportação de hoje, nessas fontes, sai com o amarelo puxado para o laranja.
- Uma fonte SD sem marca passa a ser lida como BT.601 em toda a exportação. É a leitura da prévia, e era a das legendas por acaso. A cadeia de cor dela muda junto.
- O "Teste rápido" de uma fonte HD sem marca deixa de sair com a cor trocada nos players que adivinham pela altura.
- **Fica para a Sprint 19:** uma sequência com fontes de descrições diferentes, que hoje não emenda por cópia (ADR 0027, item 12), e uma fonte SD sem marca numa sequência HD, cujos pixels BT.601 saem num segmento que o leitor adivinha como BT.709.
- **Fica fora:** as vinhetas de abertura e de fechamento são vídeos emendados ao programa, cada um com a sua descrição. Elas não passam pelo `overlay` e não entram nesta sprint. A descrição delas fica registrada como pendência no relatório.
