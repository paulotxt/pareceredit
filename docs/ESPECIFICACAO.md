# AutoEdit Studio — especificação técnica v2

> Este documento junta o briefing original, a revisão técnica e a análise complementar. Onde ele diverge do briefing original, vale ele. Mudanças de rumo durante o desenvolvimento são registradas como ADR em `docs/adr/`.

## 1. Produto

O AutoEdit Studio é um editor desktop para criadores de conteúdo. O usuário importa um vídeo e escolhe ferramentas (Cortes, Legendas, Áudio, Sound Effects…) ou uma Receita. O sistema faz o trabalho pesado localmente, e o usuário revisa e exporta.

Filosofia: menos operações manuais, automação inteligente e controle total sobre o resultado.

Princípios:

- nativo e local, sem API paga nem backend obrigatório;
- baixo uso de RAM;
- GPU quando houver, CPU sempre como fallback;
- não destrutivo e modular;
- interface sempre responsiva;
- Windows primeiro, Linux e macOS depois. Nenhuma API exclusiva do Windows fora dos módulos `platform/`.

### Escopo

- **v1 (Sprints 0 a 6):**
  - importação, análise, proxy e player;
  - cortes inteligentes;
  - transcrição, edição pelo texto, vícios de linguagem e takes repetidos;
  - legendas com motor próprio e 6 templates;
  - áudio essencial;
  - receitas e processamento em lote;
  - exportação validada e instalador.
- **v2 (Sprints 7 a 11):**
  - sound effects;
  - música com ducking;
  - timeline multipista (B-roll, logo, sobreposições);
  - reenquadramento 9:16, 1:1 e 4:5 e zoom de ênfase;
  - LUT e ajustes básicos de cor;
  - kit de marca;
  - exportação para outros editores e legendas com transparência;
  - sincronização de áudio externo;
  - templates restantes e diarização opcional.
- **Fora do escopo:** LLM local (capítulos, títulos, sugestão de cortes curtos), edição colaborativa e nuvem.

## 2. Arquitetura

### 2.1 Repositório

```
autoedit-studio/
├── CLAUDE.md
├── .claude/                 # settings.json, agents/
├── docs/                    # ESPECIFICACAO, SPRINTS, PROGRESSO, DECISOES, BLOQUEIOS, adr/, sprints/, usuario/
├── apps/desktop/
│   ├── src/                 # React: components, features, player, timeline, store, i18n, styles
│   └── src-tauri/           # shell Tauri: comandos, eventos, protocolo de mídia, janela
├── crates/
│   ├── ae-core/             # tempo, modelo de dados, operações, comandos, mapa de tempo
│   ├── ae-store/            # SQLite, migrações, cache endereçado por conteúdo
│   ├── ae-tasks/            # gerenciador de tarefas
│   ├── ae-media/            # ffprobe, ffmpeg sidecar, proxy, Job Object
│   ├── ae-analysis/         # waveform, VAD, cenas, loudness, respiração
│   ├── ae-transcribe/       # whisper, gerenciador de modelos, alinhamento de palavras
│   ├── ae-cuts/             # motor de cortes, vícios, takes repetidos
│   ├── ae-subtitles/        # motor de legendas (nativo + wasm), templates, segmentação
│   ├── ae-audio/            # cadeia de áudio, DeepFilterNet, presets, ducking
│   ├── ae-effects/          # (v2) sound effects
│   ├── ae-export/           # grafo de renderização e validação
│   └── ae-cli/              # CLI headless (mesmo núcleo do app)
├── xtask/                   # doctor, verify, accept, fixtures
├── assets/                  # fonts (OFL + licenças), subtitle-templates (JSON), sfx (gerados), icons
├── tests/                   # e2e; fixtures geradas (vídeos grandes no .gitignore)
└── THIRD_PARTY.md
```

