# ADR 0020 — Decisões da Sprint 9 (reenquadramento, zoom e cor)

- **Status:** aceito
- **Data:** 2026-12-15
- **Sprint:** 9

## Contexto

A Sprint 9 traz:

- a detecção de rosto com suavização One Euro;
- o reenquadramento para 9:16, 1:1 e 4:5, com áreas seguras;
- o zoom de ênfase nas palavras destacadas;
- a cor: LUT `.cube`, exposição, contraste e saturação.

Os critérios são:

- **S9-A1 [M]:** com detecções simuladas (trajetória conhecida com ruído), o recorte mantém o alvo dentro do quadro em pelo menos 98% dos quadros, com jitter abaixo do limiar definido aqui;
- **S9-A2:** o zoom não ultrapassa a resolução disponível sem avisar;
- **S9-A3:** a LUT dá o mesmo resultado na prévia e na exportação, com diferença de até 1% em quadros amostrados.

Os três passam pelo passo 2 da ordem de renderização (`ESPECIFICACAO.md` §4): "transformações de vídeo: reenquadramento, zoom, LUT e cor". O `OpKind` já tem `Zoom`, `Reframe` e `Lut`, sem nenhum uso gravado até aqui.

Como nas Sprints 6 e 8, as regras de medição ficam escritas aqui antes da primeira medição.

## Decisão

### Modelo de rosto

1. **YuNet roda pelo `tract`, não pelo `ort`.**
   - A `ESPECIFICACAO.md` §10 diz: detecção de rosto "com um modelo ONNX leve (por exemplo YuNet) via `ort` em CPU". O `CLAUDE.md` §4 fala em ONNX Runtime "só quando um modelo exigir".
   - O `ort` baixa os binários do ONNX Runtime de uma fonte que não está na §15. A regra de segurança do `CLAUDE.md` §2 prevalece sobre a especificação: downloads só das fontes da §15.
   - O `tract-onnx` 0.23 já está no workspace (`ae-analysis`, VAD Silero, ADR 0011; `ae-audio`, DeepFilterNet, ADR 0015). Não entra dependência nova nem binário novo.
   - **Isto é uma hipótese, não um fato.** Ninguém carregou o YuNet no `tract` ainda. A tarefa S9-T03 confere: carregar o modelo, rodar uma imagem sintética com um rosto desenhado e comparar as caixas com as saídas de referência do pós-processamento do `opencv_zoo`.
   - Se faltar um operador no `tract`, a primeira saída é reescrever o trecho do grafo (como foi feito no DeepFilterNet). Se isso não fechar, o `ort` só entra com um ADR próprio sobre a fonte dos binários e a autorização do usuário. Nada é baixado por outro caminho.
2. **O modelo é `face_detection_yunet_2023mar.onnx`, do repositório oficial `opencv/opencv_zoo`, licença MIT.**
   - O download depende da autorização do usuário (bloqueio B8), como o DeepFilterNet no B4. Nada foi baixado.
   - O SHA-256 e o tamanho **são preenchidos aqui no momento da autorização**, antes do download, e conferidos pelo gerenciador de modelos da Sprint 3.
   - O modelo não vai no instalador. Ele fica em `%LOCALAPPDATA%\ParecerEdit\models`, como os outros.
3. **A detecção é uma análise do proxy:** `AnalysisKind::Faces`.
   - Ela roda numa tarefa que se cancela e informa o progresso, sobre quadros decodificados pelo FFmpeg (o caminho do arquivo vai como argumento do processo, nunca para uma biblioteca C).
   - O detector roda a 10 quadros por segundo e, além disso, no primeiro quadro de cada cena (análise `Scenes` da Sprint 2). Assim, uma troca de cena nunca espera a próxima detecção.
   - O resultado fica em cache pela chave da análise, que inclui a versão do algoritmo e o SHA-256 do modelo.
   - As coordenadas ficam em fração do quadro da fonte já girado (orientação de exibição). Assim o tamanho do proxy não importa.
4. **Sem modelo, nenhum controle de rosto aparece.**
   - Não há mecanismo de feature flag no projeto (a busca por "flag" no código não acha nenhum), e esta sprint não cria um.
   - O backend expõe se a detecção está disponível: modelo instalado, SHA-256 conferido e carregado pelo `tract`. Enquanto isso for falso, o modo "Seguir o rosto" não é desenhado, e a análise `Faces` não roda.
   - Isso cumpre o invariante 8: nenhum botão leva a uma função que não existe. O enquadramento central e o manual funcionam sem o modelo.
   - **Nota de 2026-12-15, da S9-T03, feita sem o modelo (B8 aberto).**
     - **Pronto e testado:**
       - a leitura dos quadros pelo FFmpeg em RGB (`ae_media::VideoFrames`), sem pular nem repetir quadro, com a rotação aplicada;
       - a agenda do detector: o primeiro quadro de cada décimo de segundo e o primeiro de cada cena, inclusive a 25 e a 29,97 quadros por segundo;
       - o tamanho de análise: lado maior de 640, proporção mantida, nunca maior que a fonte;
       - o executor `detect_faces`, que se cancela, informa o progresso e devolve as caixas em fração do quadro. Ele foi testado ponta a ponta com um detector simulado sobre um vídeo sintético 1280×720, numa pasta com acento: os 41 quadros esperados, com erro de no máximo 3 pixels da fonte;
       - o pré-processamento (BGR planar, preenchido até múltiplos de 32) e a decodificação das saídas do YuNet. A decodificação segue o `FaceDetectorYN` do OpenCV e foi conferida com tensores sintéticos.
     - **Ainda não conferido:** o carregamento do YuNet pelo `tract` (`YuNet::load`) só foi testado nos casos de erro, com arquivo ausente e com bytes que não são um modelo. A conferência do item 1 com o modelo real fica para quando o B8 for resolvido.
     - **`YUNET_SHA256` é `None`**, então `detection_available` é sempre falso. Nenhum controle de rosto aparece.
     - **`AnalysisKind::Faces` ainda não foi criado.** Hoje toda análise da lista entra sozinha na fila da importação. Criar o tipo sem o modelo poria na fila uma análise que não pode rodar. Ele entra junto com o modelo.

