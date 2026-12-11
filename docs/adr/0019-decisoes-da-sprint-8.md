# ADR 0019 — Decisões da Sprint 8 (música, ducking e timeline multipista)

- **Status:** aceito
- **Data:** 2026-12-11
- **Sprint:** 8

## Contexto

A Sprint 8 traz:

- a faixa de música com ducking;
- as sobreposições de vídeo (B-roll e logo), ancoradas na timeline;
- a timeline multipista, onde tudo se move, se apara e se exclui.

Os critérios são:

- **S8-A1 [M]:** a música fica pelo menos 10 dB abaixo durante a fala, sem cliques;
- **S8-A2:** as duas âncoras se comportam como devem;
- **S8-A3 [M]:** 6 faixas e 2 h a 60 fps.

As regras de medição ficam escritas aqui antes da primeira medição, como na Sprint 6.

## Decisão

### Modelo

1. **`Anchor::Timeline` ganha `asset_id`.**
   - A edição é feita mídia a mídia: cada vídeo importado tem a sua timeline editada e a sua exportação. Uma operação de timeline pertence à timeline de um vídeo.
   - A especificação escreve `Timeline { at }`. O código já acrescentou `asset_id` a `Word` pelo mesmo motivo. Nenhum dado gravado usa `Timeline` até aqui: só dois `match` o citam, sem gravar nada.
   - Com o `asset_id`, a coluna `asset_id` da tabela `operation` é preenchida, e `operations(Some(asset))` devolve essas operações.
2. **Nas operações ancoradas na timeline, `range` é tempo de saída.**
   - Isso vale para `Music`, `Overlay` e os parâmetros do `Ducking`. O tempo é em microssegundos da timeline editada daquele vídeo, no mesmo campo e na mesma coluna.
   - O invariante 2 diz que toda operação guarda o tempo na mídia original. A `ESPECIFICACAO.md` §3 abre a exceção para estas: "música, B-roll, logo e vinhetas usam `Timeline`". Uma música ou um logo ficam no lugar da timeline quando os cortes mudam. É isso que o S8-A2 testa.
   - Quem lê `range` como tempo da fonte (cortes, ganhos, legendas, efeitos, reprocessamento, histórico) filtra pelo tipo de operação antes. Esses tipos nunca são ancorados na timeline. Um teste confere que nenhum deles lê uma operação de timeline.
   - **Nota de 2026-12-11, da auditoria:** o teste (`crates/ae-tracks/tests/music.rs`) confere isso só para os cortes e os ganhos. Os efeitos filtram por `OpKind::Sfx` e `OpKind::Emphasis` (`ae-effects/src/project.rs`), e o reprocessamento só substitui operações `Auto` do próprio módulo (`ae-cuts/src/reprocess.rs`), enquanto música, sobreposições e ducking são `Manual`. As legendas leem as palavras da transcrição, não o `range` de outras operações.
   - Quando os cortes encurtam a timeline, uma operação que passa do fim fica gravada. Ela é aparada na exportação e na prévia, e a timeline a mostra como fora do vídeo. Nada é apagado em silêncio.
3. **Arquivos de música e de sobreposição.**
   - **Referências nas operações:** caminho, `fast_hash` e o que a sondagem do FFprobe deu (duração, se tem imagem e som, largura e altura). Esses arquivos não viram `MediaAsset`: a lista de mídias continua sendo a dos vídeos a editar, e a análise (VAD, transcrição, cenas) não roda sobre eles.
   - **Somente leitura.** Um arquivo ausente, ou com outro `fast_hash`, é um erro que dá o nome dele: na prévia, na exportação e no lote.
   - A troca de caminho (relink) dessas referências fica pendente. Por enquanto, o usuário exclui a referência e adiciona o arquivo de novo.
   - O aviso de arquivo só na nuvem (OneDrive) da importação vale também aqui.
   - A trava "a exportação nunca grava por cima de uma fonte" passa a valer para todas as entradas: o vídeo, as músicas e as sobreposições.

### Música

