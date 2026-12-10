# ADR 0011 — VAD Silero rodando com tract

- **Status:** aceito
- **Data:** 2026-12-09
- **Sprint:** 2

## Contexto

A especificação (§8) pede o Silero VAD com parâmetros próprios para os cortes, e proíbe reaproveitar o VAD interno do whisper.cpp, que junta pausas menores que 0,2 s. O projeto não tinha runtime ONNX. O usuário autorizou o download do modelo em 2026-12-09.

## Resultado medido

Máquina: i7-1165G7. Modelo `silero_vad_16k_op15.onnx` (Silero VAD v5, exportação para 16 kHz e opset 15), 1,2 MB, licença MIT, baixado de `github.com/snakers4/silero-vad` (`src/silero_vad/data/`). SHA-256: `59892301a48e373121ff29ef512598b4e5ff7ebba1a461e05d490fb3c21b354b`.

| Medição | Resultado |
|---|---|
| `tract-onnx` 0.23 carrega e roda o modelo | sim, sem ajuste no grafo |
| Velocidade (44 s de áudio, build de desenvolvimento) | 0,4 s, cerca de 100 vezes o tempo real |
| Mesmo resultado que o modelo completo (`silero_vad.onnx`, 2,1 MB) | idêntico quadro a quadro na fixture; o completo levou 3,5 s |
| Fixture limpa: bordas de silêncio do gabarito a até 50 ms | 22 de 22, pior caso 10 ms |
| Fixture limpa: maior trecho de palavra tomado por silêncio | 15 ms |
| Fixture com ruído a 10 dB de SNR: bordas a até 50 ms | 18 de 22, pior caso 136 ms |
| Fixture com ruído: maior trecho de palavra tomado por silêncio | 182 ms |

Teste: `crates/ae-analysis/tests/vad_fixture.rs`.

## Decisão

- **Runtime:** `tract-onnx` (Rust puro, MIT ou Apache-2.0). Sem DLL nem download em tempo de execução, e o modelo recebe amostras, nunca um caminho de arquivo.
- **Modelo embutido no binário** com `include_bytes!`, em `crates/ae-analysis/models/`. O arquivo é versionado no git (exceção ao `*.onnx` do `.gitignore`): tem 1,2 MB, e a análise não pode depender de download.
- **Duas medições numa passada, guardadas juntas no cache** (`VoiceActivity`): a probabilidade de fala a cada 32 ms (o quadro do modelo) e o nível RMS a cada 4 ms. Os trechos de fala são calculados na hora a partir delas (`speech_ranges`), então mudar parâmetros ou a intensidade dos cortes não roda o modelo de novo.
- **Bordas pelo nível do som.** O modelo responde por quadros de 32 ms e reage com atraso; sozinho, erra as bordas em até 34 ms na fixture limpa. Cada borda é movida, em até 64 ms, para onde o nível cruza um limiar entre o ruído de fundo e a fala. Com isso o pior caso cai para 10 ms.
- **Parâmetros padrão para cortes:** começa a fala com probabilidade 0,5, termina abaixo de 0,35, pausa mínima de 100 ms, fala mínima de 60 ms.

## Alternativas consideradas

- **`ort` (ONNX Runtime):** não foi preciso. Exigiria distribuir a DLL do ONNX Runtime, baixada de uma fonte fora da lista da especificação (§15).
- **VAD próprio por energia e espectro:** descartado como solução principal; fica só o refinamento das bordas pelo nível. Em gravação real com ruído, energia sozinha confunde ruído com fala.
- **Modelo completo (`silero_vad.onnx`):** mesmo resultado em 16 kHz, 8 vezes mais lento no `tract` e com o dobro do tamanho. A versão de 8 kHz que ele inclui não é usada.
- **Baixar o modelo na primeira execução:** rejeitada. Complica a instalação por 1,2 MB.

## Consequências

- **Com ruído forte o detector larga a fala cedo.** A 10 dB de SNR, o fim de algumas palavras fica abaixo do ruído e o modelo não o ouve: 4 das 22 bordas erram por 51 a 136 ms, e um trecho de 182 ms de palavra é dado como silêncio. Baixar o limiar de fim de fala não melhora (testado com 0,25, 0,15 e 0,08; o último piora a fixture limpa). As margens do motor de cortes (60 a 180 ms depois da fala) existem para isso, mas no modo Dinâmico (100 ms) não cobrem o pior caso. Os critérios S2-A1 e S2-A2 são medidos na fixture limpa; o resultado com ruído entra no relatório como medição informativa.
- **O que isso faz com os cortes, na mesma fixture com ruído.** Medido pela auditoria da Sprint 2 e repetido depois dela, com os cortes de `ae process` contra as palavras do gabarito:

  | Intensidade | Cortes | Maior trecho de palavra cortado |
  |---|---|---|
  | Suave | 4 | 0 ms |
  | Equilibrado | 8 | 0 ms |
  | Dinâmico | 11 | 122 ms, e outras duas palavras perdem 37 e 34 ms |

  O limite do S2-A2 é 30 ms, e na fixture limpa nenhuma intensidade toca em palavra. O pior caso do Dinâmico é uma pausa de 0,2 s entre duas palavras: os primeiros 182 ms da palavra seguinte são dados como silêncio, a pausa é medida com 0,4 s, passa do mínimo de corte (0,3 s) e o corte leva o começo da palavra.
- **Com esse ruído o detector de respiração não acha nenhuma das duas respirações do gabarito** (na fixture limpa acha as duas). Sem a respiração no meio, o silêncio em volta dela vira um corte só: o Suave corta a respiração que devia manter, e o Equilibrado e o Dinâmico cortam as que deviam atenuar.
- **Tempo de compilação:** o `tract` acrescenta dezenas de crates ao `ae-analysis`.
- **O gabarito das fixtures lista 12 silêncios; o detector acha 17.** Os 5 a mais são pausas reais de 180 a 270 ms entre palavras do TTS, que o gabarito não lista como silêncio. Nenhuma delas chega ao limite de corte de nenhuma intensidade (0,3 s no mínimo).
- Trocar o modelo ou a medição de nível exige subir `VAD_VERSION`, o que invalida só o cache do VAD.
