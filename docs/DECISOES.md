# Decisões

Entrevista: CONCLUÍDA (2026-12-09)

## Respostas da Fase 0

| # | Pergunta | Resposta | Origem (usuário / padrão) |
|---|---|---|---|
| 1 | Distribuição do app | Venda comercial: só licenças compatíveis com qualquer uso; FFmpeg distribuído em build LGPL | usuário |
| 2 | Escopo desta execução | v1 + v2, Sprints 0 a 11 | usuário |
| 3 | Formato prioritário | Todos, com vertical 9:16 em primeiro | usuário |
| 4 | Nome e identificador | Nome visível **ParecerEdit**; identificador `com.pareceredit.app`; dados em `%LOCALAPPDATA%\ParecerEdit` e `%APPDATA%\ParecerEdit` | usuário |
| 5 | Aceleração da transcrição | Vulkan + CPU | usuário |
| 6 | Limite do cache | 20 GB | usuário |
| 7 | Download de modelos | Sim, das fontes da ESPECIFICACAO §15, com SHA-256 | usuário |
| 8 | Repositório remoto | URL existente: `https://github.com/paulotxt/pareceredit.git` (o usuário informou que existe e está vazio); push a cada sprint | usuário |
| 9 | Vídeos reais para teste | Duas pastas, somente leitura (ver "Vídeos reais") | usuário |
| 10 | Sound effects e fontes | Sound effects procedurais e fontes OFL do Google Fonts | usuário |
| 11 | Glossário inicial | Nenhum | usuário |
| 12 | Cor de destaque | Não escolheu cor: a identidade visual vem do kit SnowUI exportado (ver "Identidade visual") | usuário |
| 13 | Pasta do projeto | `C:\dev\pareceredit` (cópia do kit; o kit original fica intacto em `Documents\02_PROJETOS_CLAUDE\autoedit-studio-kit`) | usuário |
| 14 | Autor dos commits | `paulotxt` / `paulotxt@users.noreply.github.com`, configurado só neste repositório | usuário |
| 15 | Ampliação do escopo (2026-12-16, depois do fim da v2) | Timeline de edição com vários vídeos em sequência: Sprint 12 (timeline de um vídeo no tempo editado) e Sprint 13 (sequência de vários vídeos), pelo plano aprovado na sessão | usuário |
| 16 | Ampliação do escopo (2026-12-18, depois da versão 2.1.0) | O usuário pediu para continuar com as próximas sprints. O agente montou duas, só com as pendências já registradas da sequência (relatório da Sprint 13): Sprint 14 (prévia completa da sequência) e Sprint 15 (faixas da sequência). Ficam de fora o que a ESPECIFICACAO põe fora do escopo e o que depende de ação humana (B3, B5, B6, B8, B10). A publicação da v2.1.0 no GitHub fica parada por ordem do usuário | usuário (pedido) / agente (conteúdo) |
| 17 | Release depois da Sprint 15 (2026-12-19) | Nenhuma release pública no GitHub por enquanto: fica só o código no repositório. Nada de versão nova nem tag de versão até o usuário pedir | usuário |
| 18 | Ampliação do escopo (2026-12-19, depois da Sprint 15) | O usuário pediu para seguir para a próxima sprint. O agente montou duas, só com as pendências já registradas da sequência (ADR 0025, item 17; relatórios das Sprints 13 a 15): Sprint 16 (transições entre clipes) e Sprint 17 (sobreposições que atravessam clipes e a música depois do pulo na prévia, ADR 0028, causa 3). Ficam de fora o que a ESPECIFICACAO põe fora do escopo e o que depende de ação humana (B3, B5, B6, B8, B10) | usuário (pedido) / agente (conteúdo) |
| 19 | Ampliação do escopo (2026-12-19, depois da Sprint 17) | O usuário pediu para seguir para a próxima sprint. O agente montou duas, só com as pendências já registradas (relatórios das Sprints 14 e 17): Sprint 18 (cor das legendas e das sobreposições queimadas numa fonte sem marca de cor, a leitura de uma fonte SD sem marca e o teto do S16-A4-quadro) e Sprint 19 (sequência com fontes de descrições de cor diferentes, ADR 0027, item 12). Ficam de fora o que a ESPECIFICACAO põe fora do escopo e o que depende de ação humana (B3, B5, B6, B8, B10) | usuário (pedido) / agente (conteúdo) |

## Consequências das respostas

### Nome do produto