4. **`OpKind::Music`:** um trecho de música na faixa de música.
   - **Parâmetros:** a referência ao arquivo, a entrada dentro do arquivo (aparar o começo), o volume em dB (de −40 a +6), o fade de entrada e o de saída em ms, e se o ducking vale para o trecho (padrão: sim).
   - O `range` é o lugar do trecho na timeline. A duração não passa do que resta do arquivo depois da entrada.
   - Há uma faixa de música só. Dois trechos não se sobrepõem: mover ou aparar um trecho por cima de outro é recusado com `Conflict`.
   - Toda borda de trecho ganha um fade mínimo de 10 ms (cosseno elevado), mesmo com o fade do usuário em 0. Um corte no meio de uma onda estala.
   - O volume por trecho, o volume de cada efeito (Sprint 7) e o ganho da cadeia de voz (Sprint 5) cumprem a linha "volume independente para voz, música e efeitos" da §11.
5. **Decodificação em fluxo.**
   - Na exportação, cada trecho é lido por um FFmpeg com `-ss`, `-t`, `-f f32le -ar 48000 -ac 2 pipe:1`, conforme a mixagem avança.
   - Nada de cache em PCM: estéreo f32 a 48 kHz ocupa 1,4 GB por hora. A memória fica limitada ao bloco que está sendo misturado (o S6-A1 continua valendo).
   - O caminho do arquivo vai como argumento do processo, nunca para uma biblioteca C.
6. **O bus da exportação passa a ser música e efeitos.**
   - A música (passo 6, já com o ducking) e os efeitos (passo 7) são somados no mesmo bus estéreo em tempo de saída, codificado em FLAC.
   - O bus entra na exportação no lugar que o ADR 0017 (itens 12 e 13) definiu: depois da modelagem da voz e antes do ganho final e do limitador. As duas passadas de medição do loudness incluem o bus.
   - O ducking só age sobre a música. Os efeitos já evitam a fala pelas regras da Sprint 7.
   - Os ganhos (volume, fades, ducking) são calculados por amostra absoluta da saída, nunca por bloco, para que a fronteira entre dois blocos não estale.

### Ducking

7. **O envelope é derivado, não gravado.**
   - Ele é calculado a cada renderização e a cada visão, a partir dos cortes atuais, da VAD do vídeo (`VadParams::default()`) e de `speech_in_output`. É a mesma ideia dos blocos de legenda, que derivam das palavras que sobrevivem.
   - Quando um corte muda, o envelope acompanha a fala: abaixa onde a fala entrou e solta onde a fala foi cortada.
   - Gravar o envelope em tempo de saída o deixaria velho no primeiro corte.
8. **Regiões e forma.**
   - Os trechos de fala em tempo de saída são unidos quando o intervalo entre eles é menor que `ataque + soltura + 300 ms`. Assim a música não bombeia entre duas frases.
   - Cada região une um ou mais trechos de fala:
     - a música desce durante o ataque, que **termina** no começo da fala;
     - fica na profundidade até o fim da fala;
     - sobe durante a soltura, que **começa** no fim da fala.
   - A VAD é conhecida de antemão, então o ataque pode antecipar a fala.
   - As rampas são em cosseno elevado sobre a amplitude linear.
   - **Padrões:** profundidade de 15 dB (o usuário escolhe de 6 a 30), ataque de 250 ms e soltura de 500 ms (de 50 a 2000 ms cada).
9. **O que se grava.**
   - **Ajustes gerais:** uma operação `Ducking` por vídeo, `Manual`, ancorada na timeline em 0, com profundidade, ataque, soltura e `enabled`. Sem ela, valem os padrões.
   - **Ajuste de uma região:** uma operação `Ducking` ancorada na **fonte**, no começo do primeiro trecho de fala da região, com profundidade própria ou desligada.
     - Por estar ancorada na fonte, ela segue a fala quando os cortes mudam. Ela vale para a região que contiver aquele instante da fonte.
     - Se a fala for cortada, o ajuste fica gravado sem efeito e volta se o corte for desfeito.
   - É assim que o envelope fica editável: arrastar a região na faixa de música muda a profundidade dela.
   - Cada mudança é um comando e pode ser desfeita.
10. **Sem VAD, sem ducking silencioso.**
    - Um vídeo com som e com a VAD ainda não pronta dá `NotAnalysed` quando há música com ducking, na exportação e na visão.
    - Um vídeo sem som não tem fala, e a música não desce.

### Sobreposições

