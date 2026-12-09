# ADR 0007 — FFmpeg como processo externo (prova P4)

- **Status:** aceito
- **Data:** 2026-12-09
- **Sprint:** 0

## Contexto

O FFmpeg roda como processo separado (`CLAUDE.md` §4). A prova P4 precisava confirmar quatro coisas: leitura de progresso, cancelamento rápido, morte do FFmpeg junto com o app e classificação dos erros.

## Resultado medido

Máquina: i7-1165G7, Windows 10, FFmpeg 9.1 (`cargo xtask accept --sprint 0`).

| Medição | Resultado | Meta |
|---|---|---|
| Pior latência de cancelamento em 5 execuções | 0,004 s | até 1 s |
| FFmpeg morto depois de matar o processo pai | 20 de 20 | 20 de 20 |

Testes: `crates/ae-media/tests/ffmpeg_process.rs` (progresso, cancelamento, entrada inexistente em caminho com acento, encoder desconhecido, programa ausente) e os testes unitários de `error.rs` e `ffmpeg.rs`.

## Decisão

- `ae_media::RunningFfmpeg::spawn` sempre acrescenta `-hide_banner -nostdin -nostats -loglevel error -progress pipe:1`. O stdout traz só o progresso e o stderr traz só erros.
- **Progresso:** uma thread lê os blocos `chave=valor` e emite `Progress { out_time: Micros, frame }` a cada linha `progress=`. A porcentagem é calculada por quem conhece a duração esperada.
- **Cancelamento:** `CancelToken` (em `ae-tasks`) consultado a cada 50 ms. Cancelar mata o processo e espera ele terminar antes de devolver `MediaError::Cancelled`. Não se envia `q` ao FFmpeg: a saída de uma execução cancelada é descartada, então não há motivo para finalizar o arquivo.
- **Job Object:** um único job por processo, com `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`. O handle nunca é fechado; o Windows o fecha quando o processo termina por qualquer motivo, e isso encerra os filhos. Se a associação ao job falhar, o filho é morto e o erro é devolvido: nenhum FFmpeg roda sem supervisão.
- **Erros:** `classify_stderr` mapeia o stderr para `FfmpegErrorKind`, testando causas específicas antes das linhas genéricas. O erro guarda as últimas 40 linhas do stderr.
- **Concorrência:** threads e canais da biblioteca padrão. O `ae-media` não depende do Tokio; quem precisar de `async` envolve a chamada bloqueante.
- O código do Windows fica em `ae-media/src/platform/windows.rs`, sobre o crate `windows-sys`.

## Alternativas consideradas

- **`tokio::process`:** rejeitada nesta etapa. Só três threads curtas por execução são necessárias, e o gerenciador de tarefas (Sprint 1) decide onde o `async` entra.
- **Crate `win32job`:** rejeitada. São quatro chamadas da API do Windows; o `windows-sys` já cobre.
- **Matar a árvore com `taskkill /T`:** rejeitada. Não funciona quando o próprio app é morto.
- **Encerrar com `q` no stdin:** rejeitada, pelo motivo acima.

## Consequências

- Uma mensagem de erro nova do FFmpeg cai em `Unknown` até ganhar um padrão em `classify_stderr`.
- Há uma janela de microssegundos entre criar o processo e associá-lo ao job. Se o app morrer exatamente nela, o filho sobrevive. Criar o processo suspenso eliminaria a janela, ao custo de abandonar `std::process`; fica para quando houver evidência de que acontece.
- O caminho do executável é sempre passado por quem chama. A escolha entre o FFmpeg embutido e o do usuário é do app (Sprint 6).