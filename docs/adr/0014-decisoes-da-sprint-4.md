# ADR 0014 — Decisões da Sprint 4 (legendas)

- **Status:** aceito
- **Data:** 2026-12-10
- **Sprint:** 4

## Contexto

A Sprint 4 transforma o motor de legendas da prova P2 (ADR 0005) no módulo completo da §9.4: templates, estilos, animações, segmentação PT-BR, blocos derivados dos cortes, prévia no player e exportação com a legenda gravada na imagem e em SRT, VTT e ASS.

## Decisão

### Motor e templates

1. **Template em JSON versionado** (`TEMPLATE_VERSION = 1`, campos em `snake_case`, campos desconhecidos recusados). Os tamanhos são relativos para servir a qualquer resolução: a fonte é fração da altura do quadro; contorno, sombra e margens são frações do tamanho da fonte; posição e largura máxima são frações do quadro. Cores em `#RRGGBB` ou `#RRGGBBAA`. A validação recusa valores fora das faixas que o desenho e a segmentação supõem.
2. **As quebras de linha vêm da segmentação, nunca do desenho.** Um bloco chega ao motor já dividido em linhas; o motor não quebra texto. Assim a prévia, a exportação e os arquivos SRT, VTT e ASS mostram as mesmas linhas. Se a linha mais larga não cabe na largura máxima, o bloco inteiro diminui até caber.
3. **Área segura de título de 5% em cada lado.** A posição vertical do template é limitada a ela, e a largura máxima também. As áreas seguras de TikTok, Reels e Shorts são só uma sobreposição de conferência na prévia.
4. **Composição em camadas, em inteiros:** caixa ou pílula de fundo por linha, sombra (cópia deslocada do texto contornado, com desfoque de caixa), contorno (dilatação do texto por um disco, com máximo deslizante por linha), pílula de destaque e por fim o texto. A camada do bloco é composta sobre o quadro com a opacidade da animação. Nada de `tiny-skia` (ADR 0005 deixou adiado): as operações necessárias são poucas e em inteiros garantem bytes iguais no nativo e no WASM.
5. **Animações só com soma, multiplicação e divisão de `f32`** (suavização cúbica e "back" por polinômios). Funções transcendentes (`sin`, `powf`) podem diferir no último bit entre a biblioteca matemática do nativo e a do WASM. Entrada e saída dividem o bloco: nenhuma passa da metade da duração dele.
6. **Destaque da palavra falada** por cor, escala (a palavra é composta maior na mesma linha) ou pílula de fundo, com cor própria para o texto sobre a pílula. Entre duas palavras (pausa) nada é destacado.
7. **Typewriter e palavra a palavra seguem a fala:** as letras de cada palavra aparecem ao longo do tempo em que ela é dita; no palavra a palavra, cada palavra aparece quando começa a ser dita. A primeira palavra já aparece no início do bloco, que nunca fica vazio. O lugar das palavras não muda enquanto elas aparecem.
8. **Paridade medida em todos os templates** (`S4-paridade`): 6 templates × 12 instantes (entradas, destaques, palavra a palavra e saídas) em 1080×1920, nativo contra WASM no V8. A meta é nenhum pixel diferente.

### Fontes

9. **Fontes da v1:** Poppins Regular, SemiBold, Bold e ExtraBold, Anton e DM Serif Display, todas OFL-1.1, baixadas de `google/fonts` com autorização do usuário; os SHA-256 estão em `assets/fonts/SHA256SUMS`. O binário nativo as embute; o módulo WASM não (a prévia as entrega ao módulo), para não crescer.
10. **Emojis: limitação registrada.** O usuário preferiu não trazer a Noto Color Emoji (25 MB). Sem uma fonte com o glifo, o emoji não é desenhado (o motor nunca usa as fontes do sistema). Volta a ser avaliado quando houver pedido.
11. **Família ausente é erro, não substituição.** `Engine::has_family` permite à exportação recusar um template cuja fonte não foi carregada, em vez de desenhar com outra fonte em silêncio.

12. **Fontes importadas:** só TTF e OTF, copiadas para `%APPDATA%\ParecerEdit\fonts` (configuração do usuário, que sobrevive a uma limpeza do cache; o arquivo original só é lido). Um nome repetido com outro conteúdo ganha " (2)", nunca sobrescreve. Ao importar, o app lê o que a fonte diz da própria licença (permissão de incorporação do OS/2, licença e copyright da tabela `name`, via `ttf-parser`, que já estava na árvore pelo `fontdb`) para o aviso que o usuário precisa ver; uma fonte "restrita" recebe aviso mais forte, mas a decisão é do usuário. Um arquivo ilegível na pasta é erro mostrado, não fonte que some em silêncio.

