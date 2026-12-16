# Novidades da versão 2.0

A versão 2.0 soma ao que a 1.0 fazia (cortes, transcrição, legendas, voz, receitas e lote) o acabamento de um vídeo pronto para publicar. Tudo continua no seu computador, e o arquivo original continua intocado.

## O que há de novo

- **Efeitos sonoros** ([efeitos.md](efeitos.md)): uma biblioteca de 40 sons, todos no mesmo volume percebido, com sugestões automáticas para aceitar ou recusar, prévia e a importação dos seus próprios sons.
- **Música, sobreposições e timeline multipista** ([faixas.md](faixas.md)):
  - música com ducking automático, que baixa o volume quando há fala;
  - marcas na batida da música, onde as sobreposições e os efeitos param ao arrastar;
  - B-roll e logo por cima do vídeo;
  - uma timeline com várias faixas.
- **Imagem** ([imagem.md](imagem.md)):
  - formatos 9:16, 1:1 e 4:5;
  - enquadramento fixo;
  - zoom de ênfase nas palavras;
  - cor (exposição, contraste, saturação e LUTs `.cube`), igual na prévia e na exportação.
- **Kit de marca** ([marca.md](marca.md)): cores, logo, abertura, encerramento, template de legenda e glossário de cada cliente, aplicados a um vídeo num passo só.
- **Legendas** ([legendas.md](legendas.md)):
  - três templates novos: Documentário, Kinetic e Dinâmico;
  - a exportação só das legendas, com fundo transparente (ProRes 4444), para usar em outro editor.
- **Outros editores** ([exportacao.md](exportacao.md)): os cortes como projeto do Final Cut (FCPXML), do Premiere (XML) ou como EDL.
- **Gravador externo** ([audio.md](audio.md)): o som de um gravador separado é alinhado ao vídeo sozinho e entra no lugar do som da câmera.
- **Atalhos de teclado** ([atalhos.md](atalhos.md)): a lista completa abre no próprio programa, pela paleta de comandos (`Ctrl+K`).

## O que ainda depende de você

Dois recursos previstos para a 2.0 esperam uma autorização que só você pode dar. Até lá, eles não aparecem no programa:

- **Enquadramento que segue o rosto:** está pronto no código e espera o download do modelo de detecção de rosto (bloqueio B8). Sem ele, o enquadramento é fixo.
- **Uma cor de legenda por pessoa que fala (diarização):** não foi feito, porque os modelos não vêm das fontes já aprovadas. Ele espera a autorização de uma fonte para esses modelos (bloqueio B10).

## Atualizar da 1.0

1. Rode o instalador da 2.0. Ele instala por cima da 1.0, na mesma pasta, e não é preciso desinstalar a 1.0 antes.
2. Suas configurações, receitas e modelos continuam onde estavam, em `%APPDATA%\ParecerEdit` e `%LOCALAPPDATA%\ParecerEdit`.
3. Os projetos da 1.0 abrem direto na 2.0. O formato do arquivo é o mesmo, e todas as edições continuam lá, inclusive o desfazer.

Voltar um projeto da 2.0 para a 1.0 não é recomendado. A 1.0 não sabe usar o que só a 2.0 faz. Um projeto com kit de marca, som de gravador externo ou palavras marcadas como ênfase, a 1.0 nem abre: mostra uma mensagem de erro. Nesse caso o arquivo não se estraga, e a 2.0 continua abrindo o projeto normalmente. Se você ainda vai voltar à 1.0, faça uma cópia do projeto antes de abri-lo na 2.0.
