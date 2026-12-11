# Configurações

## Modelos de transcrição

Baixe, importe, escolha e remova os modelos. O que está em uso aparece marcado. Veja [Transcrição](transcricao.md).

## Pastas

Mostra onde ficam as configurações, o cache, os modelos e os registros, com um botão para abrir cada pasta no Explorador.

## Cache

Mostra quanto espaço o cache ocupa.

- **Limite:** de 5 a 200 GB. O padrão é 20 GB. Quando o ParecerEdit abre, os arquivos usados há mais tempo saem até o cache caber no limite.
- **Limpar cache:** apaga tudo, depois de uma confirmação. Feche o projeto antes, porque o player e as tarefas usam esses arquivos. O que for preciso é refeito quando o projeto for aberto de novo.

## FFmpeg

Mostra qual FFmpeg está em uso e a versão dele:

1. o da pasta que você escolheu;
2. o instalado com o ParecerEdit;
3. o do sistema (`PATH`).

**Usar meu FFmpeg…:** escolha uma pasta com `ffmpeg.exe` e `ffprobe.exe`. A pasta é conferida na hora e vale na próxima vez que o programa abrir. Se ela deixar de funcionar, o programa volta para o FFmpeg instalado com ele e avisa aqui.

## Codificação de vídeo

Lista os encoders H.264 que funcionam no seu computador, da placa de vídeo ou do processador. **Automático** usa o melhor que funcionar. Escolher um encoder faz a exportação tentá-lo primeiro.

## Diagnóstico

**Exportar diagnóstico** gera um arquivo de texto com a versão do programa, dados do sistema e o final dos registros, para enviar a quem dá suporte. Revise o arquivo antes de enviar: ele contém os nomes dos arquivos importados.