Os documentos do kit dizem "AutoEdit Studio". Onde aparecer esse nome como nome do produto, identificador ou pasta de dados, vale **ParecerEdit** / `com.pareceredit.app` / `ParecerEdit`. Os prefixos internos de crates (`ae-*`) e o nome da CLI (`ae`) da especificação continuam como estão.

### Vídeos reais

- `C:\Users\User\Documents\01_PRODUCAO\02_PROJETOS_FINALIZADOS\VIDEO` — 50 vídeos (.mov, .mp4), 6,4 GB.
- `C:\Users\User\Documents\01_PRODUCAO\01_PROJETOS_EM_ANDAMENTO\VIDEO` — 1.154 vídeos (.mp4, .mov), 265,6 GB no total da pasta.

Regras: somente leitura; nunca copiar para o repositório nem gravar nada nessas pastas (invariante 1). É material de produção em andamento. Os testes usam uma amostra pequena escolhida por sondagem com ffprobe (celular, câmera, áudio ruidoso, mais de uma voz, HDR), não a pasta inteira. Os caminhos ficam numa configuração local fora do Git.

### Identidade visual

- Fonte: `C:\Users\User\Documents\02_PROJETOS_CLAUDE\identidade visual` — 105 PDFs e 1 PNG exportados do Figma "SnowUI Design System (Community)", incluindo `Colors.pdf`, `Spacing, Size, Corner Radius.pdf`, `Effect Styles.pdf` e os componentes.
- Os tokens de cor, tipografia, espaçamento, raio e efeitos da interface são extraídos desses arquivos na Sprint 0 e registrados em ADR. A cor de destaque sai do `Colors.pdf`.
- O usuário também citou o arquivo Figma "MCP Apps for Claude (Community)". Não há acesso ao Figma nesta sessão e nenhum arquivo exportado com esse nome foi encontrado na pasta. Se ele não estiver entre os PDFs, fica como bloqueio em `BLOQUEIOS.md`.
- A licença do SnowUI precisa ser conferida e registrada em `THIRD_PARTY.md` antes da venda (resposta 1).

### Hardware de desenvolvimento

i7-1165G7 (4 núcleos, 8 threads), 15,7 GB de RAM, GPU Intel Iris Xe integrada. Dos encoders de hardware do FFmpeg, só QSV e Media Foundation funcionam nesta máquina; NVENC e AMF não são testáveis aqui. As metas da ESPECIFICACAO §12 que o hardware não alcançar são ajustadas por ADR com a medição real.

## Índice de ADRs

Cada ADR fica em `docs/adr/NNNN-titulo.md`, com as seções Contexto, Decisão, Alternativas consideradas e Consequências.

