# Exportação

Clique em **Exportar** ou aperte `Ctrl+E`.

| Preset | O que faz |
|---|---|
| Original | Mantém a resolução da fonte. |
| 1080p | Limita o lado menor a 1080 pixels, sem nunca ampliar. |
| 4K | Limita o lado menor a 2160 pixels. |
| Vertical 1080×1920 | Enquadra o centro da imagem num quadro vertical. |
| Teste rápido | 540 pixels no lado menor, para conferir a edição depressa. |

Também dá para escolher:

- **FPS**, até 120;
- **qualidade constante** ou **bitrate** (um ou outro);
- a **pasta de destino**.

A escolha fica lembrada para a próxima exportação.

- A exportação nunca grava por cima do vídeo original. Se o destino for o próprio original, ela recusa.
- Com placa de vídeo compatível (NVIDIA, AMD ou Intel), o vídeo é codificado por ela. Sem placa, pelo processador.
- Cada exportação é conferida no fim: duração, faixas e loudness.

## Cor

- As legendas, as imagens e os vídeos por cima saem com a cor que a prévia mostra, sobre qualquer fonte: BT.709, BT.601, faixa completa ou sem marca de cor.
- O vídeo exportado leva a descrição de cor da fonte, para que o player e as redes sociais o leiam como ela.
- Uma fonte sem marca de cor é lida como os players a leem: pela altura, BT.601 abaixo de 720 linhas e BT.709 a partir delas. Quando a exportação muda essa altura (o **Teste rápido** de um vídeo HD, por exemplo), ela é marcada com a cor dos seus pixels, e assim continua sendo lida igual.

## Outros formatos

No diálogo de exportação, **O que exportar** oferece, além do vídeo editado:

| Opção | O que gera |
|---|---|
| Só as legendas, com transparência | Um `.mov` ProRes 4444 com fundo transparente, no tamanho e nos quadros por segundo escolhidos, para pôr sobre o vídeo em outro editor. Sobreposto à exportação sem legendas, ele reproduz a exportação com legendas. |
| Projeto para Final Cut Pro ou DaVinci Resolve | Um arquivo FCPXML. |
| Lista de cortes | Uma EDL (CMX 3600), que quase todo editor lê. |
| Projeto para Premiere Pro | Um XML do Premiere. |

Os três últimos levam só os cortes e apontam para o vídeo original, que continua sendo só lido: legendas, voz tratada, efeitos e faixas ficam de fora. São gravados na hora, e um aviso mostra onde.

## Vinhetas

Com um [kit de marca](marca.md) aplicado, a exportação põe a abertura antes do vídeo e o encerramento depois. A conferência do loudness mede só o trecho do vídeo, sem as vinhetas.
