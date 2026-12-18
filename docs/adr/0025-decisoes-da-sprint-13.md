# ADR 0025 — Decisões da Sprint 13 (sequência de vários vídeos)

- **Status:** aceito
- **Data:** 2026-12-16
- **Sprint:** 13

## Contexto

A Sprint 12 deixou a timeline de **um** vídeo no tempo editado (ADR 0024). A Sprint 13 fecha o pedido do usuário (`DECISOES.md`, item 15): vários vídeos em sequência, com dividir, reordenar, apagar com ripple e aparar.

Até aqui, tudo é de um vídeo só:

- as operações têm sempre um `asset_id` (`Anchor`, `asset_of`), e o mapa de tempo (`TimeMap`) é de uma fonte;
- o player toca um `<video>` com o proxy do vídeo e pula os cortes no mesmo elemento;
- a exportação (`export_edited`) lê uma entrada;
- o intercâmbio (`ae-interop::Program`) descreve uma fonte;
- a música e as sobreposições ficam no tempo editado de um vídeo (`Anchor::Timeline`).

O esquema do projeto não muda desde a v1 (`user_version` 3). Recursos novos entram como tipos novos de operação, e uma versão antiga recusa com mensagem o projeto que os usa (ADR 0023, item 17). Uma v2.0 lê `kind` com `enum_from_text`: um tipo desconhecido falha com "unknown variant" na leitura das operações daquele vídeo, do projeto inteiro e da pilha de desfazer que o contém.

Os critérios são S13-A1 a S13-A5 (`docs/SPRINTS.md`). Este ADR fixa as decisões e as regras de medição antes de qualquer código e de qualquer medição.

## Decisão

### Modelo

1. **Clipe de sequência.** Uma operação nova, `OpKind::Clip`, uma linha por clipe:
   - `anchor: Anchor::Source { asset_id, at: entrada }` e `range: entrada..saída`, em µs da fonte;
   - `params: { "rank": i64 }`, a ordem na sequência;
   - origem `Manual`, estado `Accepted`, fixada.
   A posição na sequência nunca é gravada: é sempre a soma das durações de saída dos clipes anteriores (invariante 2). O mesmo trecho pode aparecer mais de uma vez, e em qualquer ordem. A linha passa pelos `Change` de hoje (Insert, Update, Delete), pela checagem de conflito (`expect_stored`), pela chave estrangeira do vídeo e pela pilha de desfazer do projeto, sem código novo de persistência.
2. **Ordem.** `rank` com folga de 2^20 entre vizinhos. Mover um clipe é um único `Update` com o ponto médio entre os novos vizinhos. Quando não há folga, o mesmo comando renumera todos os clipes. Empate de `rank` desempata pelo `id`.
3. **Cortes dentro do clipe.** Os cortes do vídeo (as operações `Cut` de hoje, por vídeo) continuam valendo dentro de cada clipe e fecham o espaço. A duração de saída de um clipe é a duração de saída de `[entrada, saída)` pelo `TimeMap` do vídeo. Um clipe todo dentro de cortes tem duração 0: aparece como uma emenda e não entra na exportação.
4. **Mapa da sequência.** `ae_core::sequence::SequenceMap` converte o tempo da sequência em (clipe, tempo da fonte) e de volta, por busca binária sobre o início acumulado de cada clipe e, dentro dele, pelo `TimeMap` do vídeo. Um espelho em TypeScript (`features/timeline/sequence.ts`) segue o mesmo contrato, como `timemap.ts` segue o `TimeMap`.
5. **Operações da sequência inteira.** Uma variante nova de âncora, `Anchor::Sequence { at }`, gravada com `asset_id` nulo (a coluna aceita nulo). Nesta sprint ela só serve à música da sequência (item 18). `asset_of` passa a devolver `Option`, e as leituras por vídeo não veem essas linhas.

### Quando existe uma sequência

