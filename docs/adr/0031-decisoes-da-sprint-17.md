# ADR 0031 — Decisões da Sprint 17 (sobreposições da sequência e música depois do pulo)

- **Status:** aceito
- **Data:** 2026-12-19
- **Sprint:** 17
- **Contexto:**
  - A Sprint 17 fecha as duas últimas pendências registradas da sequência:
    - as sobreposições que atravessam clipes (ADR 0025, item 17; ADR 0030, consequências);
    - a música da prévia mais de 1 quadro fora logo depois de um pulo de corte (ADR 0028, causas 1 e 3; ADR 0029, "Resultado do A/B").
  - As entregas e os critérios S17-A1 a S17-A5 estão em `docs/SPRINTS.md`. O pedido está em `DECISOES.md`, item 18.
  - Este ADR é escrito antes de qualquer código. Ele parte do código atual:
    - a sobreposição de um vídeo (`ae-tracks/src/overlay.rs`: `OverlayParams` com arquivo, posição, largura, opacidade e camada; sem fades e sem texto);
    - a música da sequência, que já é uma faixa no tempo da sequência (`Anchor::Sequence`, ADR 0029);
    - a exportação por segmentos copiados, com as janelas das transições (`ae-batch/src/sequence.rs`: `export_sequence_edits`, `window_piece`, `check_segments`; `ae-export/src/export.rs`: `Segment`, `export_to`);
    - o motor das legendas (`ae-subtitles`), compilado para nativo e para WebAssembly; a prévia o usa num worker (`engine.worker.ts`), com o pedido `snapshot`;
    - o player da sequência (`sequenceEngine.ts`, `SequencePlayer.tsx`), em que um corte dentro de um clipe é pulado no próprio elemento (`skipTarget`, `video.currentTime = target`).

## Decisões

### O modelo (entrega 1)

1. **A sobreposição da sequência é uma `OpKind::Overlay` com `Anchor::Sequence { at }`,** como a música da sequência.
   - O intervalo dela fica no tempo da sequência (o tempo do programa, sem as vinhetas).
   - Ela pertence à sequência: "Desfazer a sequência" (`ae_sequence::clear`) já apaga toda operação com `Anchor::Sequence`.
   - Não se criou um `OpKind` novo. Assim, o `kind` de todas as operações continua legível pela v2.1, e só a âncora é nova para a v2.0, que já recusa a sequência (S13-A5).
2. **Os parâmetros.** `OverlayParams` ganha três campos opcionais, com `serde(default)`, e o arquivo passa a ser opcional:
   - `file: Option<FileRef>`: presente numa imagem, ausente num texto;
   - `text: Option<TextParams>`: presente só num texto;
   - `fade_in_ms` e `fade_out_ms`: as durações dos fades, gravadas só quando diferentes de zero.
   - **Compatibilidade:** uma sobreposição de vídeo sem fades grava os mesmos parâmetros de antes, byte a byte. Um teste confere isso.
   - **Regra de validação:** uma sobreposição tem exatamente um dos dois, arquivo ou texto. Na sequência, o arquivo é sempre uma imagem.
   - **Todo leitor de `OpKind::Overlay` e de `OverlayParams.file` foi conferido,** como o ADR 0029, item 17, fez com o ducking:
     - `ae_tracks::overlay::overlays`, chamado pela exportação de um vídeo (`ae-batch/src/pipeline.rs`, sobre `store.operations(Some(asset))`) e pela vista das faixas (`src-tauri/src/tracks.rs`, idem). Os dois leem só as operações do vídeo, e uma sobreposição da sequência não tem `asset_id`: ela nunca chega aí.
     - `ae-brand/src/apply.rs`, `in_kit`: ele lê o `file.path` para saber se a sobreposição veio do kit de marca. Com o arquivo opcional, uma sobreposição sem arquivo não é do kit.
     - `ae-batch/src/sequence.rs`, `clip_edits`: ele leva as sobreposições de cada vídeo para o clipe. As da sequência vêm por um leitor próprio, `ae_tracks::sequence_overlay::sequence_overlays`, sobre `sequence_operations`.
     - O `compat` do S13-A5 escreve uma sobreposição de vídeo pela API; o byte a byte dela é o teste da compatibilidade.
     - O compilador confere o resto: todo uso de `params.file` deixa de compilar com o `Option`.
   - **Emenda antes do código do modelo (S17-T04): os parâmetros da sequência são um tipo próprio.**
     - Em vez de mudar `OverlayParams`, a sobreposição da sequência guarda `SequenceOverlayParams`: `file` (opcional, uma imagem), `text` (opcional), `x`, `y`, `width`, `opacity`, `layer`, `fade_in_ms` e `fade_out_ms`.
     - **Por quê:** os leitores de `OverlayParams` (a exportação de um vídeo, a vista das faixas, o kit de marca) leem só as operações de um vídeo, e uma sobreposição da sequência nunca chega a eles (lista acima). Com um tipo próprio, `OverlayParams` não muda: o byte a byte das sobreposições de vídeo vale por construção, e nenhum leitor de vídeo precisa tratar um arquivo ausente.
     - O `kind` continua `OpKind::Overlay`, e a âncora é a da sequência, como no item 1.
     - O leitor das sobreposições da sequência é `ae_tracks::sequence_overlay::sequence_overlays`, só sobre `sequence_operations`.