### Reenquadramento

5. **`OpKind::Reframe` tem dois tipos de parâmetro**, como o `Ducking` do ADR 0019 (item 9):
   - **Formato:** uma operação por vídeo, `Manual`, ancorada na fonte em 0. Parâmetros: a proporção (`9:16`, `1:1` ou `4:5`) e o modo (`center` ou `face`). Sem ela, o vídeo sai na proporção da fonte.
   - **Enquadramento fixo:** uma operação `Manual` ancorada na fonte, com um `range` da fonte e um centro (x e y, em fração do quadro). Dentro do `range`, a janela fica parada nesse centro. Nas bordas, ela entra e sai em 300 ms, numa rampa em cosseno, dentro do `range`.
     - Dois enquadramentos fixos não se sobrepõem: isso é recusado com `Conflict`.
     - Por estar no tempo da fonte, um enquadramento fixo segue o conteúdo quando os cortes mudam. Se o trecho dele for cortado inteiro, ele fica gravado sem efeito.
   - Cada mudança é um comando e pode ser desfeita.
6. **A janela tem tamanho fixo por vídeo.**
   - É a maior janela da proporção escolhida que cabe no quadro da fonte girado, com largura e altura pares. Exemplos: de 1920×1080 para 9:16, 608×1080; para 1:1, 1080×1080; para 4:5, 864×1080.
   - Só o centro da janela se move. A janela nunca sai do quadro: o centro é limitado.
7. **O caminho da janela é derivado, não gravado.**
   - Ele é calculado a cada renderização e a cada visão, a partir do modo, das detecções, das cenas e dos enquadramentos fixos. É a mesma ideia do envelope do ducking (ADR 0019, item 7).
   - Ele é calculado no tempo da fonte, quadro a quadro, e lido no tempo de saída pelo mapa dos cortes. Numa emenda de corte, a janela salta junto com a imagem.
   - **Modo `center`:** a janela fica no centro do quadro, exceto nos enquadramentos fixos.
   - **Modo `face`:** a janela segue o alvo, exceto nos enquadramentos fixos.
8. **Do rosto ao alvo.**
   - Em cada cena, o alvo é o maior rosto. Ele é seguido pela sobreposição (IoU) com a posição anterior.
   - O alvo só troca para outro rosto se esse outro for 1,5 vez maior por mais de 1 s.
   - Sem detecção, a última posição é mantida até o fim da cena.
   - Detecções com confiança abaixo de 0,6 são descartadas. Caixas sobrepostas passam por NMS com IoU de 0,3.
9. **Suavização: One Euro em duas passadas, sem atraso.**
   - A exportação conhece o vídeo inteiro, e a prévia lê o caminho que o backend calcula. Os dois podem usar o futuro.
   - O filtro One Euro roda sobre o centro do alvo, para a frente e depois para trás sobre o resultado. A segunda passada cancela o atraso de fase da primeira.
   - **Numa troca de cena**, as duas passadas recomeçam. A janela salta junto com a imagem e não desliza de um plano para o outro.
   - **Uma zona morta** fica sobre o resultado: a janela só se move quando o alvo suavizado sai dos 40% centrais da janela. Então ela o persegue com uma mola de amortecimento crítico e velocidade máxima de 0,6 largura de janela por segundo.
   - Os parâmetros do One Euro (`min_cutoff`, `beta`, `d_cutoff`), a zona morta e a mola são ajustados na S9-T02, **só com as seeds de calibração** (item 22). O valor final e o motivo ficam registrados numa nota aqui.
   - **Nota de 2026-12-15, da calibração (S9-T02), escrita antes da primeira rodada com as seeds de medição.** Tudo foi ajustado só com as seeds 1 a 20.
     - **A mola deu lugar a uma suavização gaussiana sem atraso** (desvio de 0,25 s), aplicada depois da zona morta e do limite do quadro. Ela arredonda o começo e o fim de cada movimento da janela. Como é uma média ponderada de posições dentro do quadro, o resultado também fica dentro. A velocidade máxima da mola saiu junto: a travessia mais rápida (0,27 largura de janela por segundo) não chegava perto dela.
     - **Zona morta: os 20% centrais, não 40%.** Com 40%, a janela fica atrasada meia zona morta durante um movimento. Na oclusão em 9:16, isso somado à interpolação de 2 s sem detecção deixava o rosto fora em 4,3% dos quadros (95,7%). Com 20%, 100%, e um rosto parado continua dando janela parada.
     - **Mediana de 5 avistamentos em cada trilha.** Com o rosto verdadeiro perdido, um rosto falso a 1,2 largura entrava na trilha, a janela andava e ficava deslocada pela zona morta: tremor de 0,52 pixel na troca de cena em 9:16. A mediana tira o avistamento isolado; numa linha reta, ela não muda nada. Nas pontas, a janela da mediana encolhe dos dois lados.
     - **Associação:** os pares de trilha e detecção mais próximos se juntam primeiro (antes, os rostos maiores escolhiam primeiro, e um falso maior roubava a trilha). Uma detecção só entra numa trilha a até 1,0 largura do último avistamento (antes, 1,5).
     - **Sem detecção no meio de uma cena,** a posição é interpolada entre o último avistamento antes da lacuna e o primeiro depois, em vez de ficar parada (o item 8 dizia "mantida"). A exportação conhece o futuro. Antes do primeiro e depois do último avistamento, a posição fica parada. Uma cena sem nenhum rosto fica com a janela no centro.
     - **Valores finais:** One Euro com `min_cutoff` 0,5 Hz, `beta` 2,0 e `d_cutoff` 1,0 Hz, em larguras de janela por segundo; confiança mínima 0,6; NMS 0,3; trilha com 3 avistamentos ou mais; lacuna de até 1 s numa trilha.
     - **Na calibração** (seeds 1 a 20), os 17 pares passaram: alvo dentro em 100% dos quadros, aceleração de no máximo 0,264 pixel de saída por quadro² e tremor parado 0,0.
