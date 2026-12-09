# ADR 0005 — Motor de legendas nativo + WASM (prova P2)

- **Status:** aceito
- **Data:** 2026-12-09
- **Sprint:** 0

## Contexto

A `ESPECIFICACAO` §7 pede um motor único de legendas: o mesmo código desenha a prévia (WebAssembly, no Canvas) e a exportação (nativo). A prova P2 precisava escolher shaping e rasterização, medir a diferença de pixels entre os dois alvos e o custo por quadro, e testar como a legenda entra no vídeo exportado.

## Resultado medido

Bloco de teste: 8 palavras em pt-BR com acentos, Poppins Bold, duas linhas, uma palavra em destaque (`cargo xtask accept --sprint 0`, i7-1165G7).

| Medição | Resultado | Meta |
|---|---|---|
| Pixels diferentes entre nativo e WASM em 1920×1080, sobre os 49 524 pixels desenhados | 0 | até 0,5% |
| Tempo do WASM por quadro 1080p (média de 200, no V8) | 1,03 ms (p95 1,23 ms) | até 8 ms |
| Tempo nativo por quadro 1080p | 1,02 ms | — |
| Tamanho do módulo `.wasm` | 2,3 MB | — |
| Sobreposição por pipe em 1280×720, com codificação | 205 fps, 150 de 150 quadros | — |
| Pixels de texto visíveis no vídeo exportado | 96% | pelo menos 95% |

O plano B (Canvas 2D a partir de uma display list) não foi necessário.

## Decisão

- **Shaping, layout e rasterização:** crate `cosmic-text` 0.17 (shaping com HarfRust, rasterização com `swash`), sem as features padrão de fontes do sistema. É Rust puro e compila para `wasm32-unknown-unknown` sem alteração.
- **Fontes:** o motor só conhece os arquivos de fonte recebidos em bytes (`Engine::new`). Nunca consulta as fontes do sistema, então as duas plataformas e todas as máquinas desenham com as mesmas fontes.
- **Composição:** `Canvas` RGBA com alfa direto e mistura source-over em **aritmética inteira**. Foi o que garantiu bytes idênticos nos dois alvos.
- **Módulo WASM:** `cdylib` com exportações em estilo C (`ae_alloc`, `ae_init`, `ae_render_demo`, `ae_canvas_pixels`) e **nenhuma importação**. Não usa `wasm-bindgen`: o JavaScript escreve na memória do módulo e lê o canvas dela.
- **Exportação:** os quadros de legenda são renderizados no processo do app e enviados ao FFmpeg como `rawvideo` RGBA por pipe (`pipe:0`), compostos com o filtro `overlay`. Não há arquivos intermediários.
- A medição de tempo roda no Node, que usa o V8, o mesmo motor de JavaScript e WebAssembly do WebView2.

## Alternativas consideradas

- **`ab_glyph` ou `fontdue` com layout próprio:** rejeitada. Não fazem shaping (ligaduras, kerning por GPOS, scripts complexos), e a quebra de linha teria de ser escrita à mão.
- **Renderizar a prévia com Canvas 2D e a exportação com outro motor:** rejeitada (é o plano B). Antialiasing e quebra de linha difeririam entre prévia e resultado.
- **Segmentos de vídeo com alfa (ProRes 4444) para a exportação:** rejeitada como caminho padrão. Exige arquivos temporários grandes. Continua sendo a forma de entregar "legendas como vídeo com alfa" na Sprint 10.
- **`wasm-bindgen`:** rejeitada. A interface são quatro funções; o glue gerado não compensa.
- **`tiny-skia`:** adiada. Será avaliada na Sprint 4, quando entrarem contorno, sombra e caixa de fundo.

## Consequências

- O módulo tem 2,3 MB, dominado por tabelas Unicode. É carregado uma vez; aceitável para um app desktop.
- O pipe transporta o quadro inteiro (3,7 MB por quadro em 720p, 8,3 MB em 1080p). A 205 fps com codificação em 720p há folga, mas em 4K convém enviar só a faixa do bloco e posicioná-la com `overlay=x:y`. Decidir na Sprint 4, com medição.
- A interface WASM de hoje expõe só o bloco de demonstração. A descrição real do bloco (texto, estilo, animação) entra na Sprint 4.
- Cada chamada de `render` refaz o shaping. A 1 ms por quadro não há necessidade de cache de layout.