3. **Imagem e texto, e não vídeo.** A entrega pede imagem e texto. Um vídeo (B-roll) por cima de vários clipes fica fora: ele exigiria um corte da fonte por fatia, e isso não está no pedido.
4. **O texto.** `TextParams { content, template, size }`:
   - `content`: o texto, de 1 a 500 caracteres, com as quebras de linha que a pessoa digitar;
   - `template`: o id de um modelo embutido de legenda; dele vêm a fonte, o peso, a cor, o contorno, a sombra, o fundo e o alinhamento;
   - `size`: o tamanho da fonte, em fração da altura do quadro, de 0,02 a 0,2.
   - **O texto é parado:** sem animação e sem a palavra destacada do modelo. Assim, um quadro só basta para a exportação.
   - **A posição de um texto:** o `y` é a borda de baixo do bloco, e a largura é a largura máxima da linha, como `Position { bottom, max_width }` das legendas. O alinhamento vem do modelo. O `x` não vale para um texto e fica 0,5.
5. **A posição de uma imagem:** a de uma sobreposição de vídeo, com centro `x`, `y` e largura em frações. Aqui, as frações são do **quadro da sequência**, e não da imagem de um vídeo (ADR 0029, item 19, vale só para as sobreposições de um vídeo).
6. **Os fades.** A regra é a da música (`MusicClip::fades_us`), sem o fade mínimo da borda: quando os dois não cabem na duração, eles são reduzidos na mesma proporção.
7. **Os comandos,** no app, cada um um passo do desfazer:
   - `add_sequence_image(file, at)` e `add_sequence_text(content, at)`, com duração padrão de 5 s, limitada ao fim da sequência;
   - `set_sequence_overlay_span`, `set_sequence_overlay_placement` (x, y, largura, opacidade, camada), `set_sequence_overlay_fades`, `set_sequence_overlay_text` (conteúdo, modelo, tamanho);
   - `delete_sequence_overlay`.
   - Eles ficam em `ae-tracks`, ao lado dos da música da sequência, e aceitam só a âncora da sequência.
8. **Na v2.0 e na v2.1.**
   - **v2.0:** ela recusa o projeto pela âncora `sequence`, como já recusa os clipes. O S17-A5 mede isso.
   - **v2.1:** ela lê o `kind` e a âncora. O que ela faz com uma sobreposição de texto, que não tem `file`, **não foi medido**. A compatibilidade com a v2.1 não é critério desta sprint e fica como pendência no relatório.

### A ordem de renderização

9. **As sobreposições da sequência ficam por cima de tudo o que cada clipe desenha:** a imagem do vídeo, as sobreposições dele e as legendas dele. Elas ficam também por cima da mistura das transições.
   - A entrega 3 pede isso ("por cima das camadas de cada vídeo").
   - A ordem fixa do `ESPECIFICACAO.md` §4 continua valendo dentro de cada clipe. A sequência compõe os clipes já renderizados, e a sobreposição da sequência é um passo depois deles, antes da parte de áudio.
   - As camadas 0 a 3 ordenam as sobreposições da sequência entre si.

### O tempo (entregas 2 e 3)

10. **Os quadros de uma sobreposição.** Com a taxa `r` da sequência, o quadro `n` do programa tem o meio em `m_n = (n + ½) / r`, como a regra de pertença do ADR 0030, item 12:
    - a sobreposição aparece no quadro `n` quando `início ≤ m_n < fim`;
    - a opacidade no quadro `n` é `a(n) = opacidade × min(1, (m_n − início) / f_e) × min(1, (fim − m_n) / f_s)`, onde `f_e` e `f_s` são os fades em segundos; um fade zero vale 1.
    - **Pelo meio do quadro,** e não pelo começo: pelo começo, o primeiro quadro de um fade teria opacidade zero e ficaria invisível, e o começo medido sairia 1 quadro tarde por construção. É o mesmo motivo do `p = (k + ½)/D` das transições.
    - A mesma fórmula serve à exportação, à prévia e à medição. Ela fica em `ae-core` com um teste, e a prévia tem uma cópia com testes com os mesmos números.
11. **Cada pedaço da exportação recebe a fatia da sobreposição** que cai nos seus quadros:
    - o segmento principal de cada clipe;
    - a janela de cada transição;
    - o segmento de um clipe sem transição.
    - A fatia é desenhada depois do encaixe no quadro da sequência e, numa janela, depois da mistura. No segmento com alças, ela entra só na parte que fica (`KEPT_LABEL`), e não nas saídas sem perda que a janela vai misturar. Assim nada é desenhado duas vezes.
    - **Sem segunda codificação:** a fatia entra no mesmo grafo que já codifica aquele pedaço. A contagem de codificações do S16-A2 não muda.
