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

## Prévia

O player toca a sequência sem pausa nas emendas, mesmo entre vídeos de taxas de quadros diferentes.

A prévia da sequência mostra cada clipe como a exportação vai sair:

- as legendas do vídeo do clipe, desenhadas pelo mesmo motor da exportação, no formato da sequência;
- o enquadramento, o zoom de ênfase e a cor do vídeo, com o clipe encaixado no formato da sequência como na exportação, com as barras;
- a voz tratada e os efeitos sonoros do clipe;
- a música da sequência, com o ducking da exportação.

Na emenda, as camadas trocam junto com a imagem do vídeo que entra.

Os controles **Antes/Depois** da voz, **área segura** das legendas e **Mostrar o quadro inteiro** valem também no modo sequência.

Ficam fora da prévia, como ficam fora da exportação da sequência: a música e as sobreposições de cada vídeo.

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

A música e as sobreposições de **cada vídeo** não entram na exportação da sequência. O painel de faixas avisa isso no modo sequência.

A timeline da sequência ainda não mostra a faixa de música; o início de cada trecho é um campo numérico.

## Exportar

Com a sequência na tela, **Exportar** (ou `Ctrl+E`) abre **Exportar sequência**. Em **O que exportar**:

- **Vídeo editado (MP4):** cada clipe sai pelo caminho de exportação do seu vídeo, com cortes, legendas, voz tratada, efeitos, enquadramento e cor. Depois, os segmentos são emendados sem uma segunda codificação da imagem. O som da sequência inteira é normalizado uma vez, no volume final do vídeo do primeiro clipe (ou −16 LUFS). A abertura e o encerramento do kit de marca do vídeo do primeiro clipe entram uma vez cada.
- **FCPXML, EDL ou XML do Premiere:** só os cortes de cada clipe, na ordem da sequência, apontando para os vídeos originais. Vinhetas, música, legendas, áudio tratado e efeitos ficam de fora. Cada clipe tem os mesmos quadros do vídeo exportado. No EDL, cada evento traz também o caminho do arquivo, para separar dois vídeos de mesmo nome.

A exportação nunca grava por cima de um arquivo que ela lê: os vídeos do projeto, a música da sequência, as vinhetas e o som de um gravador externo.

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
