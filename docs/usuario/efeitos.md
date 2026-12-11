# Efeitos sonoros

A ferramenta **Efeitos** põe sons curtos no vídeo: whoosh, impacto, pop, click, glitch, riser, bass hit, transição, cinemático e ambiente. Eles entram na exportação junto com a voz, antes do ajuste final de volume e do limitador. Assim, o loudness da exportação já conta com os efeitos.

## Biblioteca

- A biblioteca padrão tem 40 sons, quatro de cada categoria. O próprio programa os gera na primeira vez que a ferramenta abre, e não há som de terceiros nem questão de licença.
- Todos os sons ficam no mesmo volume percebido (−18 LUFS), para que trocar um som por outro não mude o volume do efeito.
- Para ouvir um som, use o botão de play ao lado dele. Para pôr o som no vídeo, use o botão **+**: ele entra na posição do cursor do player.

### Importar um som seu

Use **Importar som**, escolha o arquivo (WAV, MP3, FLAC, OGG ou M4A, até 30 s) e preencha:

- **Nome** e **categoria**;
- **Licença**: obrigatória. Pode ser "CC0", "comprado em …" ou "gravação própria".

O programa guarda uma cópia com o volume ajustado ao da biblioteca em `%APPDATA%\ParecerEdit\effects`. O arquivo original não é alterado. Um arquivo em silêncio ou com mais de 30 s é recusado com o motivo.

## Sugestões automáticas

O botão **Sugerir efeitos** procura momentos para efeitos:

| Momento | Som |
|---|---|
| Mudança de cena | transição |
| Entrada de um bloco de legenda | whoosh, ou click quando o template anima a entrada |
| Palavra marcada como destaque | pop |
| Palavra marcada como impacto | bass hit |

Para marcar uma palavra, selecione-a na ferramenta **Texto** e use **Destaque** ou **Impacto**. Clique de novo no mesmo botão para tirar a marca.

O programa precisa da análise do vídeo (cenas e fala) antes de sugerir. As regras:

- **Intensidade:** baixa (até 2 efeitos por minuto), média (4) ou alta (8).
- Há um intervalo mínimo entre efeitos, e o mesmo som nunca toca duas vezes seguidas.
- Um efeito de cena não fica por cima da fala: ele é deslocado para a pausa mais próxima ou tem o volume reduzido.

### Modos

- **Sugestões** (padrão): os efeitos chegam como sugestões, em amarelo, para você aceitar ou recusar. Uma sugestão recusada não volta quando você sugere de novo.
- **Automático:** os efeitos já entram aceitos. Você pode desativar, trocar ou excluir cada um.
- **Manual:** nada é sugerido. O botão passa a tirar as sugestões pendentes, e você põe os efeitos pela biblioteca.

Sugerir de novo refaz os resultados automáticos: as sugestões pendentes e o que o modo Automático aceitou. Assim, mudar a intensidade muda de fato os efeitos. Ficam como estão os efeitos que você pôs, aceitou, manteve ou alterou. Para guardar um efeito que o modo Automático aceitou, use **Manter**.

## Cada efeito

Na lista da ferramenta, cada efeito mostra o tempo no vídeo editado, o som e a origem (cena, legenda, palavra ou manual). Clique no tempo para levar o player até lá. Em cada efeito você pode:

- aceitar ou recusar a sugestão;
- manter um efeito que o modo Automático aceitou, para que sugerir de novo não o troque;
- desativar e reativar o efeito;
- trocar o som;
- mudar o volume, de −40 a +6 dB em relação à biblioteca;
- ouvir o som;
- excluir o efeito.

Toda mudança pode ser desfeita com `Ctrl+Z`.

Um efeito preso a uma palavra acompanha os cortes: se a palavra for cortada, o efeito some junto e volta se você desfizer o corte.

## Na timeline e na prévia

- A faixa de baixo da timeline mostra cada efeito com a duração do som: verde quando aceito, amarelo quando sugerido e cinza quando desativado ou sem o som.
- O player toca os efeitos que a exportação vai tocar: os aceitos e ativos. Uma sugestão ainda não aceita só se ouve pelo botão de play dela.

## Exportação e lote

A exportação, o lote e a linha de comando levam os efeitos do projeto. Se um efeito ativo usa um som que não está mais na biblioteca, por exemplo um som importado em outro computador, a exportação não começa. O aviso traz o nome do som: troque o som ou exclua o efeito.
