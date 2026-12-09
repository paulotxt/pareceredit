# ADR 0002 — Modelo de tempo

- **Status:** aceito
- **Data:** 2026-12-09
- **Sprint:** 0

## Contexto

A `ESPECIFICACAO` §3 e o invariante 2 do `CLAUDE.md` exigem que todo tempo seja guardado na mídia original, como inteiro em microssegundos, com frame rates racionais. Erros de arredondamento em ponto flutuante acumulam em vídeos longos e deslocam cortes e legendas.

## Decisão

- `ae_core::time::Micros(i64)` representa todo instante e toda duração, da fonte e da saída. Não há `f64` em dados persistidos.
- `ae_core::time::Rational { num: i64, den: i64 }` representa time bases e é a base dos frame rates. O valor é sempre normalizado (denominador positivo, fração reduzida) e o construtor rejeita denominador zero.
- `ae_core::time::FrameRate` é um `Rational` validado: maior que zero e de no máximo 1 000 000 fps. O limite garante que um quadro dura pelo menos 1 µs.
- As conversões entre tempo e quadro têm arredondamento explícito no nome:
  - `floor_to_frame` e `round_to_frame` devolvem o índice do quadro;
  - `frame_start` devolve o primeiro microssegundo igual ou posterior ao início exato do quadro (arredonda para cima). Arredondar para baixo cairia no quadro anterior.
- As contas intermediárias usam `i128`, para não estourar com frame rates como 30000/1001 em mídias de várias horas.
- Um microssegundo não representa exatamente o início de todo quadro em taxas como 30000/1001. A garantia adotada, coberta por proptest, é: `floor_to_frame(frame_start(n)) == n` para todo quadro `n`. Quem precisa de precisão de quadro guarda o índice do quadro e deriva o tempo, nunca o contrário.
- Cortes de áudio são convertidos para amostras com a mesma aritmética (`Rational` com a taxa de amostragem).

## Alternativas consideradas

- **`f64` em segundos:** rejeitada. Perde exatidão e torna comparações instáveis.
- **Tempo em unidades de time base da fonte (como o FFmpeg):** rejeitada. Cada mídia teria uma unidade diferente, e as operações que cruzam mídias (multipista na v2) exigiriam conversão em todo lugar.
- **Nanossegundos:** rejeitada. Não resolve as taxas NTSC e não traz ganho prático sobre microssegundos, que é a unidade do `AV_TIME_BASE` do FFmpeg.
- **Crate `num-rational`:** rejeitada. O uso é pequeno (normalizar e converter), e um tipo próprio evita uma dependência.

## Consequências

- Toda API pública dos crates `ae-*` recebe e devolve `Micros`. Conversão para segundos em ponto flutuante só acontece na borda (argumentos do FFmpeg, exibição).
- O `TimeMap` (Sprint 2) é construído sobre `Micros` e herda as mesmas garantias.