- Os crates `ae-*` não dependem do Tauri. O app e a CLI são camadas finas sobre o mesmo núcleo.
- Criar ou fundir crates é permitido, com ADR.

### 2.2 Processos

- **Processo do app (Tauri):** interface no WebView2 mais o núcleo Rust (Tokio).
- **Inferência dentro do processo:** whisper.cpp (`whisper-rs`), VAD e DeepFilterNet.
  - Os modelos são carregados sob demanda e liberados ao fim da tarefa.
  - Nunca há dois modelos pesados carregados ao mesmo tempo.
- **Processos externos:** `ffmpeg` e `ffprobe`, sempre chamados por `ae-media`.
  - Rodam dentro de um Job Object com kill-on-close.
  - O stderr é capturado e o erro é classificado.

### 2.3 Fluxo de dados

1. Importar.
2. `ffprobe` e classificação da mídia.
3. Proxy, miniaturas e análises, cada uma com cache próprio.
4. Os módulos geram **operações sugeridas**.
5. O usuário revisa: aceita, rejeita ou ajusta.
6. O mapa de tempo é derivado das operações aceitas.
7. Prévia: proxy com pulos e camada de legendas em WASM.
8. Exportação: grafo FFmpeg e camada de legendas nativa.
9. Validação.
10. Arquivo final.

## 3. Modelo de tempo

- **Tempo:** `Micros(i64)` para todo tempo, da mídia original e da saída. Aritmética inteira, sem `f64` em dados persistidos.
- **Frame rates e time bases:** `Rational { num: i64, den: i64 }`. As conversões têm arredondamento explícito (`floor_to_frame`, `round_to_frame`) e são cobertas por proptest.
- **VFR:**
  - detectado na importação (`r_frame_rate` diferente de `avg_frame_rate`, ou PTS irregulares);
  - o proxy é CFR e a exportação usa o PTS da fonte;
  - as operações continuam no tempo da fonte.
- **`start_time` diferente de zero e edit lists do MP4:** normalizados na importação. O offset fica gravado no `MediaAsset`.
- **Mapa de tempo (`TimeMap`):** função por partes da fonte para a saída, derivada dos cortes aceitos. Os testes cobrem:
  - monotonicidade;
  - ida e volta exata nos trechos mantidos;
  - duração de saída igual à soma dos trechos.
- **Emendas:**
  - o vídeo é cortado em limite de quadro da saída;
  - o áudio é cortado nos mesmos instantes, com precisão de amostra;
  - cada borda de áudio recebe um fade de 8 a 15 ms para não estalar, sem mudar a duração.

## 4. Modelo de dados

```rust
struct Project { id, name, schema_version, app_version, created_at, settings: ProjectSettings }

struct MediaAsset {
    id, original_path, fast_hash, probe: MediaInfo, offset: Micros,
    flags: MediaFlags,          // vfr, hdr (hlg | pq | dolby_vision), rotation, multi_audio, cloud_only
    voice_track: u32,
    proxy: Option<ProxyRef>,
}

struct AnalysisRecord { asset_id, kind: AnalysisKind, algo_version: u32, params_hash, cache_key, status }

struct Word {
    id, asset_id, text, start: Micros, end: Micros,
    confidence: f32, speaker: Option<u8>, is_filler: bool,
}

struct Operation {
    id, kind: OpKind, anchor: Anchor, range: SourceRange, params: serde_json::Value,
    origin: Origin,             // Auto { run_id, module } | Manual
    state: OpState,             // Suggested | Accepted | Rejected
    pinned: bool, confidence: Option<f32>, revision: u64,
}

enum Anchor { Source { asset_id, at: Micros }, Word { word_id }, Timeline { at: Micros } }

enum OpKind { Cut, CaptionBlock, CaptionStyle, AudioChain, Volume, Ducking, Sfx, Music, Overlay, Zoom, Reframe, Lut }

struct Command { id, revision, kind, payload, inverse, created_at }   // pilha global de desfazer
```

