# ADR 0015 — Decisões da Sprint 5 (áudio essencial, receitas e lote)

- **Status:** em elaboração (fecha com a sprint)
- **Data:** 2026-12-10
- **Sprint:** 5

## Contexto

A Sprint 5 traz a cadeia de áudio da voz (§9.5), com redução de ruído pelo DeepFilterNet, presets, receitas, lote e presets de exportação. O usuário autorizou em 2026-12-10 o download do modelo DeepFilterNet3 do repositório oficial `Rikorose/DeepFilterNet` (fonte da §15), o que fechou o bloqueio B4.

## Decisão

### Redução de ruído

1. **Modelo DeepFilterNet3, embutido no binário.** Os quatro arquivos de `models/DeepFilterNet3_onnx.tar.gz` do commit `978576aa8400552a4ce9730838c635aa30db5e61` (tag v0.5.6) ficam em `crates/ae-audio/models/deepfilternet3/`, versionados como o Silero (ADR 0011): `enc.onnx`, `erb_dec.onnx`, `df_dec.onnx` e `config.ini`, 8,6 MB ao todo. SHA-256 do arquivo de origem: `c94d91f70911001c946e0fabb4aa9adc37045f45a03b56008cb0c8244cb63616`; os dos arquivos extraídos estão em `SHA256SUMS`. Licença: MIT ou Apache-2.0, que o README do repositório declara para todo o conteúdo dele. Extraídos, os arquivos dispensam `flate2`, `tar` e `rust-ini`; um teste confere que as constantes do código são as do `config.ini`.
2. **Inferência portada para o tract 0.23.** O `deep_filter` 0.5.6 fixa o tract 0.19, que tem a vulnerabilidade RUSTSEC-2026-0217 (leitura fora dos limites no leitor de tensores NNEF; corrigida a partir da 0.21.16). O `ae-analysis` já usa o tract 0.23.11, corrigido. `crates/ae-audio/src/denoise.rs` porta `libDF/src/tract.rs` para o tract 0.23, para um canal e sem o pós-filtro; o `deep_filter` continua como dependência git com commit fixo, sem features, só pela parte de processamento de sinal (STFT, atributos ERB, máscaras). Resultado: uma versão de cada crate do tract, `cargo deny` limpo com `allow-git` restrito a `https://github.com/Rikorose/DeepFilterNet`.
3. **Conferência do porte contra o original:** mesma entrada (`fala-ruido-snr10.mp4`, 48 kHz mono, com passa-altas de 80 Hz), limite de 20 dB e limiares padrão. Diferença máxima entre as amostras: 1,2 × 10⁻⁷ (tolerância fixada antes: 10⁻⁴). Velocidade no perfil de desenvolvimento: 9,4 vezes o tempo real (44 s em 4,7 s, uma thread, i5-12400F); no perfil release, o original fez 14,5 vezes.
4. **Sem o atalho de silêncio do original.** Para um bloco de silêncio digital, o `libDF` devolve zeros sem avançar a STFT nem os buffers. O que vinha logo antes do silêncio saía depois dele, e o fim de um arquivo, completado com zeros, se perdia. Aqui todo bloco passa pelo modelo (os atributos usam log com piso, sem NaN). Teste: `silence_in_the_middle_keeps_the_timing`.
5. **Limite de atenuação de 0 dB devolve a entrada com o mesmo atraso** dos outros limites (o original a devolvia sem atraso), sintetizando o espectro sem processar.
6. **Limiares de SNR local padrão do modelo** (−10, 30 e 20 dB). Numa varredura de limiares com limite de 25 dB, nenhum conjunto reduziu a perda de nível da fala (abaixo).

### Medição do S5-A2

7. **Regra, fixada antes de escolher parâmetros:**
   - **onde:** logo depois do passa-altas de 80 Hz e do DeepFilterNet, antes de EQ, compressor e normalização (que mudam o nível de propósito);
   - **fixture:** `fala-ruido-snr10.mp4`, com o gabarito de palavras do `manifest.json`;
   - **piso de ruído:** RMS dos trechos sem fala, entre as palavras, com 150 ms de margem de cada lado, pausas de pelo menos 400 ms;
   - **loudness da fala:** loudness K-weighted (BS.1770, sem gating) só dos trechos das palavras;
   - **referência:** a entrada do estágio (o sinal só com o passa-altas). A fonte limpa daria uma perda maior, porque a referência com ruído também carrega o ruído que o modelo tira;
   - **intensidade:** a padrão do produto.
