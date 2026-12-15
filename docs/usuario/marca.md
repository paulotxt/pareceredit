# Kit de marca

Um kit guarda a identidade de um cliente para aplicar em qualquer vídeo com um clique: cores, template de legenda, fonte, logo, vinhetas de abertura e encerramento e glossário.

## Criar um kit

1. Selecione um vídeo e abra a ferramenta **Marca**.
2. Escreva o nome do cliente em **Nome do novo kit** e clique em **Criar kit**.
3. Ajuste:
   - as **cores** da marca (principal, secundária, texto e destaque);
   - o **template de legenda** que serve de base, a **fonte** e as cores da letra, do contorno e da palavra falada;
   - o **logo** (PNG, JPG ou WEBP), a **abertura** e o **encerramento** (vídeos), com o botão ao lado de cada um;
   - a posição, a largura e a opacidade do logo, em porcentagem da saída;
   - o **glossário**: um termo por linha, com nomes, marcas e siglas que a transcrição deve escrever certo.
4. Clique em **Salvar kit**.

O logo e as vinhetas são copiados para o kit: o arquivo que você escolheu só é lido, e o kit continua funcionando se ele mudar de lugar.

## Aplicar a um vídeo

Escolha o kit e clique em **Aplicar ao vídeo**. Num passo só, que `Ctrl+Z` desfaz:

- as legendas passam a usar o template do kit;
- o logo entra sobre o vídeo inteiro, na camada de cima;
- a exportação passa a ter a abertura e o encerramento;
- a transcrição usa o glossário do kit, depois do glossário do projeto.

Aplicar outro kit troca o anterior. **Tirar o kit do vídeo** remove o logo e as vinhetas; o template de legenda continua o mesmo.

## Se o kit sumir

Se o kit for apagado ou um arquivo dele sumir, o painel avisa e a exportação para antes de começar, com o nome do que falta. Aplique um kit de novo ou tire o kit do vídeo.

Os kits ficam em `%APPDATA%\ParecerEdit\brands`, uma pasta por kit.