### Regras

- **Âncoras:**
  - legendas, sound effects ligados a palavras e zooms de ênfase usam `Word` ou `Source`. Acompanham o conteúdo e somem se o trecho for cortado;
  - música, B-roll, logo e vinhetas usam `Timeline`.
- **Blocos de legenda** são derivados das palavras que sobrevivem aos cortes. Um bloco editado à mão vira `Manual` e `pinned`, e não é mais recalculado.
- **Reprocessamento:**
  - substitui só operações `Auto` com `pinned = false` e estado `Suggested` ou `Accepted`;
  - uma `Rejected` é lembrada: a mesma região não é sugerida de novo pelo mesmo módulo.
- **Desfazer e refazer:**
  - pilha global de `Command` persistida no SQLite, que sobrevive a um reinício;
  - cada comando é uma transação;
  - o resultado de uma tarefa entra como comando, que também pode ser desfeito.
- **Concorrência:** cada tarefa registra a `revision` em que começou. Se o usuário editou a mesma região depois disso, o resultado entra como sugestão, sem sobrescrever.

### Ordem de renderização (fixa)

1. Cortes (mapa de tempo).
2. Transformações de vídeo: reenquadramento, zoom, LUT e cor.
3. Sobreposições da timeline: B-roll, logo.
4. Legendas.
5. Cadeia de áudio da voz.
6. Música e ducking.
7. Sound effects.
8. Loudness final e limitador.
9. Codificação.

## 5. Persistência e pastas

- **Projeto:** um arquivo SQLite (`*.autoedit`) em modo WAL, com `schema_version` e migrações.
  - O salvamento automático acontece a cada comando confirmado.
  - Depois de um travamento, reabrir aplica o WAL. Um teste automatizado mata o processo no meio da edição para provar isso.
  - Ao abrir, guarda backups rotativos (os 5 últimos).
- **Pastas** (pelas APIs de path do Tauri):
  - configuração em `%APPDATA%\ParecerEdit`;
  - cache, proxies, modelos e logs em `%LOCALAPPDATA%\ParecerEdit`;
  - projetos onde o usuário escolher (padrão: `Documentos\AutoEdit Studio`).
- **Cache endereçado por conteúdo:**
  - chave = BLAKE3(`fast_hash` ‖ tipo ‖ `algo_version` ‖ parâmetros);
  - `fast_hash` = BLAKE3 do tamanho, dos 4 MB iniciais, dos 4 MB finais e de 3 amostras de 1 MB do meio;
  - limite padrão de 20 GB (ajustável), limpeza LRU e botão "Limpar cache";
  - mudar a versão de um algoritmo invalida só o que ele produziu.
- **Mídia ausente** (arquivo movido): tela para reencontrar o arquivo pelo nome e pelo `fast_hash`.

## 6. Gerenciador de tarefas (`ae-tasks`)

- **Fila com prioridades:**
  1. análise inicial;
  2. transcrição;
  3. detecção de cortes;
  4. efeitos;
  5. prévia;
  6. renderização.

  Ação do usuário passa na frente de trabalho em segundo plano de prioridade menor sempre que possível.
- **Classes de recurso com semáforos:** `GpuHeavy` (1), `Encode` (1), `CpuHeavy` (metade dos núcleos), `Io` (4). Tarefas independentes rodam em paralelo dentro desses limites.
- **Cancelamento:**
  - cooperativo (`CancellationToken`), mais o encerramento do processo externo;
  - nunca deixa arquivo parcial: a escrita vai para um temporário e termina com rename atômico.
- **Feedback:** progresso, etapa, tempo decorrido e estimativa de término por `tauri::ipc::Channel`, e um log por tarefa.
- **Tarefas idempotentes:** ao reabrir um projeto, as interrompidas são retomadas aproveitando o cache.
- **Monitor de recursos:** RAM do processo e VRAM (quando disponível) registradas por tarefa, para os critérios de desempenho.

