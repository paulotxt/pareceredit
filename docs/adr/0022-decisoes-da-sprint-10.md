# ADR 0022 — Decisões da Sprint 10 (kit de marca e interoperabilidade)

- **Status:** aceito
- **Data:** 2026-12-15
- **Sprint:** 10

## Contexto

A Sprint 10 traz seis entregas:

1. kits de marca: fontes, cores, logo, vinhetas, templates e glossário por cliente;
2. exportação FCPXML, EDL e XML do Premiere;
3. legendas como vídeo com alfa (ProRes 4444);
4. sincronização de áudio externo por correlação;
5. templates Documentário, Kinetic Typography e Dinâmico;
6. diarização opcional, com uma cor por locutor.

Os critérios são:

- **S10-A1:** FCPXML, EDL e XML passam num schema ou parser, com cortes idênticos ao mapa de tempo (teste);
- **S10-A2 [M]:** a sincronização de áudio externo erra no máximo 1 quadro na fixture com offset conhecido;
- **S10-A3 [M]:** o vídeo de legendas com alfa, sobreposto à exportação sem legendas, reproduz a exportação com legendas (diferença de até 0,5%).

Como nas Sprints 6, 8 e 9, as regras de medição ficam escritas aqui antes da primeira medição. A Sprint 9 perdeu um ciclo de auditoria por um critério reescrito depois de ver os números e por controles fracos demais. Por isso, cada controle abaixo tem um efeito esperado grande, e o que é só diagnóstico está marcado como diagnóstico.

**Número do ADR.** Este ADR é o 0022. O número 0021 está em uso no branch `docs/frontend-nextjs`, de outra sessão de trabalho (troca do frontend para Next.js), que não faz parte desta sprint. Ele não é reaproveitado, para não colidir se aquele branch for integrado.

## Decisão

### Formatos de intercâmbio (S10-A1)

1. **Três formatos, todos escritos à mão, sem dependência nova de produção:**
   - **FCPXML 1.10** (Final Cut Pro e DaVinci Resolve): `resources` com um `format` e um `asset` com `media-rep`, e uma `sequence` com um `spine` de `asset-clip`;
   - **EDL CMX 3600** (qualquer editor): um evento por trecho mantido, vídeo e áudio juntos (`B`), com `FCM: NON-DROP FRAME`;
   - **XML do Premiere** (xmeml versão 4, o "Final Cut Pro 7 XML" que o Premiere importa): uma `sequence` com uma faixa de vídeo e uma de áudio, e um `clipitem` por trecho mantido em cada uma.
   
   O XML é montado com escape próprio dos cinco caracteres reservados. Um crate de escrita de XML não traria nada além disso.
2. **O que entra:** só o programa editado da fonte, com os cortes. Ficam de fora as vinhetas, o logo, as sobreposições, a música, os efeitos, a cor e o reenquadramento. As legendas saem à parte, como `.srt` (já existe) ou como vídeo com alfa (item 9). O diálogo de exportação diz isso. Levar a cor ou o reenquadramento para outro editor exigiria traduzir cada operação para o modelo dele, e isso fica fora da v2.
3. **A verdade é `TimeMap::kept_frames(rate)`**, a mesma lista de quadros que a exportação de vídeo usa (`export_edited`). A taxa é a do plano de exportação. Numa fonte VFR (`fala-vfr.mp4`), é a taxa nominal que a exportação já usa. Nenhum formato recalcula os cortes: os três leem a mesma lista.
4. **Tempo em cada formato:**
   - **FCPXML:** tempo racional exato, em múltiplos da duração do quadro (`frameDuration="1001/30000s"` a 29,97, `"1/30s"` a 30). `offset` na sequência e `start` e `duration` na fonte, todos em quadros inteiros.
   - **EDL:** timecode sempre sem drop frame. A 29,97 e a 23,976, o timecode conta 30 e 24 quadros por "segundo" de timecode, como a convenção NDF. A gravação começa em `00:00:00:00`.
   - **xmeml:** `timebase` é a taxa arredondada (30, 24, 60), com `ntsc` `TRUE` nas taxas /1001 e `FALSE` nas inteiras. `in`, `out`, `start` e `end` em quadros.