10. **O formato e os presets de exportação.**
    - O preset Vertical (ADR 0015, item 22) escala até cobrir 1080×1920 e mantém o centro. Ele passa a ser o reenquadramento 9:16 no modo `center`.
    - Com uma operação de formato no vídeo, a proporção vem dela. O preset escolhe só o tamanho, pela regra do lado menor (ADR 0015, item 21): no 1080p, 9:16 sai 1080×1920, 1:1 sai 1080×1080 e 4:5 sai 1080×1350.
    - Se o usuário escolher o preset Vertical num vídeo com formato 1:1 ou 4:5, o Vertical vence: a saída é 9:16, com o modo e os enquadramentos fixos da operação.
    - **Nota de 2026-12-15, da S9-T04.**
      - **O tamanho de saída vem da proporção, não da janela.** A janela tem lados pares arredondados (608×1080 não é exatamente 9:16), e a conta pela janela dava 1080×1918.
      - **Com formato, os presets 1080p, 4K e Teste rápido dão o lado menor exato** (1080, 2160 e 540), ampliando quando a janela é menor, como o Vertical sempre fez. As plataformas pedem tamanhos exatos. A regra "nunca ampliar" do ADR 0015, item 21, continua valendo para os vídeos sem formato. O aviso do formato (item 15) diz quanto a imagem é ampliada.
      - **Original guarda o tamanho da janela:** 4:5 de 1920×1080 sai 864×1080.
11. **Áreas seguras.**
    - Valem as definições do ADR 0014, item 3: a área segura de título de 5% em cada lado limita as legendas, e as áreas de TikTok, Reels e Shorts são só uma sobreposição de conferência na prévia.
    - Nenhuma área nova é inventada. O reenquadramento muda o tamanho de saída, e as legendas, as sobreposições e as áreas seguras já são calculadas sobre o tamanho de saída.

### Zoom de ênfase

12. **`OpKind::Zoom`, ancorado em `Word`**, como diz a §4 ("zooms de ênfase usam `Word` ou `Source`").
    - **Parâmetros:** a escala no pico (de 1,0 a 2,0), o estilo (`smooth` ou `punch`) e o centro (`target`, que segue o alvo do reenquadramento, ou um ponto fixo em fração da janela).
    - **Forma no tempo:**
      - `smooth`: sobe em 200 ms, numa rampa em cosseno que termina no começo da palavra; fica no pico até 150 ms depois do fim da palavra; desce em 300 ms.
      - `punch`: entra de uma vez no começo da palavra e sai em 300 ms.
    - Dois zooms separados por menos de 600 ms se fundem: o pico continua de um até o outro, na maior das duas escalas.
    - Se a palavra for cortada, o zoom some da saída e fica gravado, como as legendas.
    - Uma escala fora de 1,0 a 2,0 é recusada com uma mensagem. Ela nunca é limitada em silêncio.
    - **Nota de 2026-12-15, da S9-T05: o que o item deixava em aberto.**
      - **O `punch`** fica no pico até 150 ms depois do fim da palavra e desce em 300 ms, como o `smooth`. Só a subida muda: ele entra de uma vez.
      - **A distância entre dois zooms** é medida do fim de um pico (fim da palavra + 150 ms) ao começo do pico seguinte (começo da palavra). Com 600 ms ou mais, a descida de um (300 ms) e a subida do outro (200 ms) nunca se encontram. Na fusão, o centro é o do zoom de escala maior; no empate, o do primeiro.
      - **"A palavra foi cortada"** quer dizer que o começo dela está dentro de um corte. Um zoom que perde só a rampa continua.
      - **Um zoom por palavra.** Apagar um zoom automático o marca como recusado (não volta na próxima rodada). Apagar um zoom manual o apaga.
      - **As marcas são lidas pelo formato do ADR 0017** dentro do `ae-frame`. Usar o `ae-effects` criaria um ciclo, porque ele depende da exportação nos testes.
13. **Zooms automáticos vêm das marcas `Emphasis` (ADR 0017).**
    - O comando "Zoom nas palavras marcadas" cria uma operação `Zoom` `Auto` (módulo `zoom`), `Accepted` e não fixada, para cada marca aceita. O padrão é 1,12 para `Highlight` e 1,25 para `Impact`.
    - Rodar de novo segue a §4: substitui só os zooms `Auto` não fixados. Um zoom recusado (`Rejected`) não volta para a mesma palavra. Mexer num zoom o fixa (`pinned`).
14. **A janela final de cada quadro é uma só conta.**
    - Primeiro a janela do reenquadramento (ou o quadro inteiro, sem formato). Depois o zoom a reduz pela escala, em volta do centro do zoom, limitado para ficar dentro da janela do reenquadramento.
    - O retângulo resultante (x, y, largura e altura em pixels da fonte) sai de **uma função em Rust**. A exportação e a prévia usam a mesma função: a prévia recebe os retângulos em fração do quadro, para os quadros do trecho visível.
15. **"Resolução disponível" (S9-A2).**
    - Um 9:16 de uma fonte 1920×1080 tem 608 pixels de largura para 1080 de saída. Ele já amplia 1,78 vez antes de qualquer zoom, como o preset Vertical faz hoje.
    - Por isso há dois avisos diferentes:
      - **Aviso do formato:** a janela do reenquadramento tem menos pixels que a saída. Ele aparece uma vez, na ferramenta "Imagem" e no resumo da exportação, com o fator ("a imagem será ampliada 1,78×").
      - **Aviso do zoom:** o zoom passa da resolução disponível quando a largura da janela final, em pixels da fonte, fica abaixo da largura de saída **e** abaixo da largura da janela do formato. Em outras palavras: o zoom aumenta a ampliação além do que o formato já fazia, ou cria uma ampliação que não existia.
      - O aviso do zoom dá o fator final e aparece no zoom, na timeline, no resumo da exportação, no JSON do lote e na saída da CLI.
    - Nenhum aviso bloqueia a exportação: a decisão é do usuário.
    - **Nota de 2026-12-15, da S9-T08: onde o aviso chegou.**
      - Uma conferência do item contra o código, antes do relatório, achou o aviso só na ferramenta "Imagem", no relatório do lote e no JSON da CLI.
      - O resumo da exportação passou a mostrá-lo: o diálogo de exportação pede a visão da imagem para o preset escolhido e mostra o fator do formato e o maior fator dos zooms (teste no Vitest).
      - **A timeline não mostra o aviso,** porque ela não desenha os zooms. Desenhar os zooms na timeline é trabalho novo de interface e fica nas pendências da sprint. O aviso continua visível antes de exportar, na ferramenta e no diálogo.
