# ADR 0014 — Decisões da Sprint 4 (legendas)

- **Status:** em elaboração (fecha com a sprint)
- **Data:** 2026-12-10
- **Sprint:** 4

## Contexto

A Sprint 4 transforma o motor de legendas da prova P2 (ADR 0005) no módulo completo da §9.4: templates, estilos, animações, segmentação PT-BR, blocos derivados dos cortes, prévia no player e exportação com a legenda gravada na imagem e em SRT, VTT e ASS.

## Decisão

### Motor e templates

1. **Template em JSON versionado** (`TEMPLATE_VERSION = 1`, campos em `snake_case`, campos desconhecidos recusados). Os tamanhos são relativos para servir a qualquer resolução: a fonte é fração da altura do quadro; contorno, sombra e margens são frações do tamanho da fonte; posição e largura máxima são frações do quadro. Cores em `#RRGGBB` ou `#RRGGBBAA`. A validação recusa valores fora das faixas que o desenho e a segmentação supõem.
2. **As quebras de linha vêm da segmentação, nunca do desenho.** Um bloco chega ao motor já dividido em linhas; o motor não quebra texto. Assim a prévia, a exportação e os arquivos SRT, VTT e ASS mostram as mesmas linhas. Se a linha mais larga não cabe na largura máxima, o bloco inteiro diminui até caber.
3. **Área segura de título de 5% em cada lado.** A posição vertical do template é limitada a ela, e a largura máxima também. As áreas seguras de TikTok, Reels e Shorts são só uma sobreposição de conferência na prévia.
4. **Composição em camadas, em inteiros:** caixa ou pílula de fundo por linha, sombra (cópia deslocada do texto contornado, com desfoque de caixa), contorno (dilatação do texto por um disco, com máximo deslizante por linha), pílula de destaque e por fim o texto. A camada do bloco é composta sobre o quadro com a opacidade da animação. Nada de `tiny-skia` (ADR 0005 deixou adiado): as operações necessárias são poucas e em inteiros garantem bytes iguais no nativo e no WASM.
5. **Animações só com soma, multiplicação e divisão de `f32`** (suavização cúbica e "back" por polinômios). Funções transcendentes (`sin`, `powf`) podem diferir no último bit entre a biblioteca matemática do nativo e a do WASM. Entrada e saída dividem o bloco: nenhuma passa da metade da duração dele.
6. **Destaque da palavra falada** por cor, escala (a palavra é composta maior na mesma linha) ou pílula de fundo, com cor própria para o texto sobre a pílula. Entre duas palavras (pausa) nada é destacado.
7. **Typewriter e palavra a palavra seguem a fala:** as letras de cada palavra aparecem ao longo do tempo em que ela é dita; no palavra a palavra, cada palavra aparece quando começa a ser dita. A primeira palavra já aparece no início do bloco, que nunca fica vazio. O lugar das palavras não muda enquanto elas aparecem.
8. **Paridade medida em todos os templates** (`S4-paridade`): 6 templates × 12 instantes (entradas, destaques, palavra a palavra e saídas) em 1080×1920, nativo contra WASM no V8. A meta é nenhum pixel diferente.

### Fontes

9. **Fontes da v1:** Poppins Regular, SemiBold, Bold e ExtraBold, Anton e DM Serif Display, todas OFL-1.1, baixadas de `google/fonts` com autorização do usuário; os SHA-256 estão em `assets/fonts/SHA256SUMS`. O binário nativo as embute; o módulo WASM não (a prévia as entrega ao módulo), para não crescer.
10. **Emojis: limitação registrada.** O usuário preferiu não trazer a Noto Color Emoji (25 MB). Sem uma fonte com o glifo, o emoji não é desenhado (o motor nunca usa as fontes do sistema). Volta a ser avaliado quando houver pedido.
11. **Família ausente é erro, não substituição.** `Engine::has_family` permite à exportação recusar um template cuja fonte não foi carregada, em vez de desenhar com outra fonte em silêncio.

## Alternativas consideradas

- **Quebra de linha pelo motor (`cosmic-text` com `Wrap::Word`):** rejeitada. A quebra dependeria da largura em pixels e poderia divergir das linhas dos arquivos SRT, VTT e ASS e da regra de não quebrar depois de artigo ou preposição.
- **Contorno desenhando o texto várias vezes deslocado:** rejeitada. Custa um desenho do texto por pixel do disco; a dilatação custa um passe por raio distinto.

## Consequências

- O módulo WASM passou de 2,3 MB para 2,5 MB (leitura de JSON).