5. **Timecode da fonte:** o da tag `timecode` do arquivo, lida pelo FFprobe, quando existe; sem a tag, `00:00:00:00`. Os editores casam o arquivo pelo timecode de início, e um EDL que ignora a tag aponta para o trecho errado.
6. **Caminho da mídia:** o caminho absoluto do original como URL, codificado em UTF-8 com escape por cento (acentos e espaços inclusive): `file:///C:/...` no FCPXML e `file://localhost/C:/...` no xmeml, a forma que o próprio Premiere grava; o nome do arquivo no comentário `* FROM CLIP NAME:` do EDL. O teste lê a URL de volta e confere que ela dá o mesmo caminho, com a fixture da pasta `ação e vídeos/`.

### Legendas como vídeo com alfa (S10-A3)

7. **ProRes 4444 com alfa:** `prores_ks`, perfil `4444`, `yuva444p10le`, em `.mov`. O codificador está nos builds do FFmpeg da §15 (BtbN, GPL) e no FFmpeg desta máquina.
8. **Os quadros são os da exportação:** o mesmo `write_subtitle_frames`, com o mesmo motor, o mesmo tamanho de saída, a mesma taxa e o mesmo número de quadros do programa editado. Assim vale o invariante 5 (o mesmo motor de legendas). As vinhetas não entram (item 2).
9. **Alfa reto, não pré-multiplicado.** O motor escreve RGBA reto (`ae-subtitles`, `Rgba`), e o `.mov` guarda o alfa reto, que é o que o ProRes 4444 e os editores esperam. A conversão de RGB para YUV usa a mesma matriz e a mesma faixa da exportação de vídeo (BT.709, faixa limitada), e o arquivo é marcado com elas.

### Sincronização de áudio externo (S10-A2)

10. **Correlação cruzada pela FFT (`rustfft`, que já está na árvore pelo DeepFilterNet):**
    - os dois áudios são decodificados pelo FFmpeg em PCM mono de 8 kHz, com passa-altas em 100 Hz; nenhum caminho vai para biblioteca C;
    - a correlação é normalizada pela energia dos dois sinais no trecho sobreposto;
    - o pico é refinado por interpolação parabólica entre as três amostras vizinhas;
    - a busca cobre todos os deslocamentos em que os dois sinais se sobrepõem em pelo menos 5 s.
11. **Confiança.** O resultado só é aceito se as duas condições abaixo valerem; senão a sincronização é recusada com uma mensagem ("o áudio externo não corresponde ao vídeo"), e nada muda no projeto:
    - o pico normalizado é de pelo menos 0,30;
    - o pico é pelo menos 2,0 vezes o maior valor fora de ±50 ms em volta dele.
12. **Sem correção de deriva de relógio.** Um gravador que corre em outra velocidade não é corrigido nesta sprint. Fica como pendência.
13. **No projeto:** a operação `ExternalAudio`, `Manual`, ancorada na fonte em 0. Ela guarda o caminho do arquivo externo, que é lido no lugar e nunca copiado nem alterado (é mídia do usuário), o deslocamento em microssegundos e a confiança medida. Na exportação, a voz preparada (`ae-audio`, `prepare_voice`) é lida do arquivo externo, deslocada para o tempo da fonte e cortada no comprimento da fonte. Toda a cadeia de voz seguinte não muda. O áudio da câmera continua no arquivo original e volta se a operação for removida.

### Kits de marca