6. **Gatilho.** O projeto usa a sequência quando tem pelo menos uma operação `Clip`. Ela nasce de dois gestos só:
   - "Montar sequência", que põe um clipe por vídeo, inteiro, na ordem de importação;
   - arrastar um vídeo da lista de mídia para a timeline.
     - Esclarecimento do S13-T04: o primeiro arrasto monta, num comando só, o vídeo da tela inteiro e o vídeo arrastado do lado em que foi solto (`ae_sequence::start`).
     - Inserir só o arrastado tiraria da timeline o vídeo que estava nela.
     - Esclarecimento do S13-T04: o arrasto da lista usa eventos de ponteiro (`videoDrag.ts`), não o arrastar e soltar do HTML. No Windows, o Tauri 2 recebe os arquivos soltos na janela (a importação por arrasto), e enquanto isso o WebView2 não entrega `dragover` nem `drop` à página.
   Num projeto sem sequência, a timeline trabalha como na Sprint 12, e as divisões continuam só na sessão (histórico de `splits.ts`). Dividir não cria a sequência sozinho: a v2.0 só passa a recusar um projeto quando o usuário montou uma sequência. Isso muda a previsão do ADR 0024, item 4 ("as divisões viram clipes de sequência"): só as divisões feitas **dentro** de uma sequência são gravadas (ver "Consequências").
7. **Desmontar.** "Desfazer a sequência" apaga, num comando só que Ctrl+Z desfaz, todos os clipes e toda operação da sequência inteira (`Anchor::Sequence`, a música do item 18). O projeto volta a ser lido pela v2.0.
    - Esclarecimento do S13-T03: sem apagar a música da sequência, a v2.0 continuaria recusando o projeto pela âncora desconhecida.
    - O teste do S13-A5 grava uma operação com essa âncora antes de "Desfazer" para cobrir o caso.
8. **Importar.** Com uma sequência, um vídeo importado entra como clipe no fim. Sem sequência, a importação continua como hoje.

### Edição dentro da sequência

9. **Qual gesto grava o quê.** Na sequência, os gestos editam os clipes, não os cortes do vídeo, porque o mesmo vídeo pode estar em mais de um clipe:
   - **dividir** (S, Ctrl+B): `Update` da saída do clipe e `Insert` do clipe da direita, com o `rank` do meio;
   - **apagar** (Delete): `Delete` do clipe; o resto encosta;
   - **aparar a borda**: `Update` da entrada ou da saída, dentro de `[0, duração da fonte]` e com pelo menos 40 ms de saída;
   - **mover** (arrastar o corpo): `Update` do `rank`, com ripple;
   - **marcar e apagar um trecho** (Shift + arrastar, Delete): divide os clipes nas pontas do trecho e apaga os pedaços de dentro, num comando só.
   As sugestões de corte e os cortes aceitos do vídeo (silêncios, vícios) continuam sendo do vídeo e valem em todos os clipes dele. Eles são editados como hoje: no painel de cortes, na revisão, pelo texto, e pela borda âmbar de uma sugestão dentro do clipe.
10. **Escolher.** Um clique num clipe escolhe o vídeo dele nos painéis (Texto, Legendas, Áudio, Imagem, Cortes), que continuam por vídeo. Com uma sequência, a timeline mostra sempre a sequência, qualquer que seja o vídeo escolhido.

    - Esclarecimento do S13-T04: a timeline da sequência é um componente próprio (`SequenceTimeline.tsx`), que reaproveita as funções puras da timeline de um vídeo (`timelineModel.ts`).
    - A `Timeline.tsx` é presa a um vídeo: forma de onda, miniaturas e as faixas de música, sobreposição, efeitos e legendas no tempo editado daquele vídeo. Generalizá-la mexeria nos dois mil linhas que os testes da Sprint 12 cobrem, e as faixas por vídeo não valem na sequência (item 17).
    - A posição e a duração de cada clipe vêm do Rust (`atUs`, `durationUs`) e não são somadas de novo no TypeScript.
    - O espelho (`sequence.ts`) só converte dentro de um clipe e é comparado, ao microssegundo, com um gabarito que um teste do Rust escreve (`sequence.fixture.json`).

### Formato, player e exportação

11. **Formato da sequência.** A largura, a altura e a taxa de quadros vêm do primeiro clipe, depois da rotação, e o usuário pode trocar nas configurações do projeto. Ficam na tabela `setting` (chave `sequence.format`). A troca não passa pela pilha de desfazer, como as outras configurações do projeto.
12. **Player.** Dois `<video>` alternados: o que toca e o que espera, pausado e já posicionado na entrada do próximo clipe. Quando o `requestVideoFrameCallback` do que toca apresenta o último quadro do clipe, o outro passa a tocar e aparece. Os cortes dentro do clipe continuam pulados no próprio elemento (Sprint 2). A primeira tarefa é a prova (spike) desse caminho, medida pela regra do item 19.
    - Esclarecimento do S13-T05: com a sequência na tela, o player da sequência ocupa o lugar do player de um vídeo, e o playhead da timeline é o dele.
      - A prévia da sequência mostra a imagem e o som dos proxies. As legendas, a voz tratada, os efeitos sonoros, o enquadramento e a cor de cada vídeo continuam na prévia de um vídeo (com a sequência desfeita) e entram na exportação da sequência pelo item 14.
      - Juntar essas camadas na prévia da sequência exigiria trocar, a cada emenda, a camada de cada vídeo em sincronia com o elemento que entra. Isso fica como pendência registrada no relatório, sem botão nem controle que finja tê-la.
      - Um painel que pede um instante do seu vídeo (a lista de cortes, o texto) leva o playhead ao clipe na tela, se ele mostra o instante, ou ao primeiro clipe que o mostra.