12. **O fade contínuo, só nos quadros do pedaço.** Cada fatia gera só os quadros do seu pedaço, mas com os instantes do programa:
    - a imagem entra com `-loop 1` na taxa da sequência e a duração do pedaço;
    - `setpts=PTS-STARTPTS+início_do_pedaço/TB` põe os quadros no tempo do programa;
    - os fades são aplicados nesse tempo, com `fade=alpha=1`, `st` e `d` em segundos do programa. Os dois `st` são adiantados meio quadro, para o `fade`, que avalia o começo do quadro, dar a fórmula do meio do quadro;
    - um segundo `setpts=PTS-STARTPTS` volta ao tempo local, e o `overlay` só fica ligado nos quadros da sobreposição (`enable`).
    - Assim os dois lados de uma emenda veem o mesmo valor da fórmula, quadro a quadro, e uma sobreposição longa não é gerada inteira em cada pedaço.
    - **Antes do código da exportação,** um teste confere no FFmpeg fixado que esse `fade` dá a fórmula do item 10 num fluxo que começa no meio do fade. Se não der, este item é emendado com a medição.
    - **Emenda com a medição, antes do código da exportação (S17-T05).** O teste do FFmpeg fixado (9.1) reprovou o `fade`:
      - **O que foi medido:**
        - em modo de tempo, o `fade` arredonda `st` e `d` para quadros inteiros do fluxo;
        - a 30 fps, `st = 0,99167` virou o quadro 30, e `st = 0,98333` virou o 29, porque o número em vírgula flutuante fica logo abaixo de 29,5;
        - `d = 0,408333` virou 12 quadros;
        - a opacidade do quadro `n` sai `(n − round(st·r)) / round(d·r)`.
      - **Por que reprova:**
        - com o meio quadro adiantado, o começo cai exatamente na metade de um quadro, e o arredondamento decide para que lado ele vai;
        - um fade que não tem um número inteiro de quadros (250 ms a 30 fps são 7,5 quadros) erra até meio degrau, cerca de 6,7 pontos;
        - o S17-A1 admite 2 pontos.
      - **O que muda:** a opacidade de cada quadro é posta por `sendcmd` com a marca `[expr]`, sobre um `colorchannelmixer` com nome de instância próprio (`colorchannelmixer@sovK`), no parâmetro `aa`.
        - A expressão é a fórmula do item 10.
        - O tempo usado é o `T` do quadro da fatia, mais o instante do programa no meio do primeiro quadro do pedaço.
      - **Medido:**
        - `T` dá `j/r` no quadro `j`;
        - `N` começa em 1 no primeiro quadro, por isso não é usado;
        - o nome de instância é preciso, porque o `sendcmd` com o nome do filtro chega a todos os filtros daquele tipo no grafo, os `colorchannelmixer` das sobreposições de cada vídeo inclusive.
      - **Os comandos** vão num arquivo na pasta de trabalho (`sendcmd=f=`, com o caminho por `filter_path`), como a janela móvel já faz.
      - **A imagem** entra com `-loop 1`, na taxa da sequência, com a duração do pedaço mais um quadro, e sem `setpts` para o tempo do programa. O `overlay` liga pelo número do quadro (`enable='between(n,a,b)'`), com `a` e `b` contados em inteiros a partir do item 10.
      - **O controle do S17-A1** passa a ser a mesma expressão com o fade recomeçado no primeiro quadro de cada fatia.
      - **Um teste no FFmpeg** confere que esse grafo dá a fórmula num fluxo que começa no meio do fade (`ae-export --test sequence_slice`).
        - Foi escrito com 1/255 por quadro. A primeira medição deu 1,5/255 no pior quadro, com branco sobre preto, sem deslocamento de quadro: o patamar de 0,8 sai 0,796.
        - A causa é o arredondamento de 8 bits do alfa, da mistura do `overlay` e do Y. Não é um erro da fórmula.
        - O teste passa a admitir 2/255 e ganha um controle: a mesma fatia contada a partir de um quadro errado erra cerca de 0,8/12 na rampa e tem de reprovar.
        - O S17-A1 (2 pontos) não muda.
    - **Os extremos no tempo do programa:** o começo e o fim são levados para o tempo da exportação cada um com o clipe em que cai (`to_export`, como o começo da música). Assim cada extremo fica na imagem em que foi posto. Os fades continuam em segundos.
    - **A prévia** recebe as sobreposições já nesse tempo pelo `sequence_preview`, como recebe a música.
13. **O texto na exportação:** o motor nativo (`ae-subtitles`) desenha o bloco uma vez, no tamanho do quadro da sequência, com as fontes embutidas. O resultado vai para um arquivo PAM com RGBA, na pasta de trabalho da exportação, e entra como uma imagem do tamanho do quadro.
    - **A cena do texto** é montada por uma função só, `ae_tracks::sequence_overlay::text_scene`:
      - o estilo do modelo, com o tamanho, a base em `y` e a largura em `max_width`, sem destaque e sem animação;
      - uma linha por linha do texto, e as palavras separadas por espaço.
      - A exportação a desenha. A prévia recebe a mesma cena em JSON pela vista e a desenha no worker. Assim a quebra das linhas é uma só.
    - O PAM é escrito à mão: não precisa de dependência nova, e o FFmpeg o lê pelo `image2`.
    - As mídias do usuário não são tocadas. As imagens das sobreposições entram no `inputs()` da sequência, como as da Sprint 15.