| ADR | Título | Sprint | Status |
|---|---|---|---|
| [0001](adr/0001-stack-e-versoes.md) | Stack e versões fixadas | 0 | aceito |
| [0002](adr/0002-modelo-de-tempo.md) | Modelo de tempo | 0 | aceito |
| [0003](adr/0003-estrutura-de-crates.md) | Estrutura de crates | 0 | aceito |
| [0004](adr/0004-previa-com-pulos.md) | Prévia com pulos (prova P1) | 0 | aceito |
| [0005](adr/0005-motor-de-legendas.md) | Motor de legendas nativo + WASM (prova P2) | 0 | aceito |
| [0006](adr/0006-transcricao.md) | Transcrição com whisper.cpp (prova P3) | 0 | aceito |
| [0007](adr/0007-ffmpeg-externo.md) | FFmpeg como processo externo (prova P4) | 0 | aceito |
| [0008](adr/0008-exportacao-com-cortes.md) | Exportação com muitos cortes (prova P5) | 0 | aceito |
| [0009](adr/0009-identidade-visual.md) | Identidade visual | 0 | aceito |
| [0010](adr/0010-decisoes-da-sprint-1.md) | Decisões da Sprint 1 (tarefas, eventos, importação, proxy, CLI) | 1 | aceito |
| [0011](adr/0011-vad-silero-com-tract.md) | VAD Silero rodando com tract | 2 | aceito |
| [0012](adr/0012-decisoes-da-sprint-2.md) | Decisões da Sprint 2 (operações, cortes, análises, timeline, prévia) | 2 | aceito; itens 7 e 16 revistos no ADR 0013 |
| [0013](adr/0013-decisoes-da-sprint-3.md) | Decisões da Sprint 3 (transcrição, edição pelo texto, vícios e takes) | 3 | aceito |
| [0014](adr/0014-decisoes-da-sprint-4.md) | Decisões da Sprint 4 (motor de legendas, templates, blocos, prévia, exportação, medição) | 4 | aceito |
| [0015](adr/0015-decisoes-da-sprint-5.md) | Decisões da Sprint 5 (redução de ruído, cadeia de voz, receitas, lote) | 5 | aceito |
| [0016](adr/0016-decisoes-da-sprint-6.md) | Decisões da Sprint 6 (memória, recuperação, instalador, licenças) | 6 | aceito |
| [0017](adr/0017-decisoes-da-sprint-7.md) | Decisões da Sprint 7 (sound effects: biblioteca, loudness, regras, mistura) | 7 | aceito |
| [0018](adr/0018-encerramento-da-auditoria-da-sprint-7.md) | Encerramento da auditoria da Sprint 7 no limite de 3 ciclos | 7 | aceito |
| [0019](adr/0019-decisoes-da-sprint-8.md) | Decisões da Sprint 8 (música, ducking, sobreposições, timeline multipista, medição) | 8 | aceito |
| [0020](adr/0020-decisoes-da-sprint-9.md) | Decisões da Sprint 9 (YuNet pelo tract, reenquadramento, zoom, cor, medição) | 9 | aceito |
| [0022](adr/0022-decisoes-da-sprint-10.md) | Decisões da Sprint 10 (intercâmbio, legendas com alfa, sincronização, kit de marca, templates, medição; o 0021 está no branch `docs/frontend-nextjs`) | 10 | aceito |
| [0023](adr/0023-decisoes-da-sprint-11.md) | Decisões da Sprint 11 (regressão com mapa de ressalvas, sonda de teto de quadros, perfil, v2 instalada sobre a v1, relatório final, UX, caso da Sprint 7) | 11 | aceito |
| [0024](adr/0024-decisoes-da-sprint-12.md) | Decisões da Sprint 12 (timeline no tempo editado, clipes, dividir, apagar com ripple, aparar, ímã, navegação, medição) | 12 | aceito |
| [0025](adr/0025-decisoes-da-sprint-13.md) | Decisões da Sprint 13 (clipe de sequência, mapa da sequência, gatilho e compatibilidade, gestos, player de dois vídeos, exportação por segmentos, medição) | 13 | aceito |
| [0026](adr/0026-versao-2-1.md) | Versão 2.1.0 (número, instalador, atualização a partir da 2.0, publicação) | — | aceito |
| [0027](adr/0027-decisoes-da-sprint-14.md) | Decisões da Sprint 14 (camadas de cada clipe pelo `clip_edits`, palco por elemento, voz, efeitos e música na prévia da sequência, controles, regras do S14-A1 a S14-A5) | 14 | aceito |
| [0028](adr/0028-ressalva-s14-a4.md) | Ressalva do S14-A4 (medição real, causas, música por Web Audio, critério da guarda por clipe) | 14 | aceito (ressalva pela regra dos 3 ciclos) |
| [0029](adr/0029-decisoes-da-sprint-15.md) | Decisões da Sprint 15 (faixa de música na timeline da sequência, música e sobreposições de cada vídeo presas ao clipe, ajustes do ducking da sequência, a música de volta no primeiro quadro fora, regras do S15-A1 a S15-A4) | 15 | aceito |
| [0030](adr/0030-decisoes-da-sprint-16.md) | Decisões da Sprint 16 (transição como entrada do clipe, centrada no corte com alças, só a janela codificada de novo, uma fórmula para a exportação, a prévia e a medição) | 16 | aceito |
| [0031](adr/0031-decisoes-da-sprint-17.md) | Decisões da Sprint 17 (sobreposição da sequência como `Overlay` na âncora da sequência, imagem e texto pelo motor das legendas, fatias por pedaço sem segunda codificação, fórmula do meio do quadro; o pulo sob um quadro parado, medido em A/B) | 17 | aceito |
| [0032](adr/0032-decisoes-da-sprint-18.md) | Decisões da Sprint 18 (imagem sem marca lida pela altura, como o WebView: BT.601 abaixo de 720 linhas; base marcada antes das legendas e das sobreposições de um vídeo, B-roll lido pela própria descrição, a descrição de antes de volta depois; a saída marcada quando a altura muda a leitura; teto de 1,10 % do S16-A4-quadro) | 18 | aceito |