13. **Alternativa do player.** Se a prova não passar na regra do item 19, o player toca um proxy da sequência, renderizado em segundo plano num arquivo só, cancelável e com progresso, medido pela mesma regra.
14. **Exportação por segmentos.** Cada clipe vira um segmento, pelo pipeline de hoje:
    - os cortes do vídeo mais o que fica fora de `[entrada, saída)`;
    - legendas, voz tratada, efeitos, enquadramento, zoom e cor do vídeo;
    - escala e barras até o formato da sequência, e a taxa de quadros da sequência.
    Todos os segmentos são codificados com os mesmos parâmetros: tamanho, taxa e base de tempo, `pix_fmt`, perfil e nível, SAR 1:1 e um quadro-chave no início. O vídeo é emendado por cópia, com o demuxer `concat` e uma lista num arquivo, sem segunda codificação.
    - Esclarecimentos do S13-T06, antes do código:
      - **Prova da emenda por cópia** (`target/spike-s13-concat`): três segmentos de 2 s em 1920 × 1080 a 30 quadros por segundo, de `ação e vídeos/fala base.mp4`, de `fala-rot90.mp4` com barras e de uma cópia de 25 quadros por segundo levada a 30. Com o `h264_nvenc` e com o `h264_mf`, a emenda tem 180 quadros (60 + 60 + 60), o SPS/PPS (hash do extradata) é o mesmo nos três e há quadro-chave em 0, 60 e 120. As barras do segmento girado têm luma 16; o meio, 125.
      - **Um codificador só:** o primeiro segmento escolhe o codificador pela lista de sempre, e todos os outros (vinhetas incluídas) usam só ele. Antes da emenda, o app confere pelo ffprobe o tamanho, a taxa, a base de tempo, o perfil, o nível, o SAR e o hash do extradata de cada segmento; uma diferença para a exportação com uma mensagem, sem arquivo.
      - **Formato e predefinição:** a saída é o que a predefinição da exportação faria de uma imagem do formato da sequência (a altura máxima limita; a Vertical dá 1080 × 1920). A taxa é a do formato, salvo quando a exportação pede outra. Cada segmento sai pelo pipeline do seu vídeo e é levado a esse tamanho por escala e barras, centrado, sem cortar.
      - **Loudness da sequência:** sempre normalizada, mesmo sem cadeia de voz em nenhum clipe. O alvo é o da cadeia do vídeo do primeiro clipe, ou −16 LUFS quando ele não tem cadeia.
      - **Onde ficam os segmentos:** numa pasta própria dentro do cache (`%LOCALAPPDATA%`, invariante 7), apagada no fim, no erro e no cancelamento. A lista da emenda usa nomes relativos dentro dessa pasta, sem acento nem espaço.
      - **Som de cada segmento:** WAV `pcm_f32le`, 48 kHz, estéreo, sem ganho final nem limitador. Na emenda, cada um é aparado ou completado até a borda acumulada em amostras (round(quadros acumulados × 48000 / taxa)), para não somar erro de arredondamento.