## 7. Comunicação frontend ↔ backend

- Comandos e eventos tipados, gerados com `tauri-specta`. O arquivo de bindings é versionado, e um teste falha se ele estiver desatualizado.
- Dados grandes (picos de waveform, miniaturas) trafegam como binário (`tauri::ipc::Response`), só para o trecho visível, nunca como JSON gigante.
- **Vídeo:**
  - servido por um protocolo próprio `stream://`, registrado com `register_asynchronous_uri_scheme_protocol`;
  - responde a requisições Range (206) e lê o arquivo em blocos;
  - nunca carrega o arquivo inteiro na memória.
- **Estado no frontend:** Zustand com seletores. O playhead e a timeline são atualizados via `requestAnimationFrame` direto no canvas, fora do ciclo de render do React.

## 8. Importação, proxy e análise

- **Importação:** arrastar e soltar, arquivo, pasta (recursiva, filtrando por extensão) e vários arquivos de uma vez. Detecta OneDrive e arquivos que só existem na nuvem, e avisa.
- **Sondagem:** `ffprobe -show_streams -show_format -of json` gera o `MediaInfo`. A classificação identifica:
  - VFR;
  - HDR (`color_transfer` igual a `arib-std-b67` ou `smpte2084`, e Dolby Vision);
  - rotação (display matrix);
  - várias faixas de áudio: o usuário escolhe a faixa de voz, e o padrão é a faixa com mais fala detectada;
  - sample rates diferentes.
- **Proxy (obrigatório):**
  - H.264 8 bits, altura 720 (ou 540 para fontes de 4K em máquinas fracas), CFR;
  - GOP de cerca de 0,5 s, sem B-frames;
  - AAC 48 kHz;
  - HDR passa por tone mapping para SDR BT.709 (zscale + tonemap, ou libplacebo);
  - codificador por hardware quando houver.
- **Miniaturas:** sprite por intervalo, para a timeline.
- **Waveform:** pirâmide de picos (mínimo e máximo) em várias resoluções, em binário, com cache.
- **Cenas:** filtro `scdet` do FFmpeg.
- **Loudness:** `ebur128` (integrado, LRA, true peak) na faixa de voz.
- **VAD:** Silero com parâmetros próprios para os cortes (limiar, duração mínima de fala e de silêncio, todos configuráveis). Não reutilize o VAD interno do whisper.cpp para cortes: ele junta pausas menores que 0,2 s.
- Cada análise é uma tarefa com cache próprio. Reabrir o projeto não recalcula nada.

## 9. Módulos v1

### 9.1 Cortes inteligentes (`ae-cuts`)

- **Entrada:** VAD, energia, palavras (quando houver) e cenas.
- **Saída:** operações `Cut` sugeridas, com confiança.

| Intensidade | Corta silêncios maiores que | Pausa mantida | Margem antes / depois da fala | Respirações |
|---|---|---|---|---|
| Suave | 1,0 s | 0,35 s | 120 / 180 ms | mantém |
| Equilibrado | 0,6 s | 0,25 s | 90 / 140 ms | atenua −12 dB |
| Dinâmico | 0,3 s | 0,12 s | 60 / 100 ms | atenua −15 dB (corte opcional) |
| Personalizado | todos os parâmetros editáveis | | | |

Os valores são iniciais. Calibre-os com as fixtures e registre ADR se mudar.

- **Respiração:** trecho sem fala de 150 a 800 ms, com energia entre o piso de ruído + 6 dB e o nível da fala − 15 dB, alta planicidade espectral e baixa harmonicidade. O padrão é **atenuar**, não cortar.
- **Takes repetidos:** duas frases próximas (janela de 20 s) com similaridade de palavras ≥ 0,6, sendo a primeira interrompida. O sistema sugere cortar o take anterior e manter o último.
- **Vícios de linguagem (PT-BR):**
  - lista inicial: "é/éé", "hã", "hum", "ahn", "tipo", "né", "então", "assim", "sabe", "tá", "aí";
  - as palavras ambíguas ("então", "assim", "tipo") só contam quando isoladas por pausas ou repetidas;
  - o Whisper costuma omitir hesitações. Use um prompt inicial com hesitações para induzi-lo a transcrevê-las, e trate como candidato a vício todo trecho onde o VAD detectou fala sem palavra transcrita.