### A prévia (entrega 3)

14. **A camada da sequência** fica no `overlayBox` do `SequencePlayer`, que já cobre o quadro encaixado da sequência por cima dos dois palcos. Ela não fica nos contêineres dos palcos, cuja opacidade as transições mudam.
    - **Uma imagem:** um `<img>` com a caixa da fração do quadro da sequência e a camada como `z-index`.
    - **Um texto:** um `<canvas>` do tamanho do quadro da sequência, com o bitmap do pedido `snapshot` do worker das legendas. O motor é o mesmo da exportação, compilado para WebAssembly (invariante 5).
    - **A opacidade de cada elemento,** a cada quadro na tela, vem da fórmula do item 10, com o tempo de exportação do quadro, que é o relógio que a música da sequência usa (`SequenceSounds.frame`).
    - Parado e ao buscar, vale o mesmo cálculo no tempo da agulha.
15. **Sem dado falso:** um texto cujo modelo não existe dá erro com mensagem, e uma imagem que falta mostra o aviso de arquivo ausente das sobreposições de um vídeo.

### A timeline (entrega 1)

16. **A faixa de sobreposições da sequência** fica entre a fileira dos clipes e a faixa da música.
    - Há uma linha por camada usada, com no mínimo 1 e no máximo 4, de 16 px cada, como as de um vídeo (`lanes.ts`).
    - Um bloco mostra o nome do arquivo ou o começo do texto, e as rampas dos fades.
    - **Gestos:** arrastar o corpo move; arrastar uma borda apara; arrastar a alça do fade muda o fade; `Delete` apaga; `Ctrl+Z` desfaz. São as funções puras da faixa da música, com um módulo próprio, `sequenceOverlayLane.ts`.
    - **Adicionar e editar:** o painel de faixas da sequência ganha "Adicionar imagem" e "Adicionar texto", e um formulário para a sobreposição selecionada (texto, modelo, tamanho, posição, largura, opacidade, camada).
17. **O intercâmbio** (FCPXML, EDL, XML do Premiere) não leva as sobreposições da sequência. Ele já deixa de fora as sobreposições, a música e os efeitos (`ae-interop/src/lib.rs`), e o texto da tela de intercâmbio já diz isso.

### A música depois do pulo (entrega 4)

18. **O que se sabe:**
    - Num corte dentro de um clipe, a prévia pula no próprio elemento: no callback do último quadro antes do corte, ela põe `video.currentTime` no fim do corte.
    - Na ponta cedo, a medida de hoje, a música fica de −33 a −37 ms no quadro do pulo (ADR 0028, causa 1). Isso dá de 16 a 20 faltas por rodada, nos 51 pulos.
    - A causa 3, a música à frente por até 3 quadros depois de um atraso da imagem, dá de 0 a 3 faltas por rodada.
    - A tentativa da Sprint 15, pôr a música de volta mais cedo, piorou as duas e foi revertida.
    - **Conferido nas 3 sondas "antes" da Sprint 15** (`logs/s15-ab-antes-*.json`), por quadro do clipe:
      - **O quadro do pulo** é o 5º amostrado de cada clipe (51 de 51). O instante que ele dá para a tela fica de 3 a 13 ms *antes* do instante na tela do quadro anterior, o que não pode acontecer: dois quadros não ocupam a mesma tela. O callback dele roda no instante do quadro anterior. A música lida fica de −9 a −44 ms, com 15 a 20 faltas em 42 pulos com música.
      - **O quadro seguinte** chega de 62 a 78 ms depois daquele instante, no lugar certo da cadência, com a música de −17 a +18 ms e nenhuma falta.
      - **Logo, o que falha é o instante lido do quadro do pulo, e não a música que se ouve depois.** O quadro aparece entre o quadro anterior mais 1 refresh e o lugar dele na cadência, e o `requestVideoFrameCallback` não diz qual.
      - **As entradas de clipe depois de uma passagem**, que a troca de palco imitaria: o primeiro quadro não é amostrado. O 2º e o 3º ficam com a música de +11 a +51 ms, com 1 ou 2 faltas por rodada em cada um, e o S14-A4 não os conta.