15. **Som da sequência.** O som de cada segmento sai sem a normalização final, em WAV. A emenda, a música da sequência com o ducking e a loudness final da sequência inteira (duas passadas ou mais, como hoje, com a mesma precisão) são feitas depois, e o AAC final é juntado ao vídeo copiado.
16. **Vinhetas.** A abertura e o encerramento do kit de marca do vídeo do primeiro clipe entram uma vez só, como segmentos no formato da sequência.
17. **Fora da sequência nesta sprint.** A música e as sobreposições de cada vídeo (presas ao tempo editado daquele vídeo) não entram na exportação da sequência, e o painel de faixas diz isso no modo sequência. As sobreposições que atravessam clipes e as transições entre clipes ficam como pendência: elas exigiriam uma segunda codificação. Um projeto sem sequência exporta exatamente como antes.
18. **Música da sequência.** Operações `Music` com `Anchor::Sequence`, no tempo da sequência. O ducking é derivado da fala de cada clipe, levada ao tempo da sequência pelo `SequenceMap`, com os parâmetros de ducking de hoje.
    - Esclarecimentos do S13-T07, antes do código:
      - **Uma faixa de música da sequência:** as peças não se sobrepõem entre si; a música de cada vídeo continua à parte (item 17) e não conta para essa regra.
      - **Ajustes do ducking da sequência:** a sequência tem os seus, numa operação `Ducking` com `Anchor::Sequence` e, sem ela, os valores padrão de hoje (ligado, 15 dB, 250 ms e 500 ms). Os ajustes do ducking de cada vídeo e os das regiões soltas (presos à fonte) valem para a música daquele vídeo, que fica de fora; eles não mudam a da sequência. "Os parâmetros de ducking de hoje" quer dizer os mesmos parâmetros, limites e padrões.
      - **Onde a fala cai:** a leitura guarda a fala de cada clipe no tempo do clipe (cortes do vídeo e janela do clipe). Na exportação, cada clipe começa no quadro em que o segmento dele começa (quadros acumulados, na taxa da exportação), não no microssegundo do `SequenceMap`: a taxa pode mudar na exportação, e o arredondamento de cada clipe somaria. As falas dos clipes são juntadas no tempo da sequência, e as regiões (com a espera entre frases) podem atravessar uma emenda.
      - **Onde a música cai:** pela mesma regra. Uma peça começa no clipe em que cai na timeline e anda com ele: o início e o fim se deslocam pela diferença entre o quadro em que o segmento do clipe começa no arquivo e o microssegundo em que o clipe começa no `SequenceMap`. O aparo não muda. Assim a música colocada sobre um clipe continua sobre a imagem dele, mesmo depois de muitos clipes de duração fora da grade de quadros.
      - **Fala não analisada:** só é lida quando há música da sequência com ducking e o ducking está ligado. Um vídeo sem a atividade de voz no cache para a exportação com o nome do arquivo dele. No app, o erro tem um código próprio (`sequenceNotAnalysed`), com o nome do vídeo no detalhe.
      - **Onde entra:** a música é misturada ao programa (os clipes emendados), antes do ganho final e do limitador, nas medições e na passada final. As vinhetas ficam sem música e com o nível delas.
      - **Prévia:** a prévia da sequência toca só o som dos proxies (esclarecimento do item 12). A música da sequência não é ouvida nela; a seção da música diz isso, e a exportação a inclui.
      - **Interface:** a seção "Música da sequência" do painel de faixas, no modo sequência, com as ações da música de um vídeo: adicionar no cursor da sequência, início, volume, fades, ducking e excluir, e os ajustes do ducking da sequência. A timeline da sequência não ganha uma faixa de música nesta sprint (pendência no relatório): o início é um campo numérico.

### Medição (fixada antes de medir)

19. **S13-A1 [M], pulo entre vídeos na prévia.** É uma sonda do app, como a do S2-previa-pulos (`PreviewProbe.tsx`, `jumps.ts`, `judge_jumps`), sobre uma sequência que alterna os proxies de dois vídeos de taxas diferentes (30 e 25 quadros por segundo). Ela tem pelo menos 50 passagens entre vídeos, com clipes de 10, 15 e 20 quadros.
    - **Antes da emenda:** o último quadro apresentado do clipe que sai.
    - **Depois da emenda:** o segundo quadro apresentado do clipe que entra, como na Sprint 2.
    - **Quadro certo:** o tempo de mídia do quadro de depois fica a menos de meio quadro (na taxa do clipe que entra) do segundo quadro mantido depois da entrada.
    - **Atraso**, em quadros da taxa da sequência: (tempo de tela de depois − tempo de tela de antes − 1/taxa de saída − 1/taxa de entrada) × taxa da sequência. Ele está em dia quando |atraso| ≤ 1.
    - **Passa** com 0 quadros errados e pelo menos 95 % das passagens em dia, o mesmo limite do S2-previa-pulos.
    - **Controle:** a mesma sonda, com a espera desligada (o segundo vídeo só é posicionado na hora da emenda), precisa dar atraso maior. O resultado do controle é registrado, mas não reprova o critério.