11. **`OpKind::Overlay`:** B-roll (vídeo) ou imagem (logo, PNG com transparência), ancorada na timeline.
    - **Parâmetros:**
      - a referência ao arquivo e o tipo (vídeo ou imagem);
      - a entrada dentro do vídeo;
      - o centro (x e y, em fração do quadro);
      - a largura (em fração da largura de saída, com a proporção do arquivo mantida);
      - a opacidade;
      - a camada (0 em baixo).
    - O `range` é o lugar na timeline.
    - Um B-roll não passa do que resta do vídeo depois da entrada. Uma imagem vale por qualquer duração.
    - **O som do B-roll não entra na mixagem.** Ele cobre a imagem, enquanto a fala do vídeo principal continua. Dar som ao B-roll fica pendente.
12. **Lugar na exportação (passo 3 da §4).**
    - A sobreposição entra depois dos cortes e das transformações de vídeo e antes das legendas queimadas, que ficam por cima. Há teste para isso.
    - O FFmpeg a aplica com `overlay`, entre os instantes da timeline, com alfa e opacidade. O filtergraph já vai num arquivo.
13. **Prévia.**
    - Um `<video>` ou `<img>` por sobreposição, posto sobre o player e acertado no relógio dos quadros, como a prévia dos efeitos.
    - Um arquivo que o webview não toca dá um aviso que diz o nome dele, uma vez, e a área fica marcada como "prévia indisponível". Nada falso é desenhado no lugar.
14. **Prévia da música.**
    - Um `<audio>` por trecho, sincronizado como a voz tratada da Sprint 5: correção pela velocidade e sem seek durante a reprodução.
    - Um `GainNode` aplica o volume, os fades e o envelope do ducking, calculados pela mesma função que a exportação usa. O backend envia os pontos do envelope.

### Timeline multipista

15. **As seis faixas:**
    1. vídeo (miniaturas e cortes);
    2. sobreposições, camada 0 (B-roll);
    3. sobreposições, camada 1 (logo);
    4. música, com o envelope do ducking desenhado;
    5. efeitos;
    6. legendas (os blocos).
    - Uma camada a mais de sobreposição ganha mais uma faixa.
16. **Mover, aparar e excluir.**
    - **Música e sobreposições:** arrastar move; arrastar a borda apara; a tecla Delete exclui o selecionado.
    - **Efeitos:** move e apara pelo `set_timing` da Sprint 7.
    - **Legendas:** um bloco segue as suas palavras (é a outra âncora do S8-A2), então não se move solto no tempo.
      - Arrastar a borda entre dois blocos passa palavras de um para o outro, até o limite de palavra mais próximo, pelo `set_blocks` da Sprint 4.
      - Delete esconde o bloco: o bloco fica fixado com `hidden`, a exportação e a prévia não o desenham, e desfazer o traz de volta.
    - **Vídeo:** aparar a borda corta o começo ou o fim. Delete sobre um intervalo selecionado vira um corte manual.
    - Cada gesto grava **um** comando, no fim do arraste, nunca um por movimento do ponteiro.
    - Só o intervalo visível é desenhado.
    - **Nota de 2026-12-11, na implementação.**
      - **A timeline continua no tempo da fonte**, como o player, os cortes e os efeitos desde a Sprint 2. Os itens em tempo de saída (música, sobreposições, regiões do ducking, blocos de legenda) são desenhados no ponto da fonte que a saída mostra, pelos cortes aceitos. Um item que atravessa um corte aparece por cima do corte, que fica sombreado. Ao arrastar, a conta é feita no tempo de saída.
      - **O envelope do ducking** ocupa a faixa estreita do alto da faixa de música. Arrastar ali para cima ou para baixo muda a profundidade da região (0,5 dB por pixel, de 6 a 30 dB). Delete com a região escolhida a desliga. O painel lista as regiões ajustadas, cada uma com "voltar ao padrão".
      - **Efeitos:** aparar só encurta o som. A visão dos efeitos ganha o deslocamento atual (`offsetMs`), que o arraste soma.
      - **Vídeo:** arrastar a borda do começo ou do fim da mídia corta até ali. Shift + arrastar marca um trecho, e Delete o corta.
      - **Sobreposições na prévia:** os arquivos ausentes não são carregados. Eles aparecem só na timeline e no painel, marcados como ausentes.
      - **O aviso de OneDrive** de um arquivo acabado de adicionar aparece no painel de faixas, como na importação.
      - **Uma aba nova, "Faixas",** no painel lateral adiciona música e sobreposições no ponto do cursor (em tempo de saída) e ajusta volume, fades, ducking e posição.