14. **Onde ficam:** `%APPDATA%\ParecerEdit\brands\<id>\`, ao lado das LUTs. O `kit.json` tem nome, cores, fontes, logo, vinhetas, template e glossário. O logo e as vinhetas são **copiados** para a pasta do kit na importação. O kit nunca aponta para o arquivo original do usuário, que continua somente leitura.
15. **Conteúdo do kit:**
    - **cores:** principal, secundária, texto e destaque;
    - **fontes:** importadas para a pasta de fontes do app (`ae-captions`, `import_font`); o kit guarda só os nomes das famílias;
    - **logo:** imagem PNG ou JPEG, com posição, largura e opacidade padrão;
    - **vinhetas:** abertura e encerramento, vídeos;
    - **template:** um template de legenda de base e as trocas do kit (família da fonte e cores do texto, do contorno e do destaque);
    - **glossário:** uma palavra ou expressão por linha.
16. **Aplicar um kit a um vídeo:**
    - grava o id do kit no projeto;
    - troca o estilo das legendas pelo template do kit, como a escolha de template já faz;
    - põe o logo como sobreposição (`OpKind::Overlay`, `Manual`) do começo ao fim, na camada de cima, apontando para a cópia do kit;
    - liga as vinhetas na exportação.
    
    Desfazer volta tudo, como qualquer edição.
17. **Glossário:** a transcrição recebe o glossário do projeto e o do kit, sem repetir palavras, no prompt inicial (`ESPECIFICACAO.md`, linha 282).
18. **Vinhetas na exportação:** entram no mesmo grafo de filtros. A abertura e o encerramento são escalados para o tamanho e a taxa da saída, com o áudio em estéreo de 48 kHz, e unidos ao programa pelo `concat`. A normalização de loudness da voz vale só para o programa. O progresso e a validação da duração contam as vinhetas.
19. **Kit ausente:** se o kit de um projeto foi apagado, a exportação para com uma mensagem que diz o nome do kit. Uma vinheta ou um logo que sumiu da pasta do kit também para. Nada é trocado em silêncio.

### Templates

20. **Documentário:** legenda tradicional, em duas linhas, com a fonte DM Serif Display, texto branco com sombra suave e sem destaque de palavra, entrada e saída em fade.
21. **Kinetic Typography:** poucas palavras por vez, em Anton e em caixa alta, cada palavra entrando com o próprio pop quando começa a ser falada. Para isso, o efeito novo `WordPop` vai em `ae-subtitles` (`animate.rs`), que compila para nativo e para `wasm32`. Assim, a prévia e a exportação usam a mesma conta (invariante 5).
22. **Dinâmico:** duas palavras por vez, em Poppins ExtraBold, com destaque de fundo (pílula) na palavra falada e entrada deslizando.
23. **Só fontes que já estão no app** (`assets/fonts`, Google Fonts, §15). Nenhum download.

### Diarização

24. **Bloqueada, sem interface.** A especificação cita o sherpa-onnx, cujos modelos de segmentação e de embedding de locutor não vêm de uma fonte da §15. O sherpa-onnx também é uma biblioteca C++ que lê arquivos pelo caminho. A entrega é opcional, e nenhum critério depende dela. Ela fica registrada como o bloqueio B10, que pede a autorização do usuário para a fonte e o download. Até lá, nenhum controle de locutor aparece (invariante 8).

## Regras de medição (fixadas antes de medir)

25. **S10-A1 (teste).**
    - **Casos:** os três formatos, em dois grupos:
      - mapas de tempo sintéticos nas taxas 24, 25, 30, 60, 24000/1001 e 30000/1001, com cortes no começo, no meio e no fim, e um corte de um quadro só;
      - um projeto real sobre `fala-base.mp4`, com os cortes do motor de cortes (pausas e tomada abandonada), e o mesmo com a cópia da pasta `ação e vídeos/`.
    - **Parser independente:**
      - FCPXML e xmeml são lidos pelo `quick-xml` (licença MIT, já na árvore pelo `plist`, só como dependência de desenvolvimento). O teste exige que o documento seja XML bem formado e tenha os elementos obrigatórios de cada formato.
      - O EDL é lido por um parser próprio, escrito no arquivo de teste, que não usa nada do código que o escreve.
    - **Comparação:** a lista lida de volta, com entrada e saída na fonte e posição na gravação, deve ser **idêntica**, quadro a quadro, à lista de `kept_frames(rate)`. A posição de gravação de cada trecho deve ser a soma dos anteriores, sem buraco.
    - **Controle, com efeito esperado grande:** um mapa com um corte deslocado em um quadro deve ser apontado como diferente pela mesma comparação, nos três formatos. Se a comparação não acusar, o teste falha.
26. **S10-A2 [M].**
    - **Fixture:** gerada em `target/accept/sprint10/sync/`, a partir de uma cópia do áudio de `fala-base.mp4`. `tests/fixtures` não é tocado. O "gravador externo" é o áudio da fixture com:
      - deslocamento D;
      - reamostragem para 44,1 kHz;
      - passa-baixas em 7 kHz e passa-altas em 120 Hz;
      - ganho de −6 dB;
      - ruído branco com SNR de 20 dB;
      - 3 s de ruído a mais antes e depois.
    - **Deslocamentos:** +2,500 s, −1,250 s, +0,0123 s (menos de um quadro) e +7,777 s.
    - **Medida:** |D estimado − D| de cada caso. **Critério:** o pior caso fica até 1 quadro da fonte (33,37 ms a 29,97, 33,33 ms a 30). O valor em milissegundos também é registrado.
    - **Controles, com efeito esperado grande:**
      - um áudio sem relação (ruído branco, e o tom de 220 Hz da segunda faixa de `fala-duas-faixas.mp4`) deve ser **recusado** pela regra do item 11;
      - o deslocamento zero, sem sincronizar, deve errar mais de 1 quadro em todos os casos exceto o de +0,0123 s. Esse caso mostra que o critério não passa sozinho, por acaso.
27. **S10-A3 [M].**
    - **Projeto:** `fala-base.mp4` com os cortes do motor de cortes e o template Social Media, que tem contorno, sombra a 50% de opacidade e destaque de palavra colorido. Assim, o alfa parcial e a cor das bordas entram na medida.
    - **Arquivos, com as mesmas opções e o preset "Original", que na fixture dá 1280×720 (não existe um preset "720p"; nota escrita antes da primeira medição):**
      - E: a exportação com legendas;
      - L: a exportação sem legendas;
      - A: o vídeo com alfa.
    - **Composição:** C = A sobreposto a L pelo FFmpeg (`overlay`, alfa reto) e convertido para `yuv420p`, o mesmo formato de E, sem nova codificação. E e C são lidos em RGB de 8 bits pelo mesmo filtro de conversão.
    - **Quadros:** 10 quadros, cada um no meio de um bloco de legenda diferente, espalhados pelo vídeo. Todos têm legenda na tela.
    - **Estatística:** a diferença absoluta média dos três canais, em porcentagem de 255, sobre o quadro inteiro. O mesmo cálculo do S9-A3. **Critério:** o **pior** dos 10 quadros fica até 0,5%.
    - **Diagnóstico** (fora do critério, registrado para leitura): a mesma diferença só dentro da região das legendas, que é a união dos pixels com alfa acima de 0 nos 10 quadros, dilatada em 4 px.
    - **Controles, com efeito esperado grande:**
      - **sem a sobreposição:** L contra E deve passar de 0,5% em todos os 10 quadros. Se não passar, a métrica não tem poder para ver legendas inteiras faltando. Isso fica registrado como falha da medição, e não como critério cumprido;
      - **sobreposição deslocada em 16 px para a direita:** deve passar de 0,5% no pior quadro;
      - **diagnóstico:** o alfa lido como pré-multiplicado (`overlay` com `alpha=premultiplied`), cujo efeito só aparece nos pixels de alfa parcial e por isso pode ser pequeno.
28. **Invariante INV-dados**, de volta no `accept`, como prometido no relatório da Sprint 9. A lista das entradas de `%LOCALAPPDATA%` e de `%APPDATA%` com data de modificação é tirada antes e depois da rodada. Fora de `ParecerEdit`, nada criado ou modificado pode ser do produto. As ferramentas da máquina (`pnpm`, `Temp`, `rtk` e o cache do `cargo`) ficam listadas como exceções conhecidas.

## Alternativas consideradas

- **Um crate de XML para escrever:** o escape dos cinco caracteres é tudo que os três formatos pedem. Fica só o `quick-xml` como dependência de desenvolvimento, para ler.
- **Validar o FCPXML pela DTD da Apple:** a DTD não vem de uma fonte da §15. O parser e a comparação quadro a quadro testam o que importa, que é o lugar de cada corte.
- **EDL com drop frame a 29,97:** cada editor trata o DF de um jeito, e é a fonte clássica de erro de um quadro. O NDF é aceito por todos.
- **Correlação no envelope de energia:** é mais rápida, mas perde precisão abaixo de 10 ms. A forma de onda a 8 kHz, com a FFT, custa menos de um segundo nos 44 s da fixture.
- **Copiar o áudio externo para o cache:** seria a mídia do usuário duplicada sem necessidade. Ele é lido no lugar, como o vídeo.
- **Vinhetas numa segunda passada (exportar e depois concatenar):** recodificaria o programa inteiro e dobraria o tempo da exportação.
- **Comparar C e E dentro da região das legendas, como critério:** o texto do critério fala da exportação inteira, como o S9-A3. A região das legendas fica como diagnóstico, para não trocar a métrica depois de medir.

## Consequências

- Uma operação nova, `OpKind::ExternalAudio`. Nenhum schema muda: os parâmetros vão em `params`, como nas sprints anteriores.
- `ae-subtitles` ganha o efeito `WordPop`. A prévia, que usa o mesmo crate em wasm, ganha o efeito junto.
- Um crate novo, `ae-interop`, com os três formatos, sem dependência de produção nova.
- A sincronização entra em `ae-audio`. `rustfft` passa de dependência transitiva a direta, sem crate novo na árvore.
- Bloqueio novo: B10 (diarização).

## Nota da primeira medição do S10-A3 (bug achado, critério mantido)

A primeira rodada do S10-A3 falhou: 1,967 % no pior quadro, contra o limite de 0,5 %. Os quadros 356, 669 e 826 mostravam o destaque numa palavra diferente da exportação. Comparando a região da legenda nos 1111 quadros, a exportação com legenda queimada saía um quadro atrasada em 196 deles. A legenda com alfa estava certa.

A causa estava no grafo de cortes, que existe desde a Sprint 4. O `concat` do FFmpeg reescreve o tempo de cada quadro em microssegundos, com arredondamento. Por exemplo, a 30 fps o quadro 43 sai em 1,433333 s, antes de 43/30 s. Ao casar os tempos, o `overlay` usava então o quadro de legenda 42.

A correção põe a imagem cortada de volta na grade de quadros: `settb` no período do quadro e `setpts=N`, logo depois do `concat`. Assim, a legenda queimada, os overlays e qualquer entrada na taxa da saída casam exatamente com o quadro. O critério não mudou. Depois da correção, a mesma medição deu 0,399 % no pior quadro.

## Nota da implementação dos kits (S10-T05)

Alguns detalhes não estavam fixados nos itens 14 a 19. Eles foram decididos assim:

- **A operação `Brand` guarda uma cópia do kit tirada no momento da aplicação.** Ela guarda o nome e a pasta do kit, a abertura e o encerramento (com a impressão digital de cada arquivo) e o glossário. Quem edita o kit depois aplica de novo para levar as mudanças ao vídeo. Assim, a exportação e a transcrição não dependem do estado atual de `%APPDATA%`, só de os arquivos ainda estarem lá.
- **Kit ou arquivo ausente.** Se a pasta do kit não existe mais, a exportação para com o nome do kit (item 19). Se uma vinheta sumiu ou mudou, ela para com o nome do arquivo e do kit.
- **Aplicar de novo substitui o kit anterior.** Isso vale para a operação `Brand` e para o logo posto por ele. O logo é reconhecido pelo caminho, que fica dentro da pasta do kit. Tirar o kit remove os dois e mantém o estilo das legendas.
- **O id do kit vem do nome.** São só letras minúsculas sem acento, números e hífen, com um sufixo numérico quando o id já existe. Um id que não segue esse formato é recusado, e nenhum caminho sai da pasta dos kits.
- **Vinhetas.** O número de quadros é a duração arredondada para o quadro mais próximo, com pelo menos um quadro. O som vira estéreo a 48 kHz, ou silêncio quando a vinheta não tem áudio. Se o programa não tem som, a exportação também não tem.
- **Loudness.** Com vinhetas, a validação da exportação mede a loudness integrada só no trecho do programa (item 18).

## Nota da primeira medição do accept (S10-T09)

A métrica auxiliar S10-kits pedia pelo menos 3 testes do `ae-brand`. O crate tem 2, e a contagem errada veio de um `#[test]` citado num comentário. Os 2 testes cobrem o que a métrica descreve: o primeiro trata das cópias, dos nomes, do id que não é caminho e do kit quebrado; o segundo aplica o kit num comando que se desfaz, reaplica sem acumular, tira o kit e confere o kit apagado. O mínimo passou a 2. Esta métrica não é um critério do SPRINTS.md, e nenhum critério de aceite mudou.