### Segmentação PT-BR

13. **O bloco termina em fim de frase (`.`, `!`, `?`, `…`), em pausa de 700 ms ou mais, num corte e quando um limite é atingido:** caracteres por linha e linhas (tradicional) ou palavras e uma linha (dinâmico), mais a duração máxima. O corte encerra o bloco porque ali a imagem salta.
14. **Nenhuma linha nem bloco termina em artigo, preposição (com as contrações: do, da, no, na, ao, à, pelo, pela, num, numa…) ou conjunção.** Entre os blocos possíveis, o maior que respeita a regra; entre as quebras de linha, a que respeita a regra e deixa as linhas mais parecidas. Palavra seguida de pontuação ("de,") fecha a frase e pode terminar a linha.
15. **Conflito com o limite de 42 caracteres: o limite vence.** Se nenhuma divisão respeita a regra (uma sequência de palavras funcionais maior que o bloco), o bloco fica com o máximo de palavras que cabe. Uma palavra maior que a linha fica sozinha no bloco, sem ser partida.
16. **Duração:** o bloco fica no ar no mínimo a duração mínima e o tempo de leitura (caracteres ÷ cps), sem passar da duração máxima e sem invadir o bloco seguinte.
17. **S4-A2 é medido por 30 casos de snapshot (`insta`)**, revistos um a um, em `crates/ae-subtitles/tests/segmentation.rs`.

### Blocos derivados e blocos fixados

18. **O projeto guarda só o que o usuário decidiu.** O template de cada mídia fica numa operação `CaptionStyle` (manual, aceita, com o template inteiro nos parâmetros, para que os ajustes do painel de estilo não mudem se um template embutido mudar). Os blocos editados ficam em operações `CaptionBlock` fixadas, com os ids das palavras linha a linha. Todo o resto é derivado na leitura (`ae-captions::derive`) das palavras que sobrevivem aos cortes aceitos. Não existe "rodar o módulo de legendas" para regenerar blocos: mudar os cortes já os atualiza.
19. **Sem `CaptionStyle`, a legenda está desligada.** Não há template padrão implícito. Um template guardado que não pode ser lido (JSON inválido ou versão desconhecida) é erro mostrado ao usuário, nunca substituído em silêncio.
20. **Uma só função gera a cena.** `derive` produz o `Scene` que a prévia entrega ao WASM e que a exportação desenha, o que garante o invariante 5 por construção.
21. **Quais palavras sobrevivem:** a mesma regra da transcrição (`removed_words`: a palavra some quando a maior parte dela está dentro de um corte). Os tempos vêm do `TimeMap` dos cortes aceitos; uma palavra só raspada por um corte fica com a parte que sobrou.
22. **Regras dos blocos fixados:**
    - com todas as palavras cortadas, o bloco fica oculto mas continua no projeto, e volta se o corte for desfeito;
    - com parte das palavras cortadas, mostra só as que sobraram, sem as linhas que ficaram vazias, com o tempo tirado delas;
    - os blocos fixados são fronteiras: a segmentação automática roda em cada trecho entre eles, então um corte só refaz os blocos do seu trecho;
    - um bloco fixado também recebe a duração mínima do template, e nenhum bloco invade o seguinte;
    - uma palavra reivindicada por dois blocos fica com o mais antigo;
    - a correção do texto mantém o id da palavra, então o bloco continua com ela; uma nova transcrição troca os ids, e os blocos fixados da transcrição antiga ficam ocultos (voltam com o desfazer).
23. **Editar blocos é um comando só** (`captions.edit`): dividir, juntar, mudar a quebra de linha ou o estilo de um bloco substitui de uma vez os blocos editados que compartilham palavras com a edição. Desfixar (`captions.unpin`) devolve as palavras à segmentação automática.
24. **Os comandos de cortes só aceitam cortes e ganhos.** `set_state` e `adjust_range` recusam o id de uma operação de legenda.

### Exportação

25. **Legenda gravada por um pipe RGBA.** O exportador desenha cada quadro com o mesmo motor da prévia e o manda pela entrada padrão do FFmpeg (`-f rawvideo -pix_fmt rgba -i pipe:0`). O grafo o põe sobre a imagem já cortada, depois do `concat` (`[vout][1:v]overlay=0:0:eof_action=pass`), então os tempos são os da saída. São exatamente tantos quadros quanto a saída tem, na taxa dela. `eof_action=pass` e não `shortest`: se os quadros acabarem antes, a imagem segue e o erro do escritor falha a exportação.
26. **Quadro repetido não é redesenhado.** `Scene::frame_key` diz quando dois instantes desenham os mesmos pixels (mesmo bloco, mesmo estado de animação); o quadro anterior é reenviado. Spike em 60 s de 1080p30 com NVENC (RTX desta máquina), template Social Media com destaque e pop:

    | Modo | Tempo ÷ duração |
    |---|---|
    | sem legenda | 0,061× |
    | quadro inteiro, desenhando todos | 0,448× |
    | faixa de 40% da altura, desenhando todos | 0,385× |
    | faixa com reuso | 0,117× |
    | quadro inteiro com reuso (adotado) | 0,167× |

    O desenho domina (cerca de 13 ms por quadro). O quadro inteiro com reuso fica longe da meta de 1× e dispensa calcular e deslocar uma faixa, o que mantém a prévia e a exportação iguais por construção.