19. **A abordagem a medir primeiro: o pulo sob um quadro parado.**
    - **A ideia:** no callback do último quadro antes do corte, o palco desenha esse quadro no seu quadro parado (o mesmo `still` das transições, ADR 0030, item 12) e só então pula no próprio elemento, que continua tocando.
    - **O quadro parado sai** quando duas coisas já aconteceram:
      - o último quadro antes do corte ficou na tela pela sua duração (`handoverDue`, como numa passagem);
      - o quadro do pulo chegou (o callback dele rodou).
    - **O que muda na tela:** o último quadro antes do corte fica a duração inteira, e o quadro do pulo aparece no lugar dele na cadência, nunca 1 refresh antes. O elemento não pausa, então os quadros seguintes mantêm a cadência que o quadro seguinte já tem hoje.
    - **O que muda na medida:** o quadro do pulo passa a ter um instante que se pode saber, o da saída do quadro parado (item 20).
    - **A troca de palco** (o outro elemento estaciona no fim do corte e aparece no corte) foi a primeira ideia deste ADR. Ela fica como a segunda abordagem: as entradas depois de uma passagem, que ela imitaria, já têm 1 ou 2 faltas por rodada no 2º e no 3º quadro, e isso subiria as faltas fora do pulo. O palco que espera também já estaciona no clipe seguinte 2 quadros depois de cada passagem, e o corte cai no quadro 5 de clipes de 15 a 25 quadros.
    - **Se o A/B reprovar,** o código volta, e a abordagem seguinte é escrita como emenda deste item, antes do código dela, com a medição da anterior. São até 3 abordagens; depois vale a regra de ressalva do `CLAUDE.md`.
20. **Como o S17-A4 é medido (regra fixada antes do código):**
    - **As amostras** são as da guarda do ADR 0028 (`sound_shares`, grupo `passagens`, as 51 passagens e os pulos do projeto do S14), a partir do 3º quadro de cada clipe, como no S14-A4.
    - **O quadro do pulo** é definido pela posição, e não pela assinatura da busca, que uma abordagem pode apagar. É a primeira amostra de música cuja posição na fonte fica no fim de um corte dentro do clipe ou depois dele, até 1 quadro. Os cortes vêm do projeto (`kept_frames` de cada clipe). Antes do código, o juiz é conferido nas sondas da Sprint 15: ele precisa achar os mesmos 51 quadros que a assinatura de hoje acha.
    - **O instante na tela** é a ponta cedo do instante em que a amostra pode ser vista: `max(expectedDisplayTime, callback, saída do quadro parado)`. A saída do quadro parado é o primeiro `requestAnimationFrame` depois dela, e só existe quando um quadro parado cobre a amostra. Sem quadro parado, é a regra de hoje. A mesma regra vale nos dois lados do A/B.
    - **Dentro do pulo:** a música a até 1 quadro (1/30 s) da imagem em pelo menos 95 % dos pulos, em cada uma das 3 rodadas depois.
    - **Fora do pulo:** as faltas de música das outras amostras, somadas nas 3 rodadas depois, não passam da soma das 3 rodadas antes. A guarda do ADR 0028 passa em todas as 6 rodadas. As passagens e os pulos do S14-A2 continuam 50 de 50 e 51 de 51.
    - **A/B:** 3 rodadas válidas antes, sobre o código de hoje, e 3 depois, todas sobre a mesma compilação de cada lado.
21. **O script do A/B** fica no repositório, em `scripts/s17-ab.sh`:
    - ele para quando o `accept` termina com erro;
    - ele só copia a sonda se ela for mais nova que o começo da rodada;
    - ele grava o commit e o hash da sonda de cada rodada.
    - Uma rodada que não mediu não conta, e o script a refaz até ter 3 válidas.

### A ordem das tarefas

- A música depois do pulo vem primeiro, antes da camada da sequência na prévia:
  1. o script do A/B;
  2. o juiz pela posição, conferido nas sondas da Sprint 15;
  3. as 3 rodadas antes;
  4. a abordagem e as 3 rodadas depois.
- **Por quê:** a camada da sequência põe trabalho no caminho de cada quadro da prévia. Se ela entrasse entre o "antes" e o "depois", o A/B mediria as duas coisas juntas. É também a entrega com mais chance de precisar de uma segunda abordagem.

### A medição (S17-A1, S17-A2, S17-A3, S17-A5)

22. **S17-A1, na exportação real** (teste `ae-batch --test sequence_overlays`, com linha METRIC):
    - **O projeto:** 3 clipes de cores lisas, como no S16-A1, com corte seco na emenda 1 e dissolver de 500 ms na emenda 2. A sobreposição é uma imagem de cor lisa (gerada pelo FFmpeg em `target/`), com opacidade 0,8, que começa no clipe 1, atravessa as duas emendas e termina no clipe 3.
    - **Os fades:** a emenda 1 cai no meio do fade de entrada, e a emenda 2 no patamar. Assim, a regra vale nos dois casos.
    - **A opacidade medida** em cada quadro é `(O − B) / (C − B)` na média da caixa, onde `O` é o quadro com a sobreposição, `B` o mesmo quadro de uma exportação sem ela e `C` a cor da imagem.
      - A cor da imagem fica longe das cores dos 3 clipes.
      - A conta usa, em cada quadro, o canal de maior `|C − B|`, para nenhum denominador ficar pequeno.
    - **Começo e fim:** o primeiro e o último quadro com opacidade acima de 2 % ficam a ± 1 quadro dos quadros do item 10.
    - **As emendas:** nos dois quadros de cada lado de cada emenda, a opacidade medida fica a até 2 pontos da fórmula. A diferença entre os dois lados fica a até 2 pontos da diferença da fórmula. No patamar, isso é a regra literal do critério; numa rampa, é a mesma regra descontada a inclinação que a fórmula manda.
    - **Controles:**
      - a exportação sem a sobreposição reprova o juiz;
      - uma exportação que recomeça o fade em cada fatia (o erro que o item 12 evita) reprova a regra das emendas.
      - Esse controle é um parâmetro da função de exportação da sequência que só o teste passa. O app e a CLI nunca o passam, e não há variável de ambiente.