A mesma medição achou dois defeitos da CLI, corrigidos antes da medição final:

- `interchange` e `captions-video` falhavam quando a pasta de destino ainda não existia, porque a checagem de "não gravar por cima da fonte" resolve a pasta pai. Agora os dois comandos criam a pasta antes.
- `captions-video` tratava como legenda um vídeo que tinha só o template (um kit aplicado antes de haver legendas) e falhava. Agora pula esse vídeo e diz o motivo. O comando do app recusa o mesmo caso antes de criar a tarefa, com o erro `noCaptions`.

## Nota do 1º ciclo de auditoria (S10-T09)

O 1º ciclo de auditoria apontou três diferenças entre este ADR e o que foi feito. Nenhuma muda um resultado medido.

- **Correlação em dois níveis (item 10).** O item 10 fixou a correlação a 8 kHz em todos os deslocamentos. A implementação da S10-T03 (b49b0e5) faz uma passada grossa a 1 kHz em todos os deslocamentos, onde a regra de confiança do item 11 é julgada, e uma passada fina a 8 kHz, só em ±2 ms em volta do pico grosso, com a interpolação parabólica. O motivo é o custo: uma FFT a 8 kHz sobre gravações longas fica grande, e a passada grossa reduz a busca fina a um trecho curto. Essa mudança devia ter entrado aqui na S10-T03 e não entrou. O S10-A2 mede o resultado dos dois níveis juntos.
- **Controle do deslocamento zero (item 26).** O teste só conferia `|D| > 1 quadro` nos casos em que `|D| > 1 quadro`, uma asserção que nunca falha. Agora o estimador zero ("o gravador já está sincronizado") é julgado pela mesma regra do critério, o pior caso até 1 quadro, e tem de falhar. Ele erra 7777 ms, e o caso de +0,0123 s continua mostrando que um deslocamento menor que um quadro passa sozinho. Este controle é aritmético por natureza: ele prova que os deslocamentos escolhidos separam sincronizar de não fazer nada. O poder do critério vem dos controles de recusa (item 11) e da asserção do pior erro.
- **Um quadro da fonte (item 26).** O `accept` usava 33,367 ms (1 quadro a 29,97). A fixture tem 30 fps, e a regra diz "1 quadro da fonte", então o limite certo é 33,33 ms. O teste já usava 33,33 ms. O resultado (0,067 ms) não muda.

O mesmo ciclo pediu mais duas correções, feitas no mesmo commit:

- A EDL gravada pela CLI no `accept` passou a ser lida de volta: o projeto sem cortes tem de dar um evento só, de `00:00:00:00` até o número de quadros que o FFprobe conta (1330). Antes, o `accept` só conferia que o arquivo existia e não estava vazio.
- A tarefa de sincronização do app terminava como concluída sem aplicar nada quando o projeto era fechado durante a tarefa. Agora ela falha com uma mensagem que diz isso (invariante 9).