20. **S13-A2 [M], exportação de uma sequência.** Três clipes, cada um com pelo menos um corte aceito dentro:
    - `ação e vídeos/fala base.mp4` (16:9, 30 quadros por segundo, pasta acentuada);
    - `fala-rot90.mp4` (9:16 na tela, pela rotação);
    - `fala-25.mp4`, uma fixture nova de 25 quadros por segundo, gerada por `cargo xtask fixtures` com o mesmo som.
    O formato da sequência é o do primeiro clipe. O teste confere:
    - **duração:** a do vídeo exportado é a soma das durações de saída dos clipes, cada uma arredondada em quadros da sequência como no `kept_frames`, com tolerância de 1 quadro;
    - **quadro de cada lado de cada emenda:** o quadro exportado é comparado (diferença absoluta média em cinza, reduzido a 160 × 90) com os quadros da fonte esperado − 2 a esperado + 2, levados ao formato da sequência. O esperado precisa ser o mais parecido. Controle: o mesmo teste, com o esperado deslocado de 1 quadro, precisa falhar;
    - **loudness:** −16 ± 0,5 LUFS integrados no arquivo inteiro (ebur128);
    - **segmentos:** todos com os mesmos parâmetros do item 14, conferidos pelo ffprobe antes da emenda;
    - **fontes:** intactas (hash antes e depois).
21. **S13-A3, intercâmbio.** FCPXML, EDL e XML do Premiere de uma sequência de três fontes são lidos de volta pelo parser independente do S10-A1. Os eventos precisam ter, nesta ordem, a fonte, os quadros de entrada e de saída na fonte e na gravação, iguais aos do `SequenceMap` na taxa da sequência. Controle: um clipe movido de 1 quadro precisa ser apontado. O teste do S10-A1 continua passando sem mudança.
    - Esclarecimentos do S13-T08, antes do código:
      - **Modelo:** `ae_interop::Edit` descreve várias fontes e uma lista de eventos (fonte e quadros mantidos), com a gravação acumulada. `Program`, de uma fonte, vira um `Edit` de uma fonte, e a saída dele não muda: os três formatos ficam iguais byte a byte, conferido contra arquivos gravados antes da mudança.
      - **Quadros:** os da exportação da sequência (item 14). Cada clipe dá os quadros mantidos pelos cortes dentro dele (`kept_frames` do clipe) na taxa da sequência; um clipe sem quadro fica de fora. O teste compara com o `SequenceMap` (trechos mantidos de cada clipe, arredondados na taxa), por um cálculo à parte.
      - **Taxa:** tudo na taxa da sequência, inclusive os quadros de cada fonte e o timecode inicial dela (lido na taxa da própria fonte e convertido). No FCPXML, cada fonte tem o próprio `format` (o tamanho e a taxa da exportação dela); um `format` igual ao da sequência é o mesmo `r1`. No XML do Premiere, cada fonte é um `file` próprio, escrito por inteiro no primeiro clipe que a usa.
      - **Som:** a sequência tem som quando alguma fonte tem. Um evento de fonte sem som entra só na imagem (FCPXML pelo `hasAudio` do asset, EDL com canal `V`, XML sem item de som).
      - **EDL:** o nome do clipe identifica a fonte. Com mais de uma fonte, cada evento ganha também a linha `* SOURCE FILE:` com o caminho, para duas fontes de mesmo nome em pastas diferentes. Uma fonte só continua sem essa linha.
      - **Parser:** o parser do S10-A1 passa a devolver também a fonte de cada evento e a aceitar várias fontes; as funções de teste do S10-A1 e as suas conferências não mudam.
      - **Onde:** `ae sequence interchange <fcpxml|edl|premiere> <arquivo>` na CLI e, no app, o diálogo de intercâmbio no modo sequência. O nome da sequência no arquivo é o do projeto.
22. **S13-A4 [M], timeline de sequência.** A regra do S2-A7 e do S12-A3:
    - uma sequência de 20 clipes de três vídeos, 2 h no total, com 3000 cortes aceitos distribuídos entre os vídeos;
    - janela de 1920 × 1080 com escala de 150 %;
    - 5 s aproximando e rolando a cada quadro;
    - passa com ≥ 58 quadros por segundo e no máximo 5 % dos quadros acima de 25 ms.
    O teto da página vazia segue o ADR 0023, item 7.