- **Prévia:** lista de cortes navegável, regiões marcadas na timeline e reprodução com pulos.
- Tudo é sugestão até ser aceito, e existe "Aceitar todos". Ajustar uma borda à mão torna a operação `Manual` e `pinned`.

### 9.2 Transcrição (`ae-transcribe`)

- whisper.cpp via `whisper-rs`, idioma padrão `pt`, com o VAD do whisper.cpp ligado durante a transcrição.
- **Modelo por perfil de hardware** (definido pelo `doctor`, alterável nas configurações):
  - GPU com 6 GB de VRAM ou mais: `large-v3-turbo` quantizado (q5_0);
  - GPU menor ou CPU forte (8 núcleos ou mais): `medium` ou `small` quantizado;
  - CPU comum: `small` quantizado, oferecendo `large-v3-turbo` como "mais preciso, mais lento".
- **Gerenciador de modelos:**
  - manifesto JSON com nome, URL, SHA-256, tamanho, licença e RAM/VRAM mínimas;
  - download com retomada e verificação;
  - importação manual de arquivo (modo offline);
  - remoção de modelos.
- O glossário (do projeto e do kit de marca) vai no prompt inicial.
- **Tempo de cada palavra:**
  - timestamps por token, mais o DTW do whisper.cpp quando houver preset para o modelo;
  - refinamento do início e do fim por energia (onset), dentro de ±150 ms;
  - meta: erro mediano ≤ 80 ms.
- **Confiança por palavra** (probabilidade dos tokens). As palavras abaixo do limiar entram na fila de revisão.

### 9.3 Edição pelo texto

- Painel de transcrição sincronizado com o player: a palavra atual fica destacada, e um clique leva o player até ela.
- Selecionar e apagar palavras cria operações `Cut` ancoradas nelas (`Manual`). Restaurar desfaz.
- Vícios e takes repetidos aparecem marcados, com ação de um clique.
- Buscar e substituir corrige o texto da legenda sem mexer nos cortes.

### 9.4 Legendas (`ae-subtitles`)

- **Motor único**, compilado para nativo (exportação) e WASM (prévia no Canvas): mesmo layout, mesma quebra de linha, mesma animação, mesma rasterização.
- **Template:** JSON versionado, com schema e estas propriedades:
  - família, peso e tamanho da fonte (relativo à altura do quadro);
  - cor, contorno, sombra e fundo (caixa, pílula ou nenhum);
  - alinhamento e posição, respeitando a área segura;
  - animação de entrada e de saída (fade, pop, slide, typewriter, palavra a palavra);
  - destaque de palavra (cor, escala ou fundo);
  - caixa do texto (normal ou MAIÚSCULAS);
  - palavras por bloco, caracteres por linha e duração mínima e máxima.
- **Segmentação PT-BR:**
  - estilo tradicional: até 42 caracteres por linha, até 2 linhas, cerca de 17 caracteres por segundo e duração mínima de 1 s;
  - estilo dinâmico: 1 a 4 palavras por bloco;
  - nunca quebrar entre um artigo, preposição ou conjunção e a palavra seguinte;
  - os blocos são recalculados quando os cortes mudam, exceto os fixados.
- **Templates da v1:** Minimalista, Podcast, Social Media, Highlight, Cinematográfico e Institucional. A galeria é renderizada pelo próprio motor.
- **Fontes:**
  - importação de TTF e OTF, com aviso de licença;
  - emojis por fonte colorida de licença livre (Noto Color Emoji, OFL) quando o motor suportar. Se não suportar, registre a limitação.
