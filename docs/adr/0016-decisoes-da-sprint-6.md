# ADR 0016 — Decisões da Sprint 6 (estabilidade e distribuição da v1)

- **Status:** em elaboração (fecha com a sprint)
- **Data:** 2026-12-10
- **Sprint:** 6

## Contexto

A Sprint 6 fecha a v1: memória em arquivos de 2 h (S6-A1), recuperação depois de travamento (S6-A2), instalador e atualizador (S6-A3), licenças (S6-A4) e nenhum bloqueio técnico aberto (S6-A5). Na Sprint 5, a auditoria criticou uma métrica desenhada depois de ver a falha. Por isso, as regras de medição desta sprint ficam escritas aqui antes da primeira medição.

## Decisão

### Regra de medição do S6-A1 (fixada antes de medir)

1. **O que entra na conta: a CLI e todos os processos que ela abre.** A CLI roda num Job Object do `xtask`, criada suspensa, entra no job e só então começa. Assim nenhum FFmpeg ou FFprobe escapa da conta. Os jobs que o `ae-media` cria para os filhos são aninhados e somam no job de fora.
2. **Contador: memória comprometida (bytes privados), pico do job inteiro** (`PeakJobMemoryUsed` de `JobObjectExtendedLimitInformation`). É o que o sistema precisa reservar, e não depende de quanto o Windows resolveu manter em RAM física. O relatório também traz o maior pico de um processo sozinho (`PeakProcessMemoryUsed`) e o pico de working set da CLI.
3. **"Sem contar o modelo":** desconta o tamanho do arquivo do modelo (`models/ggml-small-q5_1.bin`). No CPU, o whisper.cpp carrega os pesos em memória alocada, que é comprometida. O modelo é o mesmo da meta de tempo da Sprint 3.
4. **Arquivo de 2 h:** `fala-base.mp4` repetido pelo demuxer `concat` com `-c copy` até passar de 7200 s. O arquivo fica em `target/accept/sprint06/`, em cache entre rodadas. Fala sintética repetida: o conteúdo não importa para a memória, só a duração.
5. **Passos medidos, no mesmo job:**
   1. `ae import`;
   2. `ae process --cuts balanced --transcribe --model small-q5_1`, que roda as análises, a transcrição e as sugestões de cortes.
   Esse é o caminho da CLI no CPU, que roda o mesmo pipeline do app (`ae-batch`). O proxy de prévia, que o app gera na importação, é um FFmpeg à parte, e a CLI não tem comando para ele. Ele não entra nesta medida. O FFmpeg trabalha em fluxo, e a memória dele não cresce com a duração.
6. **Meta:** valor ≤ 1,5 GB, ou seja, 1536 MiB, com o pico do job menos o tamanho do modelo.

### Regra de medição do S6-A2 (fixada antes de medir)

7. **Comando confirmado:** um comando de edição cujo `invoke` devolveu sucesso para a interface. A partir desse momento, ele precisa estar no projeto depois de qualquer queda.
8. **Queda:** `TerminateProcess` no processo do app, sem fechamento gracioso, em instantes sorteados por um gerador com semente registrada. Uma falha se reproduz com a mesma semente. Os instantes caem no meio de rajadas de comandos, não só com o app parado.
9. **Íntegro:**
   - `PRAGMA integrity_check` devolve `ok`;
   - o projeto abre no app e na biblioteca;
   - todo comando confirmado antes da queda está no histórico;
   - desfazer e refazer continuam coerentes com o histórico.
   São 20 quedas, e a meta é 20 de 20.

### Instalador

10. **O NSIS do Tauri já está no cache** (`%LOCALAPPDATA%\tauri\NSIS-3.13` e `NSIS-plugins`), baixado pelo `tauri build` de sprints anteriores. Nada novo é baixado. Se o cache sumir, o `tauri build` busca o NSIS no GitHub do projeto Tauri, fonte fora da §15. Nesse caso, a decisão vai para um item novo deste ADR antes de baixar.

### Configurações (S6-T05)

11. **FFmpeg em três lugares, nesta ordem:** a pasta escolhida nas configurações ("usar meu FFmpeg"), a pasta `ffmpeg` ao lado do executável (a que o instalador leva) e o `PATH`.
    - A CLI segue a mesma ordem, sem a escolha do usuário.
    - A pasta escolhida é conferida ao salvar: precisa ter `ffmpeg.exe` e `ffprobe.exe` que rodem.
    - Ela vale a partir do próximo início. Trocar as ferramentas no meio da sessão mudaria os encoders detectados e as tarefas em andamento.
    - Se a pasta deixar de funcionar, o app abre com a próxima da ordem, e a tela diz por quê.
12. **Cache com limite e LRU** (padrão 20 GB, de 5 a 200 GB na tela).
    - A limpeza roda ao abrir o app, antes de qualquer tarefa, e tira os arquivos usados há mais tempo.
    - "Usado" é a maior entre a data de modificação e a de acesso. O app marca a modificação ao reaproveitar proxy, miniaturas e análises, porque o Windows muitas vezes não atualiza o acesso.
    - "Limpar cache" é recusado com projeto aberto ou tarefa rodando, porque o player e as tarefas leem esses arquivos.
13. **Encoder preferido:** escolhido entre os que funcionam aqui e tentado primeiro na prévia e na exportação. Se ele sumir (troca de placa ou de driver), volta a ordem automática.

### Sondas fora do build distribuído

14. **As sondas só leem o ambiente num build com a feature `probes` do Cargo.** É o que o ADR 0004 pediu antes do primeiro instalador.
    - O `cargo xtask accept` compila o app com `--features probes`.
    - O build do instalador usa as features padrão. Nele, os comandos das sondas continuam nos bindings, mas não fazem nada, porque o alvo da sonda fica vazio mesmo com as variáveis de ambiente definidas.
    - Conferido com `cargo xtask accept --sprint 0` depois da mudança: as sondas de layout e de prévia continuam respondendo (exit 0).

## Consequências

- O S6-A1 mede um caminho que inclui os processos filhos, mais exigente que só o processo principal.
