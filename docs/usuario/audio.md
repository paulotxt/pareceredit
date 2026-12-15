# Áudio

A ferramenta **Áudio** trata a voz. Os passos, nesta ordem:

1. passa-altas em 80 Hz, para tirar ronco e vento;
2. redução de ruído;
3. equalização;
4. compressão leve;
5. ajuste do volume ao alvo de loudness, com limitador.

## Perfis

| Perfil | Alvo |
|---|---|
| Voz natural | −16 LUFS |
| Podcast | −16 LUFS |
| Entrevista | −16 LUFS |
| Institucional | −16 LUFS |
| Cinematográfico | −18 LUFS |

Para redes sociais, escolha o alvo de −14 LUFS.

- **Redução de ruído:** de 0 (desligada) a 40 dB. O padrão, 20 dB, deixa um pouco do ambiente para a voz soar natural.
- **Antes e depois:** alterna entre o som original e o tratado durante a reprodução, sem parar o vídeo. O medidor mostra o loudness no ponto do player.

Na exportação, o loudness é medido de novo. Se não ficar a até 0,5 LU do alvo, com picos de até −1 dBTP, a exportação avisa em vez de entregar um arquivo fora do padrão.

## Gravador externo

Se a voz foi gravada à parte (gravador, lapela, celular), em **Áudio → Gravador externo** clique em **Sincronizar áudio externo…** e escolha o arquivo (WAV, MP3, FLAC, M4A ou mesmo outro vídeo).

O programa compara o som do arquivo com o da câmera e acha o deslocamento entre os dois, com erro de no máximo um quadro. Depois disso, o som externo entra no lugar do som da câmera, na prévia e na exportação, e passa pelo tratamento da voz, se ele estiver ligado.

- O painel mostra o deslocamento e a confiança da sincronização.
- Se os dois sons não tiverem nada em comum (outro arquivo, só ruído), a sincronização falha e avisa, em vez de pôr o som no lugar errado.
- **Voltar ao som da câmera** desfaz a troca, e `Ctrl+Z` também.
- O arquivo externo só é lido. Se ele sair do lugar, o painel avisa e a exportação para até você devolvê-lo ou voltar ao som da câmera.
