# Sequência de vários vídeos

Uma **sequência** junta trechos de vários vídeos do projeto num vídeo só. Cada trecho é um **clipe**: uma entrada e uma saída num vídeo. O mesmo vídeo pode aparecer em mais de um clipe, em qualquer ordem. Os vídeos originais nunca são alterados.

Um projeto sem sequência funciona como antes: a timeline mostra um vídeo só.

## Montar e desfazer

- **Montar sequência** (na timeline) põe todos os vídeos do projeto, inteiros, na ordem de importação.
- Também dá para arrastar um vídeo da lista de mídia até a timeline. No primeiro arrasto, a sequência nasce com o vídeo que estava na tela e o vídeo arrastado, do lado em que você soltou.
- Com uma sequência montada, um vídeo importado entra como clipe no fim.
- **Desfazer a sequência** (no menu da timeline) volta à timeline de um vídeo só. Os cortes de cada vídeo ficam. A música da sequência sai junto. `Ctrl+Z` traz tudo de volta.

A sequência existe a partir da versão 2.1. A versão 2.0 não conhece a sequência e não lê as operações de um projeto com sequência. A linha de comando dela recusa o projeto com uma mensagem. O app dela abre o projeto, mas mostra "Algo deu errado" e os painéis vazios. Ele grava no arquivo só o proxy e a análise do vídeo; a sequência e os cortes ficam como estavam. Depois de **Desfazer a sequência**, a 2.0 volta a ler o projeto inteiro.

## Editar a sequência

Na sequência, os gestos editam os clipes, não os cortes do vídeo:

- **Dividir** (`S` ou `Ctrl+B`): divide o clipe no playhead.
- **Apagar** (`Delete`): apaga o clipe escolhido; o resto encosta.
- **Aparar:** arraste a borda de um clipe. Um clipe tem pelo menos 40 ms.
- **Mover:** arraste o corpo do clipe para mudar a ordem; o resto encosta.
- **Cortar um trecho:** segure `Shift`, arraste sobre a timeline para marcar o trecho e aperte `Delete`. Os clipes são divididos nas pontas, e o que fica dentro sai.

Os cortes do vídeo (silêncios, vícios e os que você aceitou) continuam sendo do vídeo. Eles valem em todos os clipes daquele vídeo e se editam como sempre: no painel de cortes, na revisão e pelo texto.

Um clique num clipe escolhe o vídeo dele nos painéis (Texto, Legendas, Áudio, Imagem e Cortes), que continuam sendo de um vídeo. `Ctrl` + clique escolhe mais de um clipe.

## Transições

Entre dois clipes, a passagem pode ser um corte seco (o padrão), uma **dissolução** ou uma **passagem pelo preto**. A transição pertence ao clipe que entra.

- **Criar:** passe o mouse na emenda, na faixa estreita ao pé dos clipes, e clique no **+**. Ela nasce como dissolução de 0,5 s.
- **Trocar o tipo ou a duração:** clique no bloco da transição. O menu tem **Dissolver**, **Passar pelo preto** e as durações de 0,25 s, 0,5 s, 1 s e 2 s.
- **Mudar a duração com o mouse:** arraste uma borda do bloco. A duração vai de 0,1 s a 3 s.
- **Apagar:** com o bloco escolhido, aperte `Delete`, ou use **Apagar a transição** no menu. `Ctrl+Z` desfaz.

A transição fica metade antes e metade depois do corte, e a sequência não muda de duração.

**Clipes curtos:** um clipe cede a cada transição no máximo metade dos seus quadros, menos um. Num clipe curto, o bloco fica menor que a duração escolhida, porque mostra a duração que a exportação vai usar.

**Alças:** na dissolução, a exportação usa os quadros do vídeo antes e depois de cada clipe (as alças). Quando o vídeo acaba antes, o primeiro ou o último quadro fica parado no lugar da alça, e o som que falta é silêncio.

O som cruza junto com a imagem, sem clique. Na dissolução, as duas vozes se misturam com o nível constante. Na passagem pelo preto, o som de um clipe desce até o corte e o do outro sobe depois dele.

## Prévia

O player toca a sequência sem pausa nas emendas, mesmo entre vídeos de taxas de quadros diferentes.

A prévia da sequência mostra cada clipe como a exportação vai sair:

- as legendas do vídeo do clipe, desenhadas pelo mesmo motor da exportação, no formato da sequência;
- o enquadramento, o zoom de ênfase e a cor do vídeo, com o clipe encaixado no formato da sequência como na exportação, com as barras;
- a voz tratada e os efeitos sonoros do clipe;
- a música da sequência, com o ducking da exportação;
- a música e as sobreposições do vídeo do clipe, presas ao clipe.

Na emenda, as camadas trocam junto com a imagem do vídeo que entra.

Nas transições, a prévia mostra a mistura da exportação com uma diferença: o lado que espera fica parado. Antes do corte, o clipe que entra fica no primeiro quadro dele. Depois do corte, o que sai fica no último quadro. A exportação mostra esses lados em movimento, pelas alças. Na prévia, a voz não se mistura e troca no corte, como num corte seco. Isso mantém a prévia em dia nas passagens e nos pulos.

