# Problemas comuns e onde ficam os dados

## O programa fechou de repente

Reabra o projeto. Ele volta com todas as edições concluídas até o momento da queda, porque cada comando é gravado no disco antes de aparecer como feito. As tarefas que estavam rodando (prévia, análise, transcrição, exportação) recomeçam quando necessárias, e o que já estava pronto é reaproveitado do cache.

O programa também guarda cópias de segurança do projeto ao abrir. Se o arquivo do projeto estiver danificado, ele avisa em vez de abrir algo errado.

## Uma tarefa falhou

A mensagem diz o motivo. Para mandar o caso a quem dá suporte, use **Exportar diagnóstico** em **Configurações**. O arquivo traz o registro do programa e a descrição da máquina, sem os seus vídeos.

## Onde ficam os dados

| O quê | Onde |
|---|---|
| Projetos | onde você salvou (`.autoedit`) |
| Receitas, templates, fontes importadas | `%APPDATA%\ParecerEdit` |
| Cache (prévias, análises, voz tratada), modelos e registros | `%LOCALAPPDATA%\ParecerEdit` |

O cache pode ser apagado: o que faltar é refeito. Os vídeos originais nunca são alterados, movidos nem apagados pelo programa.

## OneDrive

Não coloque o cache numa pasta sincronizada. Um vídeo que só existe na nuvem precisa ser baixado antes da importação.