23. **S17-A2, prévia e exportação** (regra do S9-A3: diferença média por pixel de até 1 %):
    - **O projeto:** o do S17-A1, com mais um texto (modelo `minimalista`) por cima de outro trecho.
    - **As amostras:** 6 quadros fora das janelas das transições. Para a imagem: no meio do fade de entrada, no patamar e no meio do fade de saída. Para o texto: os mesmos três.
    - **A captura:** a sonda desenha o palco ativo, como no S14-A3 e no S16-A4. Por cima, ela compõe cada elemento da camada da sequência pela caixa que o DOM dá (`getBoundingClientRect`, relativo ao quadro da sequência), com a opacidade calculada (`getComputedStyle`) e o mesmo bitmap.
    - **A região comparada** é a caixa da sobreposição. Ela é pequena perto do quadro, e o quadro inteiro diluiria a diferença.
    - **Controle:** a mesma captura com a opacidade sem os fades reprova a amostra do meio do fade (mais de 1 %).
    - **Guarda:** a mesma região, sem a sobreposição nos dois lados, fica a até 1 %. Assim, uma diferença da imagem do clipe não é posta na conta da sobreposição.
    - **Emenda antes do código da sonda (S17-T06): como a captura é feita.**
      - **A captura** é a imagem da página que a sonda do S14-A3 já tira (`page.screenshot` da caixa do palco, com razão de pixels 1). Nela, o palco ativo recebe o quadro sem perdas da fonte. A camada da sequência fica por cima, na `overlayBox`, e o navegador a compõe como a mostra ao usuário: a caixa, a opacidade e o bitmap são os do DOM, sem uma composição à mão.
        - **Por quê:** compor à mão mediria a cópia da composição, e não o que a tela mostra. A imagem da página mede o caminho inteiro.
      - **O diagnóstico** guarda, de cada amostra, o quadro do programa que a camada mostrou (`data-frame`), a caixa (`getBoundingClientRect`) e a opacidade (`getComputedStyle`) de cada elemento.
        - Um quadro mostrado diferente do quadro da amostra invalida a amostra.
      - **O controle** põe em cada elemento a opacidade sem os fades e captura de novo.
      - **A guarda** esconde a camada e compara com a exportação do mesmo projeto sem as sobreposições.
      - **O projeto:** o do S17-A1 em 640×360, com outras duas sobreposições:
        - a imagem é um quadro do `testsrc2` do FFmpeg, para a posição e a escala aparecerem na diferença;
        - o texto é "Sequência ação" no modelo `minimalista`, com tamanho 0,1, de 0,2 s a 5,8 s, com fades de 0,8 s;
        - a caixa do texto é o retângulo que o motor nativo desenha.
      - **As amostras** são os quadros do programa 54, 90 e 144 para a imagem (meio do fade de entrada, patamar e meio do fade de saída) e 18, 75 e 161 para o texto. Todas ficam fora da janela de 112 a 127.
    - **Emenda depois da primeira rodada do S17-A2 e antes da rodada que conta: o que ela mostrou, a exportação corrigida e a imagem da sonda.**
      - **A primeira rodada** (sonda desta emenda anterior, imagem `testsrc2`) reprovou com 3,45 % no patamar da imagem. O texto passou (0,65 % no pior quadro), o controle reprovou (5,24 %), a guarda deu 0,000 %, e a camada estava no quadro de cada amostra.
      - **O que a separação mostrou:**
        - **A prévia está certa:** a captura contra a composição RGB ideal (a imagem escalada bilinear, com alfa 0,8, sobre o quadro da guarda) dá 0,08 %.
        - **O codificador não é a causa:** a mesma exportação com qualidade constante 0 (sem perda no x264) dá 3,43 %.
        - **O grafo da fatia é a causa,** por três defeitos medidos fora do app, no grafo reconstruído (que reproduz a exportação a 0,33 %):
          1. **A matriz:** o segmento leva as marcas de cor da fonte (`segment_marks`), que ficam `unknown` numa fonte sem marca. O FFmpeg 9.1 negocia o espaço de cor entre as entradas do `overlay` e converte a imagem RGBA como BT.601. A cadeia de cor lê a fonte como BT.709 (`source_colour`). Um amarelo (253, 254, 0) sai (255, 240, 0).
          2. **A posição:** num quadro 4:2:0, o `overlay` arredonda o canto para o pixel par de baixo. A imagem caiu na linha 134, e a prévia a desenha na 135.
          3. **A escala:** a do FFmpeg é bicúbica e com alfa direto; a do navegador é bilinear e com alfa pré-multiplicado. A diferença é de 0,52 % no `testsrc2` (bicúbica contra bilinear) e de 0,21 % num logotipo com fundo transparente (alfa direto contra pré-multiplicado), com até 39 níveis na borda.
        - **O `testsrc2` não serve para este critério:** só a passagem da captura por 4:2:0, sem sobreposição nenhuma, já custa 1,63 % na caixa, acima do alvo de 1 %. Uma sonda cujo piso passa do alvo não mede o alvo. As barras do `fala-base.mp4` dão 1,09 %, também acima.
      - **A exportação corrigida (item 12):**
        - Antes das fatias, a base recebe as marcas da matriz e da faixa que a cadeia de cor usou (`source_colour`, com os nomes do `setparams`). Depois delas, ela recebe de novo as marcas do segmento (`segment_marks`), para o SPS de cada segmento continuar igual na junção por cópia. Os pixels da base não mudam: o `setparams` só troca as marcas.
        - O canto da imagem fica explícito no grafo, no pixel par de baixo: `x = 2·⌊(W·x − w/2)/2⌋` e `y = 2·⌊(H·y − h/2)/2⌋`.
        - A imagem é escalada bilinear e com alfa pré-multiplicado (`premultiply`, `scale`, `unpremultiply`), como o navegador.
      - **A prévia (item 14):** a imagem fica nos mesmos pixels, no tamanho do quadro da exportação. A largura é `2·round(largura·W/2)` (como a exportação), a altura é `2·round(l·altura/(largura·2))` da imagem (como o `scale=l:-2`), e o canto segue a regra acima. Em outro tamanho de tela, a caixa é a mesma em proporção.
      - **A imagem da sonda passa a ser um logotipo,** que é o uso de uma imagem da sequência: um selo de cantos redondos com um degradê e um disco branco, fundo transparente com RGB preto (o caso comum de um PNG), desenhado em 512×288 e reduzido por área a 128×72. As bordas dele mostram a posição e a escala.
        - **O piso dela é medido em cada rodada** (a composição RGB ideal passada por 4:2:0) e entra na nota. Medido aqui: 0,60 %.
        - **A caixa do DOM passa a ser condição de aprovação:** a da imagem tem de ser a da regra acima, ao pixel, no quadro de 640×360.
        - O controle (mais de 1 %) e a guarda (até 1 %) continuam valendo na rodada nova.