Os controles **Antes/Depois** da voz, **área segura** das legendas e **Mostrar o quadro inteiro** valem também no modo sequência.

Na prévia, a voz tratada e a música da sequência ficam quase sempre a até 1 quadro da imagem. A música toca pelo relógio de áudio do sistema, contínua. No quadro em que a imagem pula um corte, ela pode ficar um pouco mais de 1 quadro distante da imagem nesse único quadro (medimos até 38 ms), e às vezes a voz passa disso por instantes (até 42 ms). Isso só acontece na prévia. Na exportação, o som fica no lugar.

## Formato

A largura, a altura e a taxa de quadros da sequência vêm do primeiro clipe, já com a rotação aplicada. Para trocar, abra as **Configurações do projeto**, em **Formato da sequência**:

- escolha outra largura, altura e taxa. Os lados precisam ser pares, de 2 a 8192;
- ou volte a seguir o primeiro clipe.

Cada clipe é levado ao formato da sequência com barras, centrado, sem cortar a imagem.

## Música da sequência

Na ferramenta **Faixas**, com a sequência na tela, a seção **Música da sequência** põe música na sequência inteira:

- **Adicionar música** põe a música no ponto do cursor da sequência;
- cada trecho tem **Início** (em ms), **Volume**, **Entrada** e **Saída** (fades), **Abaixar sob a fala** e o botão de apagar;
- o **ducking da sequência** tem os mesmos ajustes do ducking de um vídeo: ligado ou desligado, profundidade, ataque e soltura.

A música abaixa sob a fala de cada clipe, pela análise de voz do vídeo dele, e o abaixamento pode atravessar uma emenda. Se um vídeo da sequência ainda não foi analisado, a seção **Música da sequência** já avisa, com o nome do vídeo: a música não abaixa sob os clipes dele na prévia. A exportação para e diz qual é o vídeo. Aguarde a análise dele ou desligue o ducking da sequência.

### A faixa de música na timeline

Embaixo dos clipes, a timeline da sequência tem a faixa de música. Ela mostra os trechos em verde (em cinza quando o arquivo sumiu), com o nome e as batidas, e o abaixamento da música por cima, em verde, ou em amarelo quando você ajustou a região. Na faixa:

- **Mover:** arraste o corpo de um trecho. Dois trechos não se sobrepõem.
- **Aparar:** arraste a borda de um trecho. A borda do começo também muda o ponto de entrada no arquivo.
- **Fades:** arraste as alças nos cantos de cima do trecho: a da esquerda marca o fim da entrada, a da direita o começo da saída.
- **Ímã:** com o ímã ligado (`N`), as bordas param nas bordas dos clipes, no playhead e nas bordas dos outros trechos. `Alt` solta.
- **Profundidade de uma região:** arraste a região do abaixamento para baixo ou para cima, de 6 a 30 dB.
- **Desligar ou voltar ao padrão:** clique com o botão direito numa região e escolha **Desligar nesta região** ou **Voltar ao padrão**. O ajuste fica preso à fala daquele vídeo e vale enquanto ela estiver num clipe, mesmo depois de mover, aparar ou dividir o clipe.
- **Apagar:** escolha um trecho e aperte `Delete`, ou clique com o botão direito e escolha **Apagar o trecho de música**.
- **Soltar um arquivo:** solte um arquivo de áudio do Windows (MP3, WAV, FLAC, OGG, M4A, AAC, AIFF, Opus ou WMA) na faixa para pôr a música ali, no ponto onde ele caiu. Um vídeo, ou um arquivo solto fora da faixa, vai para a importação de sempre.

Cada gesto é um passo do histórico: `Ctrl+Z` desfaz e `Ctrl+Y` refaz. A faixa e a seção **Música da sequência** mostram sempre a mesma música.

### A música e as sobreposições de cada vídeo

A música e as sobreposições que você pôs num vídeo, na ferramenta **Faixas**, entram na sequência presas ao clipe dele, na prévia e na exportação:

- o que cai dentro do clipe toca e aparece no mesmo ponto do vídeo;
- o que cai fora do clipe fica de fora, e um trecho cortado no começo continua do ponto do corte;
- a música do vídeo abaixa sob a fala dele, como no vídeo sozinho;
- a sobreposição fica sobre a imagem do vídeo, com o enquadramento dele, e acompanha as barras do encaixe no formato da sequência.

Um trecho de música ou uma sobreposição que atravessa dois clipes fica cortado na emenda. A marca de cada vídeo continua de fora: a sequência só usa a abertura e o encerramento do primeiro clipe.

## Sobreposições da sequência

Uma sobreposição da sequência é uma imagem (um logotipo, um selo) ou um texto por cima da sequência inteira. Ela fica sobre os clipes, as legendas e as transições, e atravessa as emendas sem recomeçar os fades. Na ferramenta **Faixas**, com a sequência na tela, a seção **Sobreposições da sequência** tem:

- **Adicionar imagem:** escolha um PNG, JPG, WEBP, BMP ou TIFF. A imagem entra no ponto do cursor da sequência, por 5 s (ou até o fim da sequência).
- **Adicionar texto:** digite o texto em **Texto novo** e aperte o botão (ou `Enter`). Ele entra no mesmo ponto, com o modelo **Minimalista**.
- **A lista:** clique numa sobreposição para escolhê-la. O botão da lixeira a apaga.
- **O formulário** da sobreposição escolhida tem **Início** e **Fim** (em ms), **Opacidade**, **Fade de entrada** e **Fade de saída**, **Camada** (de 1 a 4; a de número maior fica por cima) e **Largura**.
  - Numa imagem, **Centro X** e **Centro Y** são o centro dela, em porcentagem do quadro da sequência.
  - Num texto, **Base Y** é a borda de baixo do bloco, e **Largura** é a largura máxima da linha. O alinhamento vem do modelo. Há também **Texto** (com **Aplicar o texto**), **Modelo** (os modelos de legenda) e **Tamanho**, em porcentagem da altura do quadro, de 2 % a 20 %.

Quando os dois fades não cabem na duração, eles diminuem na mesma proporção. O texto é parado: ele usa a fonte, a cor, o contorno, a sombra e o fundo do modelo, sem animação e sem a palavra destacada.

### A faixa de sobreposições na timeline

Entre os clipes e a música, a timeline da sequência tem a faixa de sobreposições, com uma linha por camada usada, a de número maior em cima. Uma imagem aparece em lilás, um texto em âmbar e uma imagem cujo arquivo sumiu em cinza. Cada bloco mostra o nome do arquivo ou o começo do texto, e as rampas dos fades nos cantos de cima. Na faixa:

- **Mover:** arraste o corpo de um bloco.
- **Aparar:** arraste a borda de um bloco.
- **Fades:** arraste as alças no alto do bloco: a da esquerda marca o fim da entrada, a da direita o começo da saída. Cada fade vai até 10 s.
- **Ímã:** com o ímã ligado (`N`), as bordas param nas bordas dos clipes, no playhead e nas bordas das outras sobreposições. `Alt` solta.
- **Apagar:** escolha um bloco e aperte `Delete`, ou clique com o botão direito e escolha **Apagar a sobreposição**.

O bloco escolhido na faixa é o mesmo escolhido no painel. Cada gesto é um passo do histórico: `Ctrl+Z` desfaz e `Ctrl+Y` refaz.

### Na prévia e na exportação

A prévia mostra a sobreposição nos mesmos pixels da exportação, com a opacidade do quadro. A exportação a põe em cada pedaço da sequência pela mesma conta: o fade não recomeça numa emenda nem na janela de uma transição. As sobreposições da sequência não vão para o FCPXML, a EDL nem o XML do Premiere, como a música. **Desfazer a sequência** apaga as sobreposições da sequência com ela, e `Ctrl+Z` as traz de volta.

## Exportar

Com a sequência na tela, **Exportar** (ou `Ctrl+E`) abre **Exportar sequência**. Em **O que exportar**:

- **Vídeo editado (MP4):** cada clipe sai pelo caminho de exportação do seu vídeo, com cortes, legendas, voz tratada, efeitos, enquadramento e cor. Depois, os segmentos são emendados sem uma segunda codificação da imagem. O som da sequência inteira é normalizado uma vez, no volume final do vídeo do primeiro clipe (ou −16 LUFS). A abertura e o encerramento do kit de marca do vídeo do primeiro clipe entram uma vez cada.
- **FCPXML, EDL ou XML do Premiere:** só os cortes de cada clipe, na ordem da sequência, apontando para os vídeos originais, e as transições da imagem (dissolução e passagem pelo preto). Uma transição sai como corte seco quando não cabe nos trechos vizinhos ou quando falta alça no vídeo para a dissolução. O som não leva transição nesses arquivos. Vinhetas, música, sobreposições, legendas, áudio tratado e efeitos ficam de fora. Cada clipe tem os mesmos quadros do vídeo exportado. No EDL, cada evento traz também o caminho do arquivo, para separar dois vídeos de mesmo nome.

A exportação nunca grava por cima de um arquivo que ela lê: os vídeos do projeto, a música e as imagens da sequência, a música e as sobreposições de cada vídeo, as vinhetas e o som de um gravador externo.

Ainda não testamos, num editor de verdade, a abertura de uma sequência com vídeos de taxas diferentes: no FCPXML, o Final Cut costuma ser estrito com o alinhamento de quadros nesse caso.

## Linha de comando

```
ae sequence <projeto>                              lista os clipes
ae sequence <projeto> assemble | clear             monta ou desfaz
ae sequence <projeto> insert|move|trim|split|delete|cut ...
ae sequence <projeto> format [<largura> <altura> <taxa> | auto]
ae sequence <projeto> music [add <arquivo> <em ms> | delete <id> | ducking on|off]
ae sequence <projeto> interchange <fcpxml|edl|premiere> <arquivo>
ae sequence <projeto> export <saída.mp4> [opções da exportação]
```