- **Edição:** cada bloco pode ser editado individualmente (texto, tempo, estilo pontual). A sobreposição das áreas seguras de TikTok, Reels e Shorts pode ser ligada e desligada.
- **Exportação:**
  - a camada RGBA renderizada pelo motor é sobreposta no FFmpeg (a estratégia, pipe rawvideo ou segmentos com alfa, sai do spike P2);
  - SRT, VTT e ASS saem como arquivos à parte.

### 9.5 Áudio essencial (`ae-audio`)

- **Cadeia da voz:**
  1. passa-altas em 80 Hz;
  2. DeepFilterNet (a intensidade controla o limite de atenuação);
  3. EQ do preset;
  4. compressor;
  5. normalização de loudness em **duas passagens** (medir e depois aplicar de forma linear);
  6. limitador com true peak em −1 dBTP.
- **Presets:** Voz natural, Podcast (−16 LUFS), Entrevista, Institucional e Cinematográfico. Para redes sociais, o alvo é −14 LUFS. O processamento é leve por padrão.
- Comparação antes/depois (bypass) e medidor de LUFS.
- Volume independente para voz, música e efeitos (música e efeitos entram na v2).

### 9.6 Receitas e lote

- **Receita:** conjunto salvo de módulos, parâmetros, template, preset de áudio e preset de exportação. É aplicada com um clique a um arquivo ou a uma pasta.
- **Lote:** fila de arquivos processados sem interação, com relatório por arquivo. A falha de um não interrompe os outros.

### 9.7 Exportação (`ae-export`)

- **Presets:** Original, 1080p, 4K, Vertical 1080×1920 e Teste rápido (540p). Opções de FPS (original ou escolhido), qualidade (CQ/CRF) ou bitrate, e pasta de destino.
- **Codificadores, por prioridade:**
  1. NVENC, QSV ou AMF;
  2. Media Foundation (`h264_mf`);
  3. OpenH264, se o build tiver;
  4. o FFmpeg do próprio usuário (opção "usar meu FFmpeg", que permite libx264 e libx265).

  HEVC usa os equivalentes de hardware. O áudio é AAC, pelo codificador nativo do FFmpeg.
- O grafo é montado a partir do mapa de tempo e da ordem de renderização, e é sempre gravado em arquivo (nunca na linha de comando).
- A escrita vai para um arquivo temporário e termina com rename. Nunca sobrescreve uma fonte.
- **Validação antes de anunciar sucesso:**
  - ffprobe confere os streams esperados, a duração (esperada ± 1 quadro), a resolução e o fps;
  - 5 pontos do arquivo são decodificados;
  - o loudness medido fica a ±0,5 LU do alvo.

  Se algo falhar, aparece um erro claro e o arquivo é marcado como inválido.

## 10. Módulos v2

Resumo. Cada sprint da v2 começa com um ADR que detalha seu módulo.

- **Sound effects (`ae-effects`):**
  - biblioteca por categoria: Whoosh, Impact, Pop, Click, Glitch, Riser, Bass Hit, Transition, Cinematic e Ambient;
  - o padrão é gerado proceduralmente (síntese própria, sem problema de licença), mais importação do usuário com a licença registrada. Tudo normalizado em loudness;
  - gatilhos confiáveis: mudança de cena, entrada de legenda e palavra destacada;
  - regras:
    - orçamento de efeitos por minuto em cada intensidade;
    - intervalo mínimo entre efeitos;
    - nunca o mesmo arquivo duas vezes seguidas;
    - nenhum efeito por cima de fala importante (vai na pausa ou sob ducking);
  - modos Automático, Sugestões e Manual;
  - cada efeito tem nome, categoria, arquivo, duração, volume, posição, entrada e saída.
