# ADR 0009 — Identidade visual

- **Status:** aceito
- **Data:** 2026-12-09
- **Sprint:** 0

## Contexto

Na Fase 0 o usuário não escolheu uma cor de destaque: pediu que a interface siga o kit SnowUI Design System, exportado em PDF para `Documents\02_PROJETOS_CLAUDE\identidade visual` (`DECISOES.md`, resposta 12). A `ESPECIFICACAO` §11 fixa os tokens de fundo, superfície, borda e texto do tema escuro, e pede uma única cor de destaque.

Os PDFs não puderam ser renderizados como imagem neste ambiente. As cores foram lidas dos operadores de preenchimento dos PDFs `Colors`, `Variables` e `Text Styles`.

## Decisão

- **Fundo, superfícies, bordas e texto:** os valores da `ESPECIFICACAO` §11, sem mudança.
- **Cor de destaque:** `#ADADFB`, a cor de marca que aparece nos três PDFs do SnowUI. Texto sobre ela usa o fundo `#0E0F11`.
- **Cores semânticas** (paleta secundária do SnowUI): informação `#33D1FF`, sucesso `#71DD8C`, aviso `#FFB55B`, erro `#FF4747`. São usadas só para estado, nunca como segundo destaque.
- **Cantos:** 8, 12 e 16 px, seguindo o arredondamento generoso do SnowUI.
- **Tipografia:** Inter e JetBrains Mono, como na especificação. O SnowUI também usa Inter.
- Os tokens ficam num único lugar: o bloco `@theme` de `apps/desktop/src/styles/globals.css`.

## Alternativas consideradas

- **Adotar o tema claro do SnowUI:** rejeitada. Um editor de vídeo precisa de fundo escuro para julgar imagem, e a especificação fixa o tema escuro.
- **Violeta padrão da entrevista:** rejeitada. O usuário respondeu com o kit, e `#ADADFB` é a cor de marca dele.

## Consequências

- A fidelidade aos componentes do SnowUI (espaçamentos, estados, sombras) é aproximada, porque as páginas não foram vistas como imagem. Os bloqueios B1 (arquivo "MCP Apps for Claude") e B2 (licença do SnowUI) continuam abertos em `BLOQUEIOS.md`.
- Trocar a identidade depois é uma mudança em um arquivo.