23. **S13-A5, compatibilidade.** É um teste com a CLI da v2.0.0, compilada da tag `v2.0.0` numa worktree dentro de `target/` (guardada pelo hash do commit):
    - um projeto feito pela v2.0.0 (importar, processar, aceitar cortes) é aberto pela versão nova: operações e visão de edição iguais às de antes, sem sequência;
    - a v2.0.0 lê o mesmo projeto depois que a versão nova só o abriu e editou cortes;
    - depois de "Montar sequência", a v2.0.0 recusa `ae operations` com código de saída diferente de zero e uma mensagem no stderr que cita o tipo desconhecido;
    - depois de "Desfazer a sequência", a v2.0.0 volta a ler o projeto.
    Como na Sprint 11 (ADR 0023, item 17), a recusa é medida pela CLI. O que o app da v2.0 mostra ao abrir um projeto com sequência é observado e registrado no relatório, sem entrar no critério.
24. **Métricas auxiliares do `accept --sprint 13`:**
    - a contagem dos testes do `SequenceMap` (Rust e TypeScript, com ida e volta em todas as emendas e bordas);
    - os testes dos comandos da sequência;
    - o e2e da timeline de sequência;
    - o INV-dados.

## Nota sobre o item 12: resultado da prova (S13-T01)

A prova rodou fora do app, no Edge do Playwright (o motor do WebView2), numa página com dois `<video>` sobre proxies gerados pelo `ae proxy`:
- um de 30 quadros por segundo, a partir de `fala-base.mp4`;
- um de 25 quadros por segundo, a partir de uma cópia convertida da mesma fixture.

As 51 peças de 10, 15 e 20 quadros alternam os dois vídeos, com 50 emendas por rodada. Os arquivos ficaram em `target/spike-s13`, e o resultado em `logs/spike-s13-dois-videos.log`.

**O que a prova mostrou sobre o caminho do item 12:**
1. **Hora da troca.** Ela não pode acontecer no próprio callback do último quadro, que então fica só um vsync na tela (atraso de −0,7 a −1,2 quadro). A troca espera o último quadro ficar o tempo dele na tela: no primeiro `requestAnimationFrame` depois de `expectedDisplayTime + 1/taxa de saída`. Nesse momento:
   - o vídeo que sai pausa assim que apresenta o último quadro;
   - o que entra aparece e toca.
2. **Hora de posicionar o vídeo que saiu.** Ele não pode se posicionar no clipe seguinte enquanto o que entra começa a tocar. Com as duas buscas ao mesmo tempo, o decodificador perdeu o segundo quadro do clipe que entra em 2 de 300 emendas. Ele se posiciona depois que o que entra apresentou 2 quadros.
3. **O quadro da entrada não passa pelo callback.** O quadro em que o vídeo que espera foi posicionado é apresentado na busca e fica na tela quando o vídeo aparece. O `requestVideoFrameCallback` só informa a partir do quadro seguinte.

**Como a regra do item 19 identifica os quadros, sem mudar os limites:**
- **Quadro de depois:** o primeiro quadro que o vídeo que entra informa depois da troca, com índice diferente do da entrada. É o segundo quadro do clipe que entra (o primeiro é o da entrada, já na tela), e precisa ser o seguinte ao da entrada.
- **Quadro de antes:** o último quadro do clipe que sai, informado antes do quadro de depois.
- **Quadro errado** (acréscimo, mais estrito): qualquer quadro do vídeo que sai além do fim do clipe, mostrado antes do quadro de depois.

**Resultado, com os ajustes 1 e 2:**
- 18 rodadas, 900 emendas, 0 quadros errados, 100 % em dia, atraso de 0,29 a 0,82 quadro.
- O controle sem espera (o segundo vídeo só é posicionado na hora da emenda) deu de 80 % a 86 % em dia, abaixo da regra: a espera é o que faz passar.

**Decisão:** o player segue o item 12, e a alternativa do item 13 não é necessária. A medição que vale para o S13-A1 é a do app (WebView2 com os proxies do projeto), na tarefa do player.

## Consequências

- O ADR 0024, item 4, previa que as divisões virariam clipes gravados. Ficou assim: só as divisões **dentro** de uma sequência são gravadas. Num projeto sem sequência, elas continuam só na sessão, com o histórico de `splits.ts` e o teste e2e dele, que não mudam. O motivo é não fazer a v2.0 recusar um projeto em que o usuário só dividiu um clipe.
- Um projeto com sequência deixa de abrir na v2.0, com mensagem. "Desfazer a sequência" devolve a compatibilidade.
- A música e as sobreposições de cada vídeo não entram na exportação de uma sequência (item 17). A interface diz isso; nada é descartado do projeto.
- `asset_of` devolve `Option`: quem lê operações por vídeo passa a ignorar as da sequência inteira.
- Uma fixture nova (`fala-25.mp4`) entra no manifesto.