### Batida (opcional)

17. **Detecção de batida em DSP próprio**, sem modelo nem biblioteca nova:
    - fluxo de energia por bandas sobre a música decodificada em mono a 11 025 Hz;
    - andamento por autocorrelação entre 60 e 180 BPM;
    - fase pela soma dos picos.
    - As batidas aparecem como marcas na faixa de música e servem de ímã ao mover os trechos.
    - O alinhamento de cortes à batida só entra completo: respeitando os limites das palavras, como um comando só, que se desfaz. Senão, fica atrás de uma feature flag desligada e vai para as pendências.
    - **Nota de 2026-12-11, na implementação.**
      - A batida é achada ao adicionar a música, nos primeiros 120 s do arquivo (cerca de meio segundo), e guardada com a operação como uma grade: andamento, primeira batida e período. Uma música sem batida firme (ruído, tom contínuo, fala) ou com menos de 10 s não ganha grade, e nada aparece.
      - Antes da autocorrelação, o fluxo é suavizado por 5 quadros. Sem isso, um período que cai entre dois atrasos inteiros (120 BPM = 21,5 quadros) perdia para o dobro (60 BPM). Uma leve preferência por andamentos perto de 120 BPM desempata entre um andamento e o seu dobro. Período e fase são refinados juntos sobre o trecho inteiro.
      - Medido em faixas de clique sobre ruído rosa 20 dB abaixo, geradas pelo FFmpeg: 120 BPM com erro máximo de 0,9 ms por batida; 96 BPM com 5,4 ms.
      - **Correção do 2º ciclo de auditoria.** Na primeira versão, o ruído vinha sem seed, e os limiares (autocorrelação e força mínimas de 0,1) deixavam passar grades falsas em ruído rosa em cerca de 1 rodada em 4 (58,9 a 137,5 BPM). Uma sonda (`probe_noise_and_clicks`, ignorada por padrão) mediu ruído rosa, branco e marrom, em dois níveis e com 20 seeds: a confiança chega a 0,139 no máximo, e o contraste (força nas batidas sobre a média do fluxo) a 2,09. Nos cliques, a confiança fica entre 0,86 e 0,99, e o contraste entre 11,8 e 19,2, mesmo com ruído tão alto quanto os cliques. Os limiares passaram a confiança ≥ 0,3 e contraste ≥ 3,0, e a grade fica presa a 60–180 BPM. O teste agora exige nenhuma batida em 60 ruídos de seed fixa (3 cores, 2 níveis, 10 seeds) e acha os 120 BPM sob ruído tão alto quanto os cliques. Os cliques não são música real: uma música de batida fraca pode ficar sem grade, o que só tira as marcas e o ímã.
      - **Correção do 3º ciclo de auditoria.** A calibração usou só ruídos de 30 s. Com seeds fora da amostra, o auditor achou grades em 7,5% dos ruídos de 4,5 s, 4,2% dos de 5 s, 0,8% dos de 6 s e nenhuma a partir de 8 s; em 30 s, fora da amostra, a confiança chegou a 0,196 e o contraste a 2,44, ainda abaixo dos limiares. A batida passou a ser julgada só em trechos de 10 s ou mais, e um teste confere ruídos de 4,5 a 12 s com seeds 101 a 110. O auditor também gerou 14 faixas sintéticas parecidas com música (96 a 170 BPM, piano, swing, ruído por cima): todas as que têm batida ganharam grade, com confiança mínima de 0,448 e contraste mínimo de 6,8.
      - Um erro de oitava fica conhecido: uma música sintética a 170 BPM sai com 85 BPM, pela preferência por andamentos perto de 120. A grade ainda cai nas batidas, uma sim, uma não.
      - O ímã vale para sobreposições e efeitos: o começo (ou, se não, o fim) de um trecho movido, ou a borda aparada, para na batida a até 8 px. Alt solta o ímã. A música não para nas próprias batidas.
      - **O alinhamento de cortes à batida não foi feito nesta sprint.** Nenhum controle dele existe na interface, então não há flag a esconder. Ele fica nas pendências.

### Lote e CLI