8. **Medições do DeepFilterNet3 com essa regra:**

   | Limite de atenuação | Piso de ruído | Loudness da fala |
   |---|---|---|
   | 15 dB | −14,9 dB | −0,99 LU |
   | 20 dB | −19,8 dB | −1,03 LU |
   | 25 dB | −24,4 dB | −1,05 LU |
   | 30 dB | −28,5 dB | −1,06 LU |
   | sem limite | −34,5 dB | −1,06 LU |

   Nenhum limite cumpre as duas metades do critério (piso ≥ 15 dB e fala ≤ 1 dB).
9. **Causa:** o modelo abaixa a fala de forma uniforme, mesmo sem ruído. Na fixture limpa (`fala-base.mp4`), a saída perde de 1,0 a 1,7 dB em todas as bandas de 80 Hz a 8 kHz; por quadro de fala, a mediana é −0,98 dB e o percentil 25 é −1,35 dB. A máscara de ganhos ERB do modelo não chega a 1 nessa voz sintética, e os limiares de SNR local não mudam isso. É uma característica do modelo, não do porte (o original dá os mesmos números).
10. **Sem compensação de ganho no estágio.** Um ganho de reposição medido logo depois da redução de ruído faria a metade da fala passar sempre, até com fala destruída. A normalização em duas passagens da cadeia já devolve o nível ao alvo do preset (S5-A1).

### Cadeia da voz