24. **S17-A3:**
    - **Gestos:** um e2e com IPC simulado, `sequence-overlay-lane.spec.ts`: arrastar, aparar, mudar o fade, apagar e desfazer, cada um com a operação esperada no IPC.
    - **Fluidez:** a regra do S13-A4, com 50 sobreposições na faixa, a pelo menos 58 fps. O controle é o do S16-A5: o teste com as sobreposições sem simulação reprova.
25. **S17-A5:** o `compat` do S13-A5 ganha uma imagem e um texto da sequência ao lado da música da sequência.
    - A v2.0 recusa com a mensagem que nomeia `clip`: as sobreposições ficam depois do primeiro clipe na ordem de leitura (`start_us, id`).
    - Depois do `sequence clear`, a v2.0 lê o mesmo de antes.
26. **Regressões, na mesma rodada:** S16-A2, S16-A4 (passagens, pulos, camadas e voz), S15-A1, S14-A2 e a guarda do ADR 0028, como no accept da Sprint 16. A ressalva do S16-A4-quadro é medida de novo e relatada.
    - **Emenda do fechamento (S17-T08): como o S16-A4-quadro conta.**
      - **A regra:** a métrica original continua medida e relatada com o valor dela. Ela conta como aprovada quando o critério (a) da ressalva (S16-A4-quadro-alca) e a guarda (b) (S16-A4-quadro-guarda) passam na mesma rodada. É o tratamento que o S16-S14-A4 teve na Sprint 16 com a ressalva do ADR 0028.
      - **Por quê:** a ressalva é da Sprint 16 (ADR 0030, item 18) e continua valendo. Esta sprint não mexe no quadro do meio do dissolver, e a regressão a vigiar é a alça e a guarda saírem do lugar.
      - **A ordem:** a regra entrou no accept em 873b95f, antes da rodada de registro. Este texto veio depois, no fechamento, e não antes do código, como as outras emendas. O relatório diz isso.

## Resultado da 1ª abordagem do item 19 (S17-T03) e emenda antes da 2ª

A 1ª abordagem, o pulo sob um quadro parado, foi medida pela regra do item 20 e **foi revertida**.