- **Música e ducking:** faixa de música, com ducking calculado a partir do VAD como envelope de volume editável. Detecção de batida para alinhar cortes é opcional.
- **Timeline multipista:**
  - várias faixas de vídeo (B-roll, logo, sobreposições ancoradas na timeline), mais áudio original, música, efeitos e legendas;
  - mover, aparar e excluir em todas as faixas.
- **Reenquadramento e zoom:**
  - detecção de rosto com um modelo ONNX leve (por exemplo YuNet) via `ort` em CPU, com suavização One Euro;
  - formatos 9:16, 1:1 e 4:5;
  - zoom de ênfase nas palavras destacadas, respeitando a resolução disponível.
- **Cor:** LUT `.cube` (`lut3d`), mais exposição, contraste e saturação.
- **Kit de marca:** fontes, cores, logo, vinhetas de abertura e encerramento, templates e glossário por cliente.
- **Interoperabilidade:** FCPXML, EDL e XML do Premiere, e legendas como vídeo com alfa (ProRes 4444).
- **Sincronização de áudio externo** (lapela, gravador) por correlação cruzada.
- **Templates restantes:** Documentário, Kinetic Typography e Dinâmico.
- **Diarização opcional** (por exemplo sherpa-onnx), com uma cor por locutor.

## 11. Interface

- **Layout:**
  - sidebar esquerda: Início, Projetos, Biblioteca de mídia, Templates, Receitas, Sound Effects (v2), Histórico e Configurações;
  - área central: importação, player, informações do material, timeline e resultados;
  - painel direito: ferramentas, parâmetros, intensidade e referências visuais;
  - barra superior: nome do projeto, status de salvamento, desfazer, refazer, configurações do projeto e exportar.
- **Botões de módulo:** [CORTES] [LEGENDAS] [ÁUDIO], mais [SOUND EFFECTS] na v2. Cada um mostra seu estado: não analisado, analisando, sugestões prontas ou aplicado.
- **Fila de revisão:** lista das decisões incertas (cortes no limite, palavras com baixa confiança, vícios, takes e, na v2, efeitos sugeridos). Teclas: aceitar `A`, rejeitar `R`, próximo `↓`.
- **Tokens visuais:**
  - fundo `#0E0F11`;
  - superfícies `#16181C` e `#1D2025`;
  - bordas `#2A2E35`;
  - texto `#E7E9EE` e `#8B919C`;
  - uma única cor de destaque, escolhida na Fase 0;
  - tipografia Inter (interface) e JetBrains Mono (timecode), ambas OFL;
  - ícones Lucide;
  - animações de até 150 ms;
  - sem gradientes decorativos e sem sombras pesadas.
- **Atalhos:**
  - Espaço, J/K/L, I/O;
  - ←/→ (um quadro) e Shift+←/→ (1 s);
  - Delete;
  - Ctrl+Z, e Ctrl+Shift+Z ou Ctrl+Y;
  - Ctrl+K (paleta de comandos) e Ctrl+E (exportar);
  - +/− (zoom da timeline);
  - A/R (fila de revisão).
- **Estados:** toda tela tem estado vazio, carregando, erro e sucesso. Toda tarefa mostra progresso, etapa, tempo decorrido e botão de cancelar.
- **Timeline:** Canvas 2D com virtualização (WebGL só se a medição mostrar necessidade). Waveform e miniaturas carregadas por tile.
- **i18n** desde o primeiro componente: PT-BR, com a estrutura pronta para inglês.

## 12. Desempenho — metas iniciais

As metas são medidas pelo `cargo xtask accept` na máquina de desenvolvimento, cujo perfil o `doctor` registra. Se o hardware não alcançar uma meta, registre a medição real e ajuste por ADR.

