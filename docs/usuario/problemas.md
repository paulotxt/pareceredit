# Problemas comuns e onde ficam os dados

## O programa fechou de repente

Reabra o projeto. Ele volta com todas as edições concluídas até o momento da queda, porque cada comando é gravado no disco antes de aparecer como feito. As tarefas que estavam rodando (prévia, análise, transcrição, exportação) recomeçam quando necessárias, e o que já estava pronto é reaproveitado do cache.

O programa também guarda cópias de segurança do projeto ao abrir. Se o arquivo do projeto estiver danificado, ele avisa em vez de abrir algo errado.

## Um vídeo foi movido ou renomeado

O vídeo aparece com o aviso **Arquivo original não encontrado**. Selecione-o e, no painel **Informações**, use:

- **Localizar o arquivo…** para apontar o vídeo onde ele está agora;
- **Procurar numa pasta…** para procurar ali, e nas subpastas, todos os vídeos ausentes do projeto de uma vez.

O programa confere o conteúdo do arquivo, e não só o nome. Por isso ele reencontra um vídeo renomeado e recusa um arquivo diferente com o mesmo nome. Os cortes, a transcrição, as legendas e o cache continuam valendo.

## Uma tarefa falhou

A mensagem diz o motivo. Para mandar o caso a quem dá suporte, use **Exportar diagnóstico** em **Configurações**. O arquivo traz o registro do programa e a descrição da máquina, sem os seus vídeos.

## Onde ficam os dados

| O quê | Onde |
|---|---|
| Projetos | onde você salvou (`.autoedit`) |
| Receitas, templates, fontes, sons importados e kits de marca | `%APPDATA%\ParecerEdit` |
| Cache (prévias, análises, voz tratada), biblioteca padrão de efeitos, modelos e registros | `%LOCALAPPDATA%\ParecerEdit` |

O cache pode ser apagado: o que faltar é refeito. Os vídeos originais nunca são alterados, movidos nem apagados pelo programa.

## OneDrive

Não coloque o cache numa pasta sincronizada. Um vídeo que só existe na nuvem precisa ser baixado antes da importação.