16. **Lugar na exportação (passo 2 da §4).**
    - Depois dos cortes e antes das sobreposições (passo 3) e das legendas (passo 4).
    - Os retângulos por quadro de saída vão ao FFmpeg num arquivo de comandos, porque o filtergraph já vai num arquivo (`CLAUDE.md` §6). O `crop` recebe x, y, largura e altura por quadro, e um `scale` bicúbico leva ao tamanho de saída.
    - A S9-T04 confere com um teste: o quadro exportado é comparado com o recorte calculado em Rust sobre o quadro da fonte. Se o `crop` com tamanho variável não funcionar no FFmpeg instalado, a alternativa e a medição entram numa nota aqui.
    - **Nota de 2026-12-15, da S9-T04, na implementação.**
      - **Primeiro a escala, depois o recorte.** A imagem inteira é escalada para que a janela fique do tamanho da saída (variante `Frame::Stretch` do plano). Depois um `crop` de tamanho fixo é movido por `sendcmd`. Assim a janela anda em passos de 1 pixel de saída, e não de 1 pixel da fonte (1,78 pixel de saída em 9:16 de 1080p). Em 4:5 e 1:1 de 1080p, a escala é 1.
      - **O recorte entra no tempo da fonte:** depois da taxa de quadros ficar constante e antes dos cortes (campo novo `video_source_filters` do grafo de cortes). O quadro `n` é o instante `n/taxa` da fonte, o mesmo dos trechos mantidos. Uma janela parada é um `crop` só. Uma janela que anda ganha um comando em cada quadro onde muda, meio quadro antes, para o arredondamento nunca cair no quadro errado. A prova com o FFmpeg 9.1 mostrou o comando valendo no quadro exato.
      - **O texto dos comandos vai no arquivo do filtergraph**, que não tem o limite da linha de comando. Uma hora de janela andando sem parar dá cerca de 5 MB.
      - **Teste** (`ae-export/tests/reframe.rs`): a fonte é um chirp cinza (`128 + 100·sin(x²/9000)`), e a posição da janela sai da correlação normalizada da linha do meio do quadro exportado com a linha da fonte. Assim o resultado não depende do ganho nem do deslocamento das conversões de cor. Uma primeira versão, com uma rampa de vermelho, errava 12 pixels por causa da conversão de matriz e faixa. Resultado: a janela no meio, num enquadramento fixo alcançado através de um corte, em 9:16, no preset Vertical e no Original, com erro de no máximo 2 pixels da fonte.
    - **Nota de 2026-12-15, da S9-T05: o zoom no passo 2.**
      - **A escala de cada quadro também é movida por `sendcmd`.** O plano mantém a imagem no tamanho mostrado. Depois, um `scale` com nome é ajustado para que a janela final (item 14) tenha o tamanho da saída, e o `crop` corta a janela. Um comando só muda a escala nos quadros em que o tamanho muda. A prova com o FFmpeg 9.1 mostrou a nova escala e o novo recorte valendo juntos no quadro exato (erro médio de 11 níveis de cinza contra 90 do quadro anterior).
      - **O mesmo caminho serve para um vídeo sem formato com zoom.** A janela é então o quadro inteiro, e o tamanho de saída é o da exportação sem formato. O preset Vertical num vídeo sem formato com zoom ganha o formato 9:16 no centro, o que dá o mesmo enquadramento que esse preset já dava.
      - **Uma escala só, a partir da fonte.** Escalar primeiro para o tamanho do formato e depois de novo para o zoom jogaria fora os pixels que a fonte tem, e o aviso do item 15 contaria pixels que não existem mais.
      - **O relatório da exportação (`ExportReport.upscale`) leva os dois avisos.** São o fator do formato e, para cada zoom que avisa, os ids, o começo do pico no tempo de saída e o fator. O relatório do lote (`FileReport.upscale`) e o JSON da CLI (`upscale`) repetem esses avisos.
17. **Prévia.**
    - O player passa a ter a proporção de saída. O `<video>` do proxy recebe uma transformação CSS (escala e translação) por quadro, no relógio dos quadros, a partir dos retângulos do backend.
    - "Mostrar o quadro inteiro" mostra a fonte inteira com a janela desenhada por cima.

### Cor

18. **`OpKind::Lut` guarda toda a cor de um vídeo:** uma operação por vídeo, `Manual`, ancorada na fonte em 0.
    - **Parâmetros:**
      - a LUT (opcional): o SHA-256 do arquivo, o título e o tamanho da grade;
      - a intensidade da LUT, de 0 a 100%: mistura entre a imagem sem LUT e com ela;
      - a exposição, de −2 a +2 EV;
      - o contraste, de −50 a +50;
      - a saturação, de 0 a 200%.
    - **Arquivos `.cube` importados** são copiados para `%APPDATA%\ParecerEdit\luts\<sha256>.cube`, como as fontes importadas (ADR 0014, item 12). O original só é lido. Um projeto que cita uma LUT ausente dá um erro que diz o título dela.
    - **Leitura do `.cube`:**
      - aceita `TITLE`, `LUT_3D_SIZE` de 2 a 65, `DOMAIN_MIN`, `DOMAIN_MAX` e comentários;
      - o vermelho varia mais rápido;
      - `LUT_1D_SIZE`, número errado de linhas ou valores ilegíveis dão erro com o número da linha.