11. **Passa-altas e DeepFilterNet na linha do tempo da fonte, com cache; o resto depois dos cortes.** A §4 põe a cadeia da voz depois dos cortes. EQ, compressor, normalização e limitador seguem essa ordem: entram no grafo da exportação depois do `concat` dos trechos. O passa-altas (80 Hz, 2 polos, do FFmpeg) e o DeepFilterNet rodam uma vez por fonte, sobre o áudio inteiro, e o resultado fica em `%LOCALAPPDATA%\ParecerEdit\cache\voice\` como WAV mono de 48 kHz em float de 32 bits. A chave é o hash da fonte, a faixa, o filtro, o limite, o modelo e a versão do preparo. Um corte novo não roda o modelo de novo, e a prévia vai usar o mesmo arquivo. Diferença para a §4: perto de uma junção, o modelo ouviu também o trecho cortado (o contexto dele é de dezenas de ms), e o fade de 10 ms da junção cobre isso.
12. **Voz mono, copiada para os dois canais com `pan=stereo|c0=c0|c1=c0`.** É explícito, para que a medição e a exportação vejam o mesmo som. Um som mono medido como mono fica 3 LU abaixo do mesmo som em dois canais (medido: −23,4 contra −20,4 LUFS na fixture com ruído).
13. **O limiar do compressor acompanha a voz:** fica alguns dB acima do loudness integrado da voz preparada, conforme o preset. Uma gravação baixa e uma alta são comprimidas do mesmo jeito.
14. **Normalização em duas passagens, com até três correções.** O grafo só de áudio (os mesmos cortes, fades, ganhos de respiração, EQ e compressor, sem a imagem) é medido com `ebur128`; o ganho linear vai ao alvo. Depois, o mesmo grafo com o ganho e o limitador é medido de novo, e o ganho é corrigido enquanto faltar mais de 0,1 LU (até três vezes): o limitador tira loudness de um som com muitos picos. Sem nada mensurável (silêncio), não há ganho nem conferência de loudness. O ganho fica entre −30 e +30 dB.
15. **Limitador de true peak:** `alimiter` sobre o som em 192 kHz (quatro vezes), teto de −1,5 dBFS, `level=false` (sem o nivelamento automático, que é ligado por padrão e desfaria a normalização) e `latency=true` (sem o atraso do look-ahead). A margem de 0,5 dB para o critério cobre o codificador AAC. Medido depois do AAC, nas três fixtures de fala com o preset Podcast: −16,0 LUFS e −1,5 dBTP.
16. **Presets, todos leves** (EQ de no máximo 2 dB por banda; compressor de 1,5:1 a 3:1, só nas sílabas mais fortes):

    | Preset | EQ | Compressor | Alvo |
    |---|---|---|---|
    | Voz natural (padrão) | −1 dB em 250 Hz, +1 dB em 4 kHz | 1,5:1, 6 dB acima da voz | −16 LUFS |
    | Podcast | −2 dB em 300 Hz, +2 dB em 3,5 kHz, +1 dB acima de 10 kHz | 3:1, 2 dB acima | −16 LUFS |
    | Entrevista | −1,5 dB em 300 Hz, +2 dB em 3 kHz | 2:1, 4 dB acima | −16 LUFS |
    | Institucional | −1 dB em 250 Hz, +1,5 dB em 3 kHz, +1 dB acima de 10 kHz | 2:1, 4 dB acima | −16 LUFS |
    | Cinematográfico | +2 dB abaixo de 120 Hz, −1 dB em 400 Hz, +1 dB em 5 kHz | 1,5:1, 8 dB acima | −18 LUFS |

    O alvo de redes sociais (−14 LUFS, §9.5) substitui o do preset: é um campo da cadeia, que os presets de exportação e as receitas preenchem. O Cinematográfico mira −18 LUFS para guardar mais dinâmica, ainda dentro do que as plataformas normalizam.
17. **Redução de ruído padrão: limite de 20 dB.** O original não tem limite (remove tudo o que consegue). Com 20 dB fica um pouco do ambiente, e a voz não soa recortada dele. É o "leve por padrão" da §9.5 aplicado ao ruído. A perda de nível da fala é a mesma em qualquer limite (item 8), então o limite não muda a metade da fala do S5-A2.
18. **A cadeia é uma operação `AudioChain` manual e fixada**, uma por mídia, gravada e desfeita como comando (`audio.chain`, `audio.off`). O reprocessamento não a substitui.
19. **Alinhamento conferido por teste:** uma fonte cujo áudio começa 0,2 s depois da imagem é exportada com e sem a cadeia. A correlação cruzada dá até 2 amostras (42 µs), o atraso de grupo dos filtros de fase mínima. O look-ahead do limitador sem compensação daria 48 amostras; o início atrasado do áudio, 9600. A voz preparada com e sem o DeepFilterNet tem o mesmo comprimento e atraso 0.
20. **Tamanho do cache:** 11,5 MB por minuto de voz (float de 32 bits); 1,4 GB para 2 horas. A Sprint 6 revê isso com o perfil de memória e disco.

### Presets de exportação

21. **Tamanho pelo lado menor:** 1080p, 4K e Teste rápido limitam o lado menor (1080, 2160, 540 pixels), para fontes horizontais e verticais, sem nunca ampliar. Original mantém o tamanho da fonte, já em pé. Teste rápido usa qualidade constante 28 (os outros, 20).
22. **Vertical 1080×1920 com o centro da imagem:** a imagem é escalada até cobrir o quadro e o meio é mantido (`force_original_aspect_ratio=increase` e `crop`). Uma fonte menor é ampliada, porque as plataformas pedem esse tamanho exato. O enquadramento que segue o rosto é o reenquadramento da v2 e vai substituir o centro fixo.
23. **FPS escolhido** substitui o da fonte (até 120 quadros por segundo); fora da faixa, a exportação recusa com uma mensagem. **Bitrate** é uma alternativa à qualidade constante: média escolhida, picos até 1,5 vez a média e buffer de 2 vezes a média, em todos os codificadores. A pasta de destino é de quem chama, a CLI ou o app.
24. **O alvo de −14 LUFS não pertence ao preset de exportação:** fica na cadeia da voz (item 16). Assim, um vídeo vertical que não é para redes sociais não muda de volume, e uma receita junta os dois.

## Alternativas consideradas

- **Dependência `deep_filter` com a feature `tract` (tract 0.19):** funciona e foi a prova inicial, mas traz a RUSTSEC-2026-0217 e uma segunda linha do tract, congelada desde 2023. Exigiria uma exceção de vulnerabilidade no `cargo deny`.
- **ONNX Runtime (`ort`):** exigiria a DLL do ONNX Runtime, de fonte fora da §15 (como no ADR 0011).
- **Compensar o nível da fala depois da redução de ruído:** rejeitada (item 10).
- **Cadeia inteira antes dos cortes, na linha do tempo da fonte:** mais simples de cachear, mas o compressor e a normalização veriam o áudio cortado fora. A normalização mediria o que não vai para a exportação.
- **`loudnorm` do FFmpeg:** no modo dinâmico, muda o ganho ao longo do tempo, e a §9.5 pede normalização linear. No modo linear, cai para o dinâmico quando o pico não cabe. A medição com `ebur128` mais o ganho fixo deixa a regra explícita.
- **Medir em mono:** daria 3 LU de erro (item 12).

## Consequências

- O binário cresce cerca de 8,6 MB com os pesos do modelo.
- A redução de ruído custa cerca de 0,1 s por segundo de áudio no perfil de desenvolvimento, numa thread.
- O S5-A2 não fecha na metade da fala por 0,03 LU; tratamento na seção de critérios do relatório da sprint.
- Cada exportação com a cadeia faz de duas a cinco passagens só de áudio antes de codificar: segundos para minutos de áudio.
