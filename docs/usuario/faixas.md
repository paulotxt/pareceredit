# Música, sobreposições e timeline multipista

A ferramenta **Faixas** põe música de fundo e sobreposições de vídeo (B-roll e logo) no vídeo editado. Esses itens ficam presos à **timeline editada**: quando os cortes mudam, eles continuam no mesmo ponto do vídeo final. As legendas e os efeitos presos a uma palavra, ao contrário, acompanham a fala.

Os arquivos de música e de sobreposição não são copiados nem alterados. O projeto guarda o caminho e uma impressão digital de cada um. Se um arquivo sumir ou mudar, o item aparece como ausente, com o caminho esperado, e a exportação para com o nome dele. Nenhuma música vira silêncio e nenhum B-roll vira tela preta sem aviso.

## Música

- Use **Adicionar música** e escolha o arquivo (MP3, WAV, FLAC, OGG, M4A, AAC, AIFF, Opus ou WMA). A música entra no ponto do cursor do player e vai até o fim do arquivo, ou até a música seguinte.
- Dois trechos de música não se sobrepõem. Para tocar outra música, ponha-a depois da primeira.
- Ajustes de cada trecho:
  - **Volume**, de −40 a +6 dB em relação ao arquivo;
  - **Entrada** e **Saída**: os fades, até 10 s cada;
  - **Abaixar sob a fala**: liga ou desliga o ducking só para esse trecho.
- Toda borda de trecho ganha um fade mínimo de 10 ms, mesmo com o fade em zero, para não estalar.
- A música entra na exportação junto com a voz, antes do ajuste final de volume e do limitador. Assim, o loudness da exportação já conta com ela.

### Batida

Ao adicionar uma música, o programa procura a batida nos primeiros 2 minutos do arquivo, o que leva cerca de meio segundo. Se a música tem batida firme:

- o andamento aparece ao lado do nome (por exemplo, "120 BPM");
- as batidas aparecem como marcas na faixa de música da timeline;
- ao arrastar uma sobreposição ou um efeito, o começo (ou o fim) do trecho para na batida mais próxima. Segure `Alt` para arrastar livre.

Uma música sem batida firme, ou com menos de 10 s, não ganha marcas, e nada muda no resto. A detecção pode errar: se as marcas não acompanham a música, segure `Alt` ao arrastar.

## Ducking

O ducking abaixa a música enquanto alguém fala. Ele é calculado pela análise de voz do vídeo, que precisa ter terminado. Enquanto ela roda, o painel avisa, e a exportação espera por ela.

- **Profundidade:** quanto a música abaixa, de 6 a 30 dB (padrão 15 dB).
- **Ataque** e **Soltura:** quanto tempo a música leva para descer antes da fala e para voltar depois dela (padrões 250 ms e 500 ms).
- As transições são suaves e não fazem clique.

O ducking aparece como um envelope na parte de cima da faixa de música. Para ajustar um trecho de fala só:

- arraste o envelope para cima ou para baixo: a profundidade daquele trecho muda;
- escolha o trecho e aperte `Delete`: a música não abaixa ali.

Os trechos ajustados aparecem no painel. **Voltar ao padrão** desfaz o ajuste de um deles. Se você mudar os cortes, os ajustes ficam presos à fala que ajustaram.

## Sobreposições (B-roll e logo)

- Use **Adicionar sobreposição** e escolha um vídeo ou uma imagem (PNG, JPG, WebP, BMP ou TIFF).
  - Um vídeo cobre a imagem inteira.
  - Uma imagem vira um logo no canto de cima, à direita.
- A sobreposição entra no ponto do cursor. Um vídeo dura o que o arquivo dura; uma imagem dura 5 s, e você pode esticá-la quanto quiser.
- Ajustes: **Centro X** e **Centro Y**, **Largura** (em fração da imagem), **Opacidade** e **Camada** (0 a 3; a camada mais alta fica por cima).
- O som de um B-roll não entra na exportação. A sobreposição fica entre a imagem do vídeo e as legendas, que continuam legíveis por cima dela.
- No player, a prévia mostra as sobreposições no lugar exato. Um arquivo que a prévia não consegue abrir aparece como uma caixa tracejada com o nome dele.

## Timeline multipista

A timeline mostra, de cima para baixo:

1. o vídeo, com as miniaturas, a forma de onda e os cortes;
2. as sobreposições, uma linha por camada;
3. a música, com o envelope do ducking e as batidas;
4. os efeitos sonoros;
5. os blocos de legenda.

A timeline segue o tempo do vídeo original, como o player. Os itens presos à timeline editada aparecem no ponto do original que o vídeo final mostra ali. Um item que passa por cima de um corte aparece por cima do trecho cortado, que fica sombreado.

Em todas as faixas:

- **clique** num item para escolhê-lo;
- **arraste** o item para movê-lo;
- **arraste a borda** para aparar;
- aperte **`Delete`** para excluir o item escolhido.

Cada gesto vira uma única alteração, que `Ctrl+Z` desfaz.

Particularidades:

- **Vídeo:**
  - arraste a borda do começo ou do fim da mídia para cortar até ali;
  - arraste a borda de um corte para ajustá-lo;
  - `Shift` + arrastar marca um trecho, e `Delete` o corta.
- **Música e sobreposições:** aparar o começo pula o início do arquivo. Um trecho nunca passa do fim do arquivo, exceto as imagens.
- **Efeitos:** mover muda o ponto do efeito. Aparar encurta o som.
- **Legendas:**
  - arrastar a borda entre dois blocos passa palavras de um bloco para o outro;
  - `Delete` esconde o bloco escolhido: ele some da prévia e da exportação, e `Ctrl+Z` o traz de volta.
- `Esc` desfaz a escolha.

## OneDrive

Se a música ou a sobreposição está numa pasta do OneDrive, o painel avisa. Mantenha o arquivo disponível neste computador. Um arquivo que só existe na nuvem é recusado ao adicionar, para que nada seja baixado sem você saber.