19. **Tudo vira uma LUT 3D só, de 65³, calculada em Rust.**
    - O `eq` do FFmpeg trabalha em YUV, e a mesma conta não se reproduz com segurança na prévia. Por isso a exportação não usa o `eq`.
    - **A ordem das contas,** sobre RGB codificado em gama (BT.709), de 0 a 1:
      1. exposição: decodifica com gama 2,4, multiplica por 2^EV, codifica de volta e limita a [0, 1];
      2. LUT do usuário, com interpolação trilinear, misturada pela intensidade;
      3. contraste: `c' = (c − 0,5)·k + 0,5` em cada canal, com `k = 1 + contraste/100`, limitado a [0, 1];
      4. saturação: `c' = Y + (c − Y)·s`, com `Y` pelos pesos BT.709 sobre o RGB codificado e `s` = saturação/100, limitado a [0, 1].
    - A grade de 65³ é calculada por essa função e gravada no cache, com chave pelos parâmetros e pelo SHA-256 da LUT.
    - **A exportação** aplica a grade com `lut3d=interp=trilinear`. A conversão para RGB é explícita: a matriz e a faixa vêm da sondagem, com BT.709 e faixa limitada quando a sondagem não diz. A volta para YUV usa a mesma matriz.
    - **A prévia** aplica a mesma grade num canvas WebGL2. O shader faz a interpolação trilinear à mão, com `texelFetch` sobre uma textura de ponto flutuante de 32 bits, na mesma fórmula do `lut3d`. Isso evita o filtro linear do hardware, que em algumas GPUs tem pesos de 8 bits.
    - **Nota de 2026-12-15, da S9-T06: na implementação.**
      - **A grade vai em `%LOCALAPPDATA%\ParecerEdit\cache\colour\`**, com nome pelos parâmetros, pela versão da conta e pelo tamanho da grade. A LUT entra pelos próprios parâmetros, já que eles guardam o SHA-256 dela.
      - **A tabela é aplicada em ponto flutuante de 32 bits (`gbrpf32le`).** As duas conversões usam o `scale` com `accurate_rnd`, `full_chroma_int` e `full_chroma_inp`, que deixam o desvio médio por canal abaixo de 0,2 nível. A matriz e a faixa vêm de dois campos novos da sondagem (`color_space`, `color_range`).
      - **O caminho da grade entra no filtergraph entre aspas, com `\:` no lugar dos dois-pontos** (função `filter_path`). Um teste usa uma pasta com acento e apóstrofo.
      - **Uma cor neutra não entra na exportação.** Nenhuma volta por RGB é feita sem necessidade.
20. **Fonte HDR.**
    - Hoje a exportação não converte HDR (o tonemap só existe no proxy, em `ae-media/src/transcode.rs`). Uma exportação sem cor continua como está.
    - **Correção de 2026-12-15, da S9-T04: a frase acima está errada.** A exportação já converte HDR para SDR BT.709 com o mesmo tonemap do proxy: `plan_frame` o acrescenta a todo plano de uma fonte HDR, e a exportação usa `plan_frame`. A busca que embasou a frase procurou só nos crates de exportação, e não achou o uso dentro do `ae-media`. A consequência é mais simples do que o item previa: com ou sem cor, a saída de um vídeo HDR é SDR, e a cor sempre age sobre SDR, dos dois lados. O aviso da ferramenta "Imagem" passa a ser sobre a saída em SDR, com ou sem cor.
    - Com cor num vídeo HLG ou PQ, a exportação converte para SDR BT.709 com o **mesmo** tonemap do proxy, antes do passo 2. A prévia mostra o proxy, que já é SDR por essa conta. A LUT age então nos mesmos valores dos dois lados.
    - A ferramenta "Imagem" avisa que a saída de um vídeo HDR com cor será SDR.
    - O reenquadramento e o zoom não mudam o HDR.
    - **Nota de 2026-12-15, da S9-T08:** o aviso de saída em SDR não tinha entrado na ferramenta. Agora `frame_view` diz se a fonte é HDR, e a ferramenta mostra o aviso com ou sem cor (teste no Vitest).

### Lote e CLI

21. O formato, os enquadramentos fixos, os zooms e a cor entram em `read_edits` e `AssetEdits`. O lote e a CLI exportam o que o projeto tem, e nada é deixado de fora em silêncio. O `ae process` ganha `--reframe 9:16|1:1|4:5` (modo `center`) e `--lut <arquivo>`.
    - **Nota de 2026-12-15, da S9-T08:** as duas opções não tinham entrado na CLI e entraram agora.
      - Elas gravam no projeto o formato e a cor, como a ferramenta "Imagem" faz, antes dos passos. A LUT é importada pelo conteúdo e entra a 100 %, mantendo a exposição, o contraste e a saturação que o projeto já tem.
      - Elas valem só para o `ae process`, como o item diz, e não entram nas receitas. O editor de receitas do app não as mostra, e uma receita gravada pela CLI com elas perderia os campos ao ser salva pelo app.
      - O `accept --sprint 9` roda a CLI real com `--reframe 1:1 --lut` e confere o aviso no JSON e a LUT no projeto.

## Regras de medição (fixadas antes de medir)

22. **S9-A1.**
    - **Fonte simulada:** 1920×1080 a 30 quadros por segundo, 60 s, no tempo da fonte, sem cortes. Um rosto de 160 a 320 pixels de largura (que muda devagar), com uma caixa verdadeira por quadro.
    - **Trajetórias verdadeiras:**
      1. **parada:** o rosto fica parado no mesmo ponto;
      2. **panorâmica senoidal:** amplitude de 500 pixels, período de 12 s;
      3. **travessia:** de x = 300 a x = 1620 em 8 s, com rampa em cosseno, pausa de 4 s e volta, repetido;
      4. **troca de cena:** a cada 7 s, salta para um x sorteado entre 300 e 1620 e fica parado; as trocas são passadas ao planejador como a análise `Scenes` faria;
      5. **oclusão:** a panorâmica senoidal com 2 s sem nenhuma detecção a cada 15 s;
      6. **fonte vertical:** 1080×1920, rosto em senoide vertical de 400 pixels e período de 10 s (formatos 1:1 e 4:5 apenas).
    - **Detecções simuladas:** no ritmo do item 3 (10 por segundo e no primeiro quadro de cada cena). Cada detecção tem:
      - ruído gaussiano de 12 pixels no centro (x e y) e de 5% no tamanho;
      - 10% de detecções perdidas, ao acaso;
      - 2% de detecções falsas: posição ao acaso, confiança entre 0,6 e 0,9, tamanho parecido.
    - **Seeds fixas:** 1 a 20 para calibração (S9-T02 ajusta só com elas) e 1001 a 1010 para a medição. As seeds de medição não são usadas para ajustar nada.
    - **Formatos:** cada trajetória em 9:16, 1:1 e 4:5, menos a 6, que só tem 1:1 e 4:5.
    - **"Alvo dentro do quadro":** a caixa **verdadeira** do rosto está inteira dentro da janela daquele quadro. Contam todos os quadros, inclusive os da oclusão e os logo depois de uma troca de cena.
    - **Critério de enquadramento:** em cada par trajetória × formato, somando as 10 seeds de medição, pelo menos 98% dos quadros têm o alvo dentro. Vale o pior par, nunca a média.
    - **Jitter:** medido no centro da janela, em pixels **de saída** (o deslocamento na fonte vezes a largura de saída dividida pela largura da janela). Os 2 quadros em volta de uma troca de cena ficam fora.
      - **Aceleração:** a raiz da média quadrática da segunda diferença do centro, por quadro (`√média(Δ²x² + Δ²y²)`). **Limiar: 1,0 pixel de saída por quadro².**
      - **Tremor parado:** nos trechos em que o rosto verdadeiro está parado (trajetória 1 e os patamares da 4), a raiz da média quadrática da primeira diferença do centro. **Limiar: 0,25 pixel de saída por quadro.**
      - Os dois limiares valem em cada par trajetória × formato.
    - **Por que esses números:**
      - Com 12 pixels de ruído, a janela centrada na detecção crua treme cerca de 50 vezes acima do limiar de aceleração (√6 × 12 × 1,78 ≈ 52 pixels de saída, numa conta grosseira que ignora os quadros sem detecção).
      - A trajetória verdadeira mais rápida (panorâmica, `A·ω²` ≈ 137 px/s²) acelera menos de 0,3 pixel de saída por quadro², bem abaixo do limiar.
      - Um quarto de pixel por quadro, parado, não se vê.
    - **Controles:**
      - a janela centrada em cada detecção crua, sem suavização, **precisa** falhar os dois limiares de jitter nas trajetórias 1 a 3. Isso prova que a métrica vê o ruído;
      - a janela centrada na trajetória verdadeira **precisa** passar nos dois limiares e ter 100% dos quadros com o alvo dentro. Isso prova que as trajetórias não são impossíveis.
    - **Amostras reais:** sem o modelo (B8), não há detecções reais, e o relatório diz "não medido: B8". Com o modelo, os vídeos reais do usuário (somente leitura) entram como conjunto separado: taxa de detecção e jitter, sem verdade de referência para o enquadramento. Nenhum nome de arquivo do usuário vai para o JSON de métricas.
23. **S9-A2.**
    - Testes sobre a função do item 14, com os casos:
      - 3840×2160 para 9:16 em 1080×1920: janela de 1216×2160. Zoom de 1,10 dá 1105 pixels de largura e **nenhum** aviso; zoom de 1,15 dá 1057 pixels e **um** aviso de zoom;
      - 1920×1080 para 9:16 em 1080×1920: o aviso do formato aparece sem zoom (fator 1,78), e qualquer zoom acima de 1,0 dá o aviso de zoom;
      - 1920×1080 sem formato, em 1920×1080: zoom de 1,0 sem aviso; zoom de 1,05 com aviso;
      - escala de 2,5 é recusada com erro, não limitada.
    - **E o aviso chega ao usuário:** um teste confere o aviso no resultado da exportação e no JSON da CLI; um teste do Vitest confere o aviso na ferramenta "Imagem".
24. **S9-A3.**
    - **Ajustes de cor medidos:**
      - (a) uma LUT "teal and orange" de 33³ gerada pelo teste numa cópia em `target/`;
      - (b) exposição +1 EV, contraste +30 e saturação 150%, sem LUT;
      - (c) a LUT de (a) a 70% com os ajustes de (b).
    - **Fixtures:** a fala base, uma imagem de teste colorida (gradientes e barras, gerada pelo FFmpeg) e a fixture HLG (que passa pelo item 20). Cinco quadros por fixture, em instantes igualmente espaçados.
    - **O que se compara, por quadro amostrado:**
      - `E`: o quadro da exportação real com a cor, decodificado pelo FFmpeg para `rgb24` com matriz e faixa explícitas;
      - `B`: o mesmo quadro da exportação real **sem** a cor, decodificado igual;
      - `P`: o shader da prévia (o código real do frontend, no Edge do Playwright, em WebGL2), aplicado sobre `B` como imagem `rgb24`.
      - `B` e `E` passam pelo mesmo codificador. Comparar `P` com `E` mede a conta da cor, e não o codificador nem o decodificador do webview.
    - **Métrica:** a média da diferença absoluta sobre todos os pixels e os três canais, dividida por 255. **Critério: no máximo 1,0% em cada quadro amostrado** (vale o pior quadro, não a média). O relatório dá também o percentil 99 da diferença por pixel.
    - **Paridade sem perdas:** o shader sobre a imagem `rgb24` da fonte, comparado com o `lut3d` do FFmpeg sobre a mesma imagem com saída `rgb24` sem codificação, também fica em até 1,0%. Isso isola a conta da cor.
    - **Controles:**
      - `B` contra `E` **precisa** passar de 1,0% em cada ajuste. Isso prova que a métrica vê a cor;
      - o shader com interpolação pelo vizinho mais próximo, ou a grade deslocada em uma célula, **precisa** passar de 1,0% na paridade sem perdas, com a LUT (a). Isso prova que a métrica vê um erro de interpolação.
    - **Diagnóstico, fora do critério:** o quadro `B` tocado pelo `<video>` do Edge, sem cor, é comparado com `B` decodificado pelo FFmpeg. Isso mede a conversão de YUV para RGB do webview. Se passar de 1%, vai para as pendências como achado da prévia, e não muda o critério.

    - **Nota de 2026-12-15, da S9-T06: o `B` do critério passa pela tabela neutra.**
      - **O que a medição mostrou:**
        - Toda volta de YUV 4:2:0 para RGB e de volta para 4:2:0 reamostra o croma mais uma vez. Isso acontece mesmo com a tabela identidade, sem nenhuma cor.
        - Num quadro da imagem de teste de 320×240, sem codificar, essa volta sozinha muda a imagem em 0,84 %. Casar o método de subida do croma na exportação e na decodificação dá 0,78 %; o zscale com croma pontual, 0,74 %.
        - A perda fica nas bordas de cor: 16 % dos pixels passam de 4 níveis, p99 de 35, e a luma muda só 0,13 %.
        - Pela exportação inteira, o pior quadro da exportação sem cor contra a exportação pela tabela neutra fica assim: fala base 0,46 %, imagem colorida 1,01 %, HLG 0,19 %.
      - **O que o critério passa a comparar:** `B` é a exportação real pela tabela **neutra**. Ela faz o mesmo caminho por RGB que `E`, e assim a comparação mede a conta da cor, como o item já pretendia, e não essa segunda reamostragem.
      - **O limiar continua em 1,0 % por quadro.**
      - **O número contra a exportação sem cor continua sendo medido e relatado** (`s9a3_against_plain_*`), fora do critério. É a diferença que o usuário pode ver numa borda de cor saturada.
      - **Medição (S9-T06), com o lookup em Rust no lugar do shader, pior de 5 quadros:**

        | Ajuste | Fala base | Imagem colorida | HLG | Contra a exportação sem cor (imagem colorida) |
        |---|---|---|---|---|
        | (a) | 0,37 % | 0,47 % | 0,41 % | 0,90 % |
        | (b) | 0,45 % | 0,92 % | 0,37 % | 1,22 % |
        | (c) | 0,41 % | 0,81 % | 0,43 % | 1,15 % |

        Contra a exportação sem cor, a fala base fica entre 0,50 % e 0,58 %, e o HLG entre 0,38 % e 0,44 %.
      - **Paridade sem perdas** (`lut3d` contra o lookup em Rust): 0,157 %, 0,008 % e 0,031 %. Com a tabela deslocada em uma célula, 7,58 % (**corrigido na nota da S9-T07:** esse número veio de girar a lista inteira, o que também leva o último ponto de vermelho de cada linha para a linha seguinte de verde; o deslocamento puro de uma célula dá 0,41 %).
      - **O S9-A3 só fecha com o shader real no Playwright (S9-T07).** Nesta tarefa, o lookup em Rust ocupa o lugar dele, e o shader tem de fazer a mesma conta.
    - **Nota de 2026-12-15, da S9-T07: o shader real, a volta ao `B` fixado e os controles.**
      - **A troca de `B` da nota anterior fica retirada.** Ela foi escrita depois de ver os números contra a exportação sem cor, e este item foi fixado antes de medir. O S9-A3 pede "o mesmo resultado na prévia e na exportação", e a prévia aplica a cor sobre o vídeo decodificado, sem passar de novo por 4:2:0. Por isso o critério volta a ser o do texto original: `P` é o shader sobre a exportação **sem** cor, contra `E`. O número pela tabela neutra continua medido, como diagnóstico.
      - **Como se mede.** `cargo xtask accept --sprint 9` roda o teste ignorado `dump_frames_for_the_preview_shader` (`ae-export/tests/colour.rs`), que grava os quadros `rgb24` e as tabelas em `target/accept/sprint09/cor/`. Depois roda `e2e/colour-parity.spec.ts` no Edge, que executa o `ColourRenderer` do player (o mesmo código da prévia): a página do teste marca `window.__colourMeasurement`, e o `main.tsx` entrega o renderizador em vez de abrir o app.
      - **Medição, pior de 5 quadros, shader contra `E`:**

        | Ajuste | Fala base | Imagem colorida | HLG | Diagnóstico: pela tabela neutra (imagem colorida) |
        |---|---|---|---|---|
        | (a) | 0,46 % | 0,87 % | 0,42 % | 0,46 % |
        | (b) | 0,58 % | **1,22 %** | 0,38 % | 0,92 % |
        | (c) | 0,55 % | **1,15 %** | 0,44 % | 0,81 % |

        O controle `B` contra `E` passa de 1 % em todos os casos (o menor é 3,06 %). Sem perdas, o shader contra o `lut3d` dá 0,156 %, 0,008 % e 0,030 %, com nenhum pixel a mais de 1 nível. São os números do lookup em Rust: o shader faz a conta do `lut3d`.
      - **Resultado: o S9-A3 não fecha na imagem colorida nos ajustes (b) e (c).**
        - **Causa:** a exportação sai em 4:2:0. Para aplicar a cor, ela sobe o croma para RGB e desce de novo, e a cor mexe nas bordas de cor saturada antes da descida. A prévia mostra o croma inteiro.
        - **Abordagens já medidas na S9-T06**, só na volta por RGB: 0,84 % com o método padrão, 0,78 % casando o método de subida do croma, 0,74 % com o zscale de croma pontual. Nenhuma tira o excesso de 0,22 ponto.
        - Na fala base e no HLG, que são filmagem, a diferença fica abaixo de 0,6 %. A imagem colorida é um caso sintético extremo, com bordas de cor saturada em 320×240.
        - **Critério proposto,** registrado como o protocolo pede (`CLAUDE.md` §1, "Bloqueios e impasses"): até 1 % contra a exportação sem cor nos quadros de filmagem, e até 1 % contra a exportação pela tabela neutra em imagens sintéticas de barras. O critério original continua no `accept`, que marca a métrica da imagem colorida como reprovada, como a Sprint 5 fez com o S5-A2. A sprint só fica `CONCLUÍDA COM RESSALVAS` se a medição não fechar até o 3º ciclo de auditoria.
      - **Nota de 2026-12-15, do 1º ciclo de auditoria: mais uma alternativa medida e outra descartada.**
        - A auditoria pediu alternativas que não fossem variantes da subida do croma.
        - **Prévia que imita o 4:2:0 (medida).** No diagnóstico `s9a3_preview_420_*` de `e2e/colour-parity.spec.ts`, o resultado do shader passa por YCbCr BT.709 de faixa limitada, com o croma pela média de 2×2 e de volta por interpolação bilinear, arredondado a 8 bits. O resultado piora na imagem colorida: 1,01 %, 1,38 % e 1,27 %, contra 0,87 %, 1,22 % e 1,15 % sem a imitação. Na fala vai de 0,58 % para 0,64 %. Imitar o croma sem o mesmo filtro e sem a compressão do codificador soma um erro novo, em vez de reproduzir o da exportação. Fica descartada.
        - **Exportação em 4:4:4 quando há cor (descartada sem medir).** A saída é H.264 para redes sociais e players comuns, e o perfil 4:4:4 do H.264 não é aceito pelo Instagram nem pelo TikTok e não toca na maioria dos players e celulares. Trocar o formato de saída só para fechar a medição tiraria do usuário o arquivo que ele exporta para publicar.
        - O critério original continua no `accept`. O que fica aberto é a ressalva acima.
      - **Nota de 2026-12-15, do 3º ciclo de auditoria: a alternativa adotada.**
        - **No produto:** a exportação continua em H.264 4:2:0, e a prévia continua com o shader atual, que faz a conta do `lut3d` com o croma inteiro. O desvio de até 1,22 % na imagem colorida fica como ressalva da Sprint 9 e como pendência do relatório.
        - **Sobre o critério proposto:** a divisão entre "filmagem" e "imagens sintéticas de barras" foi escrita depois de ver os números, e a parte das imagens sintéticas foi feita sob medida para o caso que reprova. Ela usa a mesma comparação pela tabela neutra que a nota da S9-T07 retirou do `B`. Por isso ela não vale como critério cumprido. Fica só como proposta, e a sprint fecha como `CONCLUÍDA COM RESSALVAS`, nunca como `CONCLUÍDA`.
      - **Os controles fixados antes de medir falharam,** e isso é um achado da medição:
        - o vizinho mais próximo deu 0,26 % e a tabela deslocada em uma célula deu 0,41 %, e os dois precisavam passar de 1 %;
        - numa tabela de 65 pontos, uma célula vale 4 níveis e meia célula vale 2, e a média de 1 % não vê nenhuma das duas;
        - portanto a paridade sem perdas de até 1 % na média não prova sozinha que o shader faz a conta do `lut3d`.
      - **Controle novo, escrito depois dessa medição** (por isso dito aqui): o maior desvio de um pixel. O shader fica em no máximo 1 nível nos três ajustes (o arredondamento do último bit). O vizinho mais próximo dá 3 e a tabela deslocada dá 4, os dois acima de 1. Ele se soma ao critério de 1 %, não o substitui, e nada fica mais frouxo. O teste em Rust da paridade sem perdas passou a usar o mesmo controle.
      - **Diagnóstico do decodificador do webview** (o `<video>` do Edge contra o FFmpeg, sem cor, no quadro certo; os vizinhos dão o dobro ou mais): fala 0,59 %, HLG 0,67 %, imagem colorida 4,03 %, com o verde 1,5 nível acima. Passa de 1 % na imagem colorida e vai para as pendências como achado da prévia: a prévia do app soma esse desvio ao do S9-A3. O critério não muda.

## Alternativas consideradas

- **`ort` com ONNX Runtime:** é o que a §10 cita, mas o binário vem de fora da §15 (item 1).
- **Suavização causal (One Euro numa passada):** atrasa a janela, e numa troca de cena a janela desliza pelo plano seguinte. Isso gastaria a margem dos 98%. A exportação conhece o vídeo inteiro, então não precisa ser causal (item 9).
- **Gravar o caminho da janela:** ficaria velho a cada mudança de corte ou de detecção. Derivar segue o ducking (item 7).
- **`eq` do FFmpeg na exportação e uma conta parecida na prévia:** o `eq` trabalha em YUV, e a paridade de 1% dependeria de reproduzir essa conta no shader. Uma grade só, com a mesma interpolação dos dois lados, tira essa dúvida (item 19).
- **Avisar sempre que a janela tiver menos pixels que a saída:** todo 9:16 de 1080p avisaria, inclusive sem zoom. O aviso deixaria de dizer algo útil sobre o zoom (item 15).

## Consequências

- O `OpKind` já tinha `Zoom`, `Reframe` e `Lut`. Nenhum schema muda: os parâmetros vão em `params`, como nas sprints anteriores. `AnalysisKind::Faces` entra com o modelo (nota do item 4).
- **Dez arquivos de mock do e2e** (os oito que já existiam e os novos `image-tool.spec.ts` e `frame-preview.spec.ts`): todos ganham as visões novas (formato, retângulos, cor, aviso do zoom). Na Sprint 7, um mock faltando quebrou o Playwright.
- A ferramenta "Imagem" é nova no painel lateral: formato, enquadramento, zoom e cor.
- **Crate novo, `ae-frame`:** as contas do passo 2 (janela, trilha do rosto, suavização e, depois, zoom e cor), sem depender do Tauri nem do FFmpeg. O app, o lote e a CLI chamam as mesmas funções (`ESPECIFICACAO.md` §2.1 permite criar crates com ADR).
- **Ficam pendentes, se não fecharem nesta sprint:**
  - a detecção de rosto real, enquanto o B8 estiver aberto;
  - as medições com vídeos reais, pelo mesmo motivo;
  - a cor por trecho (aqui ela vale para o vídeo inteiro);
  - um rolloff nos realces da exposição (aqui o valor é limitado a 1).