18. As músicas, o ducking e as sobreposições entram em `read_edits` e `AssetEdits`. O lote e a CLI exportam o que o projeto tem, e nada é deixado de fora em silêncio.

## Regras de medição (fixadas antes de medir)

19. **S8-A1.**
    - **Música de teste:** uma senoide de 220 Hz em nível constante, gerada pelo teste numa cópia em `target/`, para que as janelas meçam o envelope e não a dinâmica da música.
    - **Fala:** as fixtures de fala, com os cortes aceitos.
    - **O que se mede:** o bus como o caminho de exportação o grava (FLAC), decodificado de volta pelo FFmpeg. Nada de reimplementar a mixagem no teste.
    - **"Durante a fala":** os trechos de fala inteiros (`VadParams::default()` levados por `speech_in_output`), sem aparar o começo. O envelope precisa chegar à profundidade antes da fala.
    - **"Sem fala":** os trechos sem fala a mais de `soltura` depois do fim de uma região e a mais de `ataque` antes do começo da próxima.
      - Os intervalos curtos que ficam abaixados de propósito (item 8) não entram e são contados no relatório.
    - **Nível:** RMS em janelas de 50 ms.
      - **Critério:** a janela **mais alta** de música durante a fala fica pelo menos 10 dB abaixo da **mediana** das janelas sem fala.
    - **Cliques:** o bus passa por um passa-altas Butterworth de 4ª ordem em 2 kHz. O pico do resíduo, em relação ao pico da senoide sem fala, fica em no máximo −50 dB.
      - **Controle:** o mesmo bus com o envelope em degraus (sem rampa) e com bordas de trecho sem fade **precisa** passar de −50 dB. Isso prova que a métrica vê um clique.
    - **Nota de 2026-12-11, depois da primeira rodada.** Ela mostrou um caso que a regra não previa. Com os cortes Balanced, todo intervalo entre frases fica abaixo de `ataque + soltura + 300 ms`, então a fala inteira vira uma região só. A música só volta antes da primeira e depois da última frase, e ali sobram menos de 50 ms. Não existem janelas "sem fala" para medir.
      - O nível "sem fala" passa a ser o da mesma música sem ducking (a mediana das janelas de 50 ms), medido nas mesmas condições e pelo mesmo caminho em FLAC. Com uma senoide constante, é o mesmo número que a mediana das janelas em que a música voltou.
      - Cada fixture é medida duas vezes: sem cortes e com os cortes Balanced.
      - Sem cortes, a música precisa voltar entre as frases: pelo menos 20 janelas, e a mediana delas a no máximo 0,5 dB do nível sem ducking. Isso exercita a soltura e as transições.
      - O critério de 10 dB e o de −50 dB não mudam.
20. **S8-A2.**
    - Um projeto com um B-roll ancorado na timeline em 10 s e uma legenda numa palavra da fonte.
    - Um corte de 3 s é acrescentado antes dos dois.
    - **Critério:** o B-roll fica em 10 s na saída, e a legenda chega 3 s mais cedo. Isso vale no modelo e numa exportação real:
      - o quadro em 10,5 s tem a cor sólida do B-roll;
      - o quadro em 9,5 s não tem;
      - o teste roda com `AE_REQUIRE_H264`.
21. **S8-A3.**
    - É a mesma regra do S2-A7, sem nada relativo a uma linha de base: ≥ 58 fps e no máximo 5% de quadros acima de 25 ms, em 300 quadros de rolagem.
    - O teste usa as seis faixas do item 15 e 2 h de mídia.
    - **Mock denso:**
      - uma região de ducking a cada 8 s (cerca de 900);
      - 2 400 blocos de legenda;
      - 480 efeitos;
      - 120 sobreposições em duas camadas;
      - 30 trechos de música.
    - O teste roda no Playwright, no mesmo Edge do S2-A7.

## Consequências

- O bus da Sprint 7 passa a se chamar "bus de acompanhamento" no código onde soma música e efeitos. O arquivo continua sendo FLAC, e o lugar na cadeia não muda.
- **Seis arquivos de mock do e2e:** todos ganham as visões novas (música, sobreposições, envelope). Na Sprint 7, um mock faltando quebrou o Playwright.
- **Ficam pendentes:**
  - a troca de caminho das referências de música e de sobreposição;
  - o som do B-roll;
  - o alinhamento de cortes à batida, se não fechar completo.