| Item | Meta |
|---|---|
| Abrir e sondar qualquer arquivo | < 2 s |
| Proxy de 10 min em 1080p | ≤ 0,5× a duração com encoder de hardware; ≤ 1,5× só com CPU |
| Análise inicial de 10 min (waveform, VAD, cenas, loudness) | ≤ 60 s |
| Transcrição de 10 min | GPU ≤ 2 min; CPU (modelo small) ≤ 10 min |
| RAM do app ocioso / processando (sem contar o modelo) | < 300 MB / < 1,5 GB |
| Interface durante tarefas | nenhuma long task > 50 ms na thread principal; rolagem da timeline a 60 fps num projeto de 2 h |
| Exportação de 10 min em 1080p com cortes e legendas | ≤ 1× a duração com encoder de hardware |

## 13. Testes e fixtures

- **Testes automatizados:**
  - unitários em todos os crates;
  - proptest no modelo de tempo, no mapa de tempo, na pilha de desfazer e nas regras de densidade;
  - snapshots (`insta`) das listas de corte e da segmentação de legendas;
  - exportações de referência: duração, streams e quadros amostrados (hash ou SSIM, com tolerância);
  - frontend: Vitest (lógica e componentes) e Playwright no build web com IPC simulado (fluxos principais e desempenho da thread principal);
  - testes ponta a ponta pela CLI sobre as fixtures.
- **Fixtures sintéticas com gabarito** (`cargo xtask fixtures`):
  - fala pt-BR gerada pelo TTS do Windows (System.Speech, ou Windows.Media.SpeechSynthesis com metadados de fronteira de palavra). O texto e o tempo de cada palavra são conhecidos e servem de gabarito para o WER e para o alinhamento;
  - silêncios de duração conhecida (gabarito dos cortes), respirações simuladas (ruído filtrado), hesitações inseridas e um take repetido;
  - variantes: ruído de fundo (SNR de 10 dB), VFR, HDR HLG 10 bits, rotação de 90°, duas faixas de áudio, 4K, 2 h (gerada só no teste de estabilidade) e uma pasta com acento e espaço (`ação e vídeos/`);
  - se não houver voz pt-BR, registre um bloqueio e use as amostras reais informadas na Fase 0.
- **Amostras reais do usuário** (se houver): ficam fora do git e entram nas métricas como conjunto separado. As métricas com TTS são otimistas, e o relatório deve dizer isso.
- **CI:** GitHub Actions em `windows-latest` (se houver remoto), rodando `cargo xtask verify`.

## 14. Licenças e distribuição

- **FFmpeg para distribuição:** build LGPL (sem x264 e x265), com os codificadores do sistema e de hardware, mais a opção "usar meu FFmpeg".
- **Patentes** de H.264, HEVC e AAC: registre como risco em `THIRD_PARTY.md`, recomendando consulta jurídica antes de vender.
- **Componentes:** whisper.cpp (MIT), Silero VAD (MIT), DeepFilterNet (MIT/Apache-2.0), fontes OFL, ícones Lucide (ISC).
- Toda dependência e todo asset aparecem com a licença em `THIRD_PARTY.md`. O `verify` roda `cargo deny` e a checagem de licenças do npm.
- **Modelos:** baixados no primeiro uso (não vão no instalador), com SHA-256. Há um pacote offline opcional.
- **Instalador:** NSIS do Tauri, com o bootstrapper do WebView2. O atualizador é assinado, com a chave privada fora do repositório.
- **Assinatura de código do Windows:** depende de um certificado, então é bloqueio humano. Registre em `BLOQUEIOS.md`.

## 15. Fontes confiáveis para download

- **Registros de pacotes:** crates.io e registry.npmjs.org.
- **GitHub, repositórios oficiais:** ggml-org/whisper.cpp, snakers4/silero-vad, Rikorose/DeepFilterNet, google/fonts, notofonts, BtbN/FFmpeg-Builds e opencv/opencv_zoo.
- **Hugging Face:** ggerganov/whisper.cpp e ggml-org.

Qualquer outra fonte exige um ADR justificando.
