# ADR 0008 — Exportação com muitos cortes (prova P5)

- **Status:** aceito
- **Data:** 2026-12-09
- **Sprint:** 0

## Contexto

Um vídeo editado pode ter centenas de cortes. A prova P5 precisava mostrar que um único comando do FFmpeg exporta 300 cortes com duração exata, cortes alinhados a quadro e emendas de áudio sem estalo.

## Resultado medido

Fixture `fala-base.mp4` (30 fps, 48 kHz), 300 trechos mantidos de 2 a 4 quadros, codificado com `h264_mf` e AAC (`cargo xtask accept --sprint 0`).

| Medição | Resultado | Meta |
|---|---|---|
| Erro de duração do vídeo | 0 quadros (900 de 900) | até 1 quadro |
| Erro de duração do áudio | 0 amostras (1 440 000 de 1 440 000) | até 1 quadro |
| Maior degrau entre amostras vizinhas nas 299 emendas | 0,003 do fundo de escala | até 0,01 |
| O mesmo, sem fades (controle) | 0.3379 do fundo de escala | — |

O controle sem fades fica acima do limite, o que mostra que a medição detecta estalos.

## Decisão

- `ae_export::build_cut_graph` recebe os trechos mantidos **em quadros** da fonte e devolve o texto do grafo, o total de quadros e de amostras, e a posição de cada emenda.
- **Grafo em arquivo:** o texto é gravado em disco e passado com `-/filter_complex <arquivo>`. Não há limite de tamanho da linha de comando.
- **Vídeo:** `fps` (taxa constante começando em zero), `split` em N ramos, um `trim=start_frame:end_frame` por trecho e `concat`.
- **Áudio:** `aresample` com `async=1:first_pts=0` (linha do tempo em amostras começando em zero), `asplit`, um `atrim` por trecho e `concat`.
- **Sem deriva:** o tamanho de cada trecho de áudio é calculado pela posição dele na linha do tempo de **saída**: `amostra(fim) − amostra(início)`. O arredondamento não acumula, e o áudio tem a duração do vídeo com erro de no máximo meia amostra, para qualquer número de cortes (coberto por proptest).
- **Fades:** 5 ms (240 amostras a 48 kHz) de entrada e de saída em cada trecho, limitados à metade do trecho.
- Os concats de vídeo e de áudio são separados. Um `concat` único com `v=1:a=1` iguala a duração dos dois em cada trecho e reintroduziria a deriva.
- **Limiar de emenda:** degrau de até 0,01 do fundo de escala (−40 dBFS).

## Alternativas consideradas

- **Um `select`/`aselect` com uma expressão de N termos:** era o plano inicial para o vídeo. **Falhou na prova:** com 300 termos `between(n,a,b)` somados, o FFmpeg 9.1 recusa a expressão (`Error while parsing expression`, código −12).
- **Demuxer `concat` com `inpoint`/`outpoint`:** rejeitada. Não é exata em quadro fora dos keyframes.
- **Um processo do FFmpeg por trecho, e depois juntar:** rejeitada. Centenas de processos e de arquivos temporários, e emendas de AAC com atraso de priming.

## Consequências

- Cada ramo recebe todos os quadros e descarta os que estão fora do seu trecho. O custo cresce com (quadros × cortes); os quadros são compartilhados por referência, então o custo é de contagem e não de cópia. Medir com um vídeo de 2 h na Sprint 2, que tem a meta de exportação.
- O grafo assume uma única fonte. Várias fontes e as demais etapas da ordem de renderização (`ESPECIFICACAO` §4) entram no mesmo grafo nas sprints seguintes.
- O encoder `h264_mf` entregou o número exato de quadros. Os encoders de hardware são verificados na Sprint 1.