27. **O escritor de quadros roda numa thread por tentativa de encoder.** Se o FFmpeg falha ou é cancelado, o escritor encontra o pipe fechado, e vale o erro do FFmpeg. Se o FFmpeg termina bem, um pipe fechado só quer dizer que ele já leu o que precisava. Qualquer outro erro de escrita falha a exportação. Cada nova tentativa (encoder seguinte) gera os quadros de novo.
28. **Fonte ausente é erro antes de codificar** (`ExportError::MissingFont`), com a família no texto.
29. **SRT, VTT e ASS ao lado do vídeo**, com as mesmas linhas da legenda gravada (caixa alta incluída) e tempos da saída: SRT e VTT em milissegundos, ASS em centésimos. O arredondamento nunca deixa um bloco vazio nem sobreposto ao anterior. O ASS leva um estilo com fonte, tamanho, cores, contorno, sombra ou caixa, alinhamento e margem; animações e destaque da palavra não vão para os arquivos. Chaves e barra invertida do texto são trocadas no ASS, onde abririam comandos.

### Prévia e interface

30. **A prévia roda o mesmo módulo WASM num Web Worker**, que desenha num `OffscreenCanvas` do tamanho da exportação; a página só escala o canvas sobre a imagem do player. Desenhar nunca segura a interface. `ae_render_at` diz se o quadro mudou (mesma chave de `Scene::frame_key` da exportação), e o worker só copia os pixels quando mudou.
31. **O tempo da prévia é o da exportação.** O player informa o `mediaTime` de cada quadro apresentado (`requestVideoFrameCallback`, e também depois de cada busca). A camada o converte em quadro da fonte na taxa da exportação, acha o trecho mantido (`TimeMap::kept_frames`, enviado pelo shell) e calcula o início do quadro de saída com o mesmo arredondamento para cima de `FrameRate::frame_start`, em aritmética inteira. Quadro cortado: camada vazia.
32. **Áreas seguras** de TikTok, Reels e Shorts são margens aproximadas, tiradas das orientações públicas das plataformas para vídeo 9:16. São uma guia visual ligada e desligada no painel; o motor não as aplica.
33. **CSP:** `script-src 'self' 'wasm-unsafe-eval'` (compilar o módulo), `worker-src 'self'` e `connect-src` com o protocolo `stream` (as fontes importadas chegam ao worker por ele). O worker compila a partir dos bytes quando o servidor não manda `application/wasm`.
34. **Fontes importadas ficam em `%APPDATA%\ParecerEdit\fonts`**, junto das configurações: são escolha do usuário e valem para todos os projetos, não são cache. A interface mostra licença, URL, copyright e os bits de incorporação (OS/2 `fsType`) de cada fonte, e avisa quando a fonte declara uso restrito.
35. **Fonte ausente na exportação do app é erro do comando**, antes de criar a tarefa (código `missingFont`), para o usuário ver na hora e não como tarefa falha.
36. **Tempo de um bloco segue suas palavras.** Editar o tempo é mover palavras entre blocos: dividir na palavra, juntar com o próximo, quebrar a linha. Não há arrastar livre de bordas: um bloco com tempo que não bate com a fala quebraria a regra de derivar tudo das palavras (invariante 2). O texto é corrigido na palavra (mesmo comando da transcrição), e o estilo pontual é a cor do bloco sobre o estilo do template.
37. **Galeria de templates desenhada pelo motor**, num worker próprio, com uma frase de amostra no instante em que todas as palavras já entraram. A proporção da miniatura é a da exportação, limitada a 1:1: o tamanho da letra segue a altura do quadro, e uma miniatura 16:9 pequena a deixaria ilegível. A seção Templates da barra lateral mostra a mesma galeria e aplica no vídeo selecionado.
38. **Mudanças de estilo chegam ao projeto depois de 350 ms parados**, para um controle deslizante não criar dezenas de passos de desfazer.

### Medição do aceite