- **Antes,** sobre c6780ec: música no pulo em 23, 25 e 22 de 42; faltas fora do pulo 3, 0 e 1 (soma 4); guarda, passagens e pulos passando nas 3.
- **Depois,** sobre 2919cc4:
  - música no pulo em 41, 42 e 42 de 42: o S17-A4 passou nas 3;
  - faltas fora do pulo 5, 2 e 1, soma 8, acima de 4;
  - guarda, passagens e pulos passando nas 3.
  - Os arquivos estão em `logs/s17-ab-depois1-*`.
- **Onde caem as faltas novas:**
  - As do 3º quadro de cada clipe, logo depois de uma passagem, são as mesmas dos dois lados: 3, 0 e 1 antes, 2, 0 e 1 depois.
  - As novas são 5 quadros, nos quadros 8 a 11 do clipe 47 da rodada 1 e do clipe 27 da rodada 2. Neles, a música fica 33 a 34 ms à frente.
- **A causa, lida nas sondas:**
  - O quadro do pulo é apresentado, debaixo do quadro parado, 1 refresh antes do lugar dele na cadência. O vídeo segue na cadência que esse quadro começa, então os quadros seguintes ficam uns 16 ms antes da música.
  - Isso fica no limite de 16 ms da música, que é posta de volta. Nos dois clipes, isso coincidiu com um quadro que ficou 67 ms na tela, e a música passou a +34 ms por 2 a 3 quadros.
  - **Logo:** o quadro parado acerta o instante do quadro do pulo, mas não a cadência dos quadros depois dele.
- **Emenda do item 19, antes do código: a 2ª abordagem é o pulo sob o quadro parado com a busca adiada.**
  - O quadro parado cobre o vídeo no callback do último quadro antes do corte, como na 1ª abordagem.
  - A busca não é feita no callback. Ela é feita no primeiro `requestAnimationFrame` a partir do instante na tela daquele último quadro (`expectedDisplayTime`). Com a demora de uns 2 refreshes da busca, medida acima, o quadro do pulo é apresentado no lugar dele na cadência, e os quadros seguintes também.
  - **Os quadros apresentados debaixo do quadro parado antes da busca** são quadros cortados, que ninguém vê. O motor não os trata como quadros da sequência: não move a agulha e não pula de novo por eles. A sonda os grava como cobertos, fora dos quadros na tela e fora das amostras, porque eles não aparecem.
  - O quadro parado sai como na 1ª abordagem: quando o último quadro completou a sua duração e o quadro do pulo foi apresentado.
  - A regra de medida do item 20 não muda.
- **A troca de palco** passa a ser a 3ª abordagem.

## Resultado da 2ª abordagem do item 19 (S17-T03b): fica

A 2ª abordagem, o quadro parado com a busca adiada, foi medida pela regra do item 20 e **fica**.

- **Antes:** as mesmas 3 rodadas, sobre c6780ec.
- **Depois,** sobre e968c07:
  - música no pulo em 42, 42 e 42 de 42: o S17-A4 passou nas 3;
  - faltas fora do pulo 0, 0 e 4, soma 4, igual à de antes (a regra pede no máximo 4);
  - guarda, passagens e pulos passando nas 3;
  - em todos os 51 pulos de cada rodada, o quadro do pulo passou a ser visto de 33,1 a 33,6 ms depois do instante que o callback dele dá.
  - Os arquivos estão em `logs/s17-ab-depois-*`, e o resumo sai de `python scripts/s17-ab.py`.
- **As 4 faltas da rodada 3:**
  - 1 no 3º quadro de um clipe, logo depois de uma passagem, como as dos dois lados;
  - 3 seguidas no clipe 32 (quadros 7 a 9, a música de +33 a +34 ms). É o padrão da causa 3 do ADR 0028, que dava de 0 a 3 faltas por rodada nas 15 rodadas dele.
  - A soma passou no limite, e o relatório diz isso.
- **A causa 3 do ADR 0028** não foi tratada por esta abordagem e continua aberta.

## Alternativas consideradas

- **Sobreposição da sequência por cima do arquivo já emendado, numa segunda passada.** Descartada: é uma segunda codificação do programa inteiro, que a entrega 2 proíbe.
- **Desenhar a fatia antes do `split` das alças.** Descartada: ela entraria nas saídas sem perda, e a mistura da transição a desenharia duas vezes, ou a escureceria junto no preto.
- **Texto rasterizado pelo navegador na prévia.** Descartada: as fontes e o contorno sairiam diferentes da exportação. O motor das legendas já existe nos dois lados.
- **Um `OpKind::Text` novo.** Descartada: a v2.1 deixaria de ler o projeto inteiro, inclusive sem sequência.
- **Medir o pulo pela assinatura da busca.** Descartada: a troca de palco a apaga, e o juiz deixaria de achar o pulo.

## Consequências

- A ordem de renderização ganha um passo depois dos clipes, o da sequência. O de cada vídeo não muda.
- A exportação ganha entradas por pedaço, uma por sobreposição que o atravessa. O tempo da exportação não é critério desta sprint e é relatado.
- O intercâmbio continua sem sobreposições.
- Se a troca de palco passar no A/B, os pulos de corte da sequência deixam de ser buscas no elemento que toca. O player de um vídeo não muda.
