# Novidades da versão 2.1

A versão 2.1 torna a timeline uma timeline de edição e junta vários vídeos numa sequência. Tudo continua no seu computador, e os arquivos originais continuam intocados.

## O que há de novo

- **Timeline no tempo editado** ([faixas.md](faixas.md), "Modo Editado e modo Fonte"):
  - a timeline abre no modo **Editado**: os cortes aceitos fecham e o vídeo vira uma fila de clipes encostados, como o vídeo final;
  - clique num clipe para escolhê-lo, `Delete` para apagá-lo (o resto encosta), arraste a borda para aparar e aperte `S` ou `Ctrl+B` para dividir;
  - o ímã (`N`) faz as bordas pararem nos clipes, no playhead e nas batidas da música;
  - o botão direito abre um menu com o que vale no ponto clicado;
  - o modo **Fonte** mostra o vídeo original inteiro, com os cortes sombreados.
- **Sequência de vários vídeos** ([sequencia.md](sequencia.md)):
  - **Montar sequência** põe os vídeos do projeto um depois do outro. Também dá para arrastar um vídeo da lista até a timeline;
  - divida, reordene, apare e apague clipes de vídeos diferentes, com ripple;
  - a prévia toca a sequência sem pausa nas emendas;
  - a exportação junta tudo num vídeo só, com o som da sequência inteira normalizado uma vez;
  - a música da sequência abaixa sob a fala de cada clipe;
  - a sequência também sai como projeto do Final Cut (FCPXML), do Premiere (XML) ou como EDL.

## Atualizar da 2.0

1. Rode o instalador da 2.1. Ele instala por cima da 2.0, na mesma pasta; não é preciso desinstalar a 2.0 antes.
2. Suas configurações, receitas, kits de marca e modelos continuam onde estavam, em `%APPDATA%\ParecerEdit` e `%LOCALAPPDATA%\ParecerEdit`.
3. Os projetos da 2.0 abrem direto na 2.1. O formato do arquivo é o mesmo, e todas as edições continuam lá, inclusive o desfazer.

Um projeto da 2.1 sem sequência ainda abre na 2.0. Um projeto **com sequência** não: a 2.0 abre o arquivo, mas mostra "Algo deu errado" e os painéis vazios. Ela não estraga a sequência, mas grava no arquivo o proxy e a análise do vídeo. Para levar o projeto de volta à 2.0, use antes **Desfazer a sequência** na 2.1, ou faça uma cópia do projeto.

## O que ainda falta

- A prévia da sequência mostra só a imagem e o som de cada vídeo. As legendas, a voz tratada, os efeitos, a cor e a música da sequência entram na exportação, mas não aparecem na prévia.
- A música e as sobreposições de cada vídeo ficam fora da exportação da sequência. A timeline da sequência ainda não mostra a faixa de música.
- Os dois recursos da 2.0 que esperam a sua autorização continuam fora: o enquadramento que segue o rosto (bloqueio B8) e a cor de legenda por pessoa (bloqueio B10).
