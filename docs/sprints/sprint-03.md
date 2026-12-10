# Sprint 3 — Transcrição e edição pelo texto

- **Período:** 2026-12-10
- **Branch:** `sprint/03-transcricao-edicao-texto`
- **Resultado:** em andamento.

## O que foi feito

Pela ordem das entregas de `docs/SPRINTS.md`:

1. **Gerenciador de modelos** (`ae-transcribe/src/models.rs`): manifesto com URL, SHA-256, tamanho, licença, memória mínima e preset de alinhamento de cada modelo; download que continua de onde parou, retoma sozinho uma conexão que cai e só instala o arquivo depois de conferir tamanho e SHA-256; importação de um arquivo que o usuário já tem, com as mesmas conferências; remoção; escolha do modelo pelo perfil de hardware (memória e placa de vídeo dedicada lidas do sistema). Na interface, em Configurações.
2. **Transcrição** (`ae-transcribe/src/transcript.rs`): só os trechos em que o detector ouviu fala vão para o modelo, em janelas de até 28 s, lidas enquanto o FFmpeg decodifica; no prompt, hesitações escritas e o glossário do projeto; o tempo de cada palavra vem do alinhamento do modelo (DTW) e é ajustado à fala detectada; a confiança vem da probabilidade dos tokens; o resultado fica no cache e entra no projeto como um comando, que pode ser desfeito.
3. **Painel de transcrição** sincronizado com o player: a palavra que está tocando fica marcada; um clique leva o player até ela.
4. **Edição pelo texto:** selecionar e apagar palavras corta o vídeo onde elas estão; restaurar desfaz; um clique duplo corrige uma palavra sem mexer nos cortes.
5. **Vícios de linguagem e takes repetidos** (`ae-cuts/src/speech.rs`), como sugestões de corte, com ação de um clique no painel.
6. **Fila de revisão:** cortes de silêncio no limite, vícios, takes e palavras com baixa confiança, com `A`, `R` e as setas.
7. **Buscar e substituir** no texto, sem mexer nos cortes.
8. **CLI:** `ae process --transcribe`, `ae models` e `ae transcript`.
9. **Faixa de voz:** numa mídia com várias faixas de áudio, o detector de fala roda em cada faixa (cada resultado no cache, como qualquer análise) e a faixa com mais fala vira a voz, antes do proxy e das análises. A escolha fica no projeto (detectada ou do usuário) e pode ser trocada no painel de informações; a CLI faz o mesmo antes de analisar.

Antes das entregas, os oito apontamentos da auditoria da Sprint 2 (seção "Auditoria" de `docs/sprints/sprint-02.md`).

## Resultados

(preenchido ao fim da sprint)

<!-- arquivos:inicio -->
| Área | Arquivos |
|---|---|
| `(raiz)` | 2 |
| `apps/desktop` | 37 |
| `crates/ae-analysis` | 5 |
| `crates/ae-cli` | 2 |
| `crates/ae-core` | 4 |
| `crates/ae-cuts` | 7 |
| `crates/ae-export` | 1 |
| `crates/ae-store` | 6 |
| `crates/ae-tasks` | 1 |
| `crates/ae-transcribe` | 9 |
| `docs` | 8 |
| `xtask` | 5 |

87 arquivos em relação ao `main`.
<!-- arquivos:fim -->

<!-- metricas:inicio -->
(gerado por `python -I logs/report_s3.py` depois de um `accept --sprint 3` limpo)
<!-- metricas:fim -->

<!-- passos:inicio -->
(gerado por `python -I logs/report_s3.py` depois de um `accept --sprint 3` limpo)
<!-- passos:fim -->

## Critérios de aceite

## Auditoria

Ainda não feita.

## Problemas encontrados

## Pendências
