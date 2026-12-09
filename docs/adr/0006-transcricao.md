# ADR 0006 — Transcrição com whisper.cpp (prova P3)

- **Status:** aceito
- **Data:** 2026-12-09
- **Sprint:** 0

## Contexto

A transcrição usa whisper.cpp pelo crate `whisper-rs` (`CLAUDE.md` §4). A prova P3 precisava mostrar que o caminho funciona com arquivos em pastas com acento e espaço, medir a qualidade e a velocidade, e verificar se os bindings expõem o VAD e o DTW.

## Resultado medido

Fixture `tests/fixtures/ação e vídeos/fala base.mp4` (44,3 s de fala pt-BR sintetizada), modelo `ggml-small-q5_1.bin`, i7-1165G7 com 4 threads (`cargo xtask accept --sprint 0`).

| Medição | CPU | Vulkan (Iris Xe) | Meta |
|---|---|---|---|
| WER | 0% | 0% | até 10% |
| Erros com o caminho acentuado | 0 | 0 | 0 |
| Velocidade | 1,84× o tempo real | 0,78× o tempo real | — |
| Tokens com tempo por DTW | 114 | 114 | — |

**Na GPU integrada Intel Iris Xe o Vulkan foi 2,3 vezes mais lento que a CPU.** A fixture é fala sintética, limpa. Em gravações reais o WER será maior; a medição com vídeos reais fica para a Sprint 3.

## Decisão

- **Nenhum caminho chega à biblioteca C.** O modelo é lido pelo Rust e entregue em bytes (`Transcriber::from_model_bytes`). O áudio é decodificado pelo FFmpeg (`ae_media::decode_mono_f32`) e entregue como PCM mono `f32` a 16 kHz.
- **Escolha do backend em execução:** ter Vulkan disponível não basta para usá-lo. O gerenciador de modelos (Sprint 3) escolhe o backend pelo perfil de hardware: GPU dedicada com 4 GB de VRAM ou mais usa Vulkan; GPU integrada usa CPU. Em caso de dúvida, mede os dois com um trecho curto e guarda o resultado.
- **Backends compilados:** CPU por padrão; Vulkan pela feature `vulkan` do crate `ae-transcribe`, desligada por padrão para o `verify` e a CI não dependerem do Vulkan SDK. O app liga a feature a partir da Sprint 3.
- **Parâmetros da prova:** idioma `pt`, decodificação gulosa, timestamps por token.
- **DTW:** os bindings expõem (`DtwParameters`, `DtwModelPreset`), e a prova confirmou tokens com `t_dtw` preenchido usando o preset `Small`.
- **VAD do whisper.cpp:** os bindings expõem (`FullParams::enable_vad`, `set_vad_model_path`, `WhisperVadContext`). O modelo do VAD só pode ser dado **por caminho**. Ver Consequências.
- **Modelos:** `crates/ae-transcribe/models.json` lista arquivo, URL oficial no Hugging Face, SHA-256, tamanho e licença. O SHA-256 vem do ponteiro LFS do repositório `ggerganov/whisper.cpp`.
- Os logs nativos do whisper.cpp e do ggml são redirecionados pelos hooks do `whisper-rs`, em vez de irem direto para o stderr.

## Alternativas consideradas

- **Passar o caminho do modelo:** rejeitada. O whisper.cpp abre arquivos com API de caracteres estreitos, que falha no Windows com caminhos fora da página de código ativa.
- **Vulkan ligado por padrão:** rejeitada. Quebraria o build em qualquer máquina sem o Vulkan SDK, incluindo a CI.
- **CUDA:** fora desta prova. A máquina de desenvolvimento não tem GPU NVIDIA.

## Consequências

- **Build com Vulkan no Windows:** com a pasta de build padrão (`C:\dev\pareceredit\target\...`), o MSBuild falha com `FTK1011` ao compilar os shaders, por limite de tamanho de caminho. Com uma pasta curta (`--target-dir C:\dev\pvk`) compila. A Sprint 3 precisa definir uma pasta de build curta para os builds com GPU.
- **Caminho do modelo de VAD:** o `%LOCALAPPDATA%` contém o nome do usuário, que pode ter acentos. Na Sprint 3, entregar o modelo de VAD por um caminho só com ASCII (nome curto 8.3 ou pasta temporária validada), com teste, ou usar só o Silero próprio do `ae-analysis`.
- O modelo fica duas vezes na memória durante a carga (bytes lidos e contexto). Com o `large-v3-turbo` quantizado são cerca de 0,6 GB a mais, por instantes.
- `decode_mono_f32` guarda o áudio inteiro em memória: cerca de 230 MB por hora. Para mídias de várias horas, a Sprint 3 deve processar em blocos.
- O `whisper-rs` tem licença Unlicense e o whisper.cpp, MIT. Ambas aceitas no `deny.toml`.