39. **S4-A1 compara a camada do app com a exportação, quadro a quadro de saída.** Fonte cinza lisa (1080p30), três cortes com emendas em 4, 9 e 14 s de saída, cena densa do template Highlight (um bloco por segundo, três palavras de 300 ms). A sonda do app captura o canvas da camada em 20 quadros onde a imagem muda: entrada de bloco depois de cada emenda, outras entradas e troca de palavra destacada. O canvas capturado é composto sobre o cinza (alfa reto) e comparado com o mesmo quadro da exportação, decodificado pelo índice (`select=eq(n,N)`). Um pixel conta como diferente quando algum canal passa de 32: a exportação H.264 é 4:2:0, e as bordas das letras não podem bater pixel a pixel com uma imagem RGBA inteira. Denominador: todos os pixels do quadro. Limite: 0,5%, como na SPRINTS.md. Valores fixados antes da primeira medição.
40. **Controle do S4-A1:** as mesmas capturas contra o quadro anterior da exportação precisam falhar (mais de 0,5%) nas 20 amostras. Sem isso, uma prévia um quadro atrasada passaria. A sonda também confere que cada captura mostra o `atUs` que o `FrameRate::frame_start` do Rust dá para aquele quadro de saída.
41. **S4-A4 conta quadros pelo `mediaTime`** que o `requestVideoFrameCallback` informa durante 15 s de reprodução que atravessam as três emendas. Denominador: os quadros mantidos entre o primeiro e o último apresentado (os cortados são pulados pelo player e não contam). Numa só abertura do app, a sonda toca quatro passadas alternadas: camada acompanhando o vídeo, camada parada, camada acompanhando, camada parada. **O valor é a pior passada com camada.** As passadas paradas são o controle: um soluço da máquina cai nos dois tipos, e um custo da camada aparece só nas passadas dela. Cada passada registra quadros descartados (`getVideoPlaybackQuality`), long tasks da thread principal, intervalos de `requestAnimationFrame`, foco e visibilidade da janela, tudo na nota. Regra fixada depois de uma execução com 94,4% (25 quadros descartados em pares a cada ~35 quadros, sem controle na época) seguida de outra com 100% e controle a 100% (logs locais `logs/s4-accept2.log` e `logs/s4-accept3.log`, fora do git; a nota da execução reprovada: 423 de 448 quadros, 25 descartados, faltando os quadros da fonte 83 84 116 117 170 187 188 222 223 258 259 293 294 383 384 416 417 451 452 486 487 578 579 613 614). Uma métrica extra, `S4-previa-sincronia`, mede a fração dos quadros apresentados cujo próprio quadro de legenda o worker desenhou (meta 95%, pior passada com camada).
42. **S4-A5 confere os arquivos contra as palavras, não contra a cena.** O `fala-base.mp4` é transcrito, cortado e exportado com legendas pela CLI; o ffprobe lê SRT, VTT e ASS; cada legenda começa no início da sua primeira palavra levado pelos cortes (`TimeMap::to_output`, tolerância 1 ms, ASS 10 ms) e termina depois da última palavra e antes da próxima legenda.
43. **S4-A6 usa uma cena sintética densa** (bloco de Social Media a cada segundo, com pop e destaque) sobre os 10 min de 1080p e 60 cortes: a fonte longa é um tom, sem fala para transcrever. O tempo inclui a validação da saída. A nota grava encoder, processador e placa de vídeo.

### Dependências

44. **`ttf-parser` sem manutenção (RUSTSEC-2026-0192) fica aceito, com exceção nomeada no `deny.toml`.** O aviso (de 2026-06-28) entrou na base local de avisos durante a sprint e é de crate sem manutenção, não de vulnerabilidade. O motor usa o `ttf-parser` direto para ler nomes e bits de incorporação das fontes, e o `cosmic-text` depende dele pelo `fontdb`: trocar só o uso direto pelo `skrifa` (a alternativa indicada) não tiraria o crate do grafo. A exceção vale só para esse ID. Revisar quando o `cosmic-text` trocar de leitor de fontes ou se sair um aviso de vulnerabilidade no `ttf-parser`.

## Alternativas consideradas

- **Quebra de linha pelo motor (`cosmic-text` com `Wrap::Word`):** rejeitada. A quebra dependeria da largura em pixels e poderia divergir das linhas dos arquivos SRT, VTT e ASS e da regra de não quebrar depois de artigo ou preposição.
- **Faixa só com a área da legenda:** 0,117× contra 0,167× do quadro inteiro, ao custo de calcular a faixa que cobre todos os blocos e posições. Fica como otimização se a meta apertar.
- **Contorno desenhando o texto várias vezes deslocado:** rejeitada. Custa um desenho do texto por pixel do disco; a dilatação custa um passe por raio distinto.

## Consequências

- O módulo WASM passou de 2,3 MB para 2,5 MB (leitura de JSON).
