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

## Alternativas consideradas

- **Dependência `deep_filter` com a feature `tract` (tract 0.19):** funciona e foi a prova inicial, mas traz a RUSTSEC-2026-0217 e uma segunda linha do tract, congelada desde 2023. Exigiria uma exceção de vulnerabilidade no `cargo deny`.
- **ONNX Runtime (`ort`):** exigiria a DLL do ONNX Runtime, de fonte fora da §15 (como no ADR 0011).
- **Compensar o nível da fala depois da redução de ruído:** rejeitada (item 10).

## Consequências

- O binário cresce cerca de 8,6 MB com os pesos do modelo.
- A redução de ruído custa cerca de 0,1 s por segundo de áudio no perfil de desenvolvimento, numa thread.
- O S5-A2 não fecha na metade da fala por 0,03 LU; tratamento na seção de critérios do relatório da sprint.
