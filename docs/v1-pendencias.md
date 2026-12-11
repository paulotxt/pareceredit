# Pendências da v1

Classificação de toda pendência registrada nos relatórios das Sprints 0 a 5 e em `BLOQUEIOS.md`, para o critério S6-A5: a v1 não tem bloqueio técnico aberto, só bloqueios humanos. O `cargo xtask accept --sprint 6` lê a tabela abaixo. A regra está no ADR 0016, item 22.

- **Tipo:**
  - `humano`: depende de uma pessoa (autorização, compra, decisão, arquivo ou computador que o agente não tem);
  - `técnico`: o agente resolve.
- **Situação:**
  - `resolvido`: feito, com a referência;
  - `limite aceito`: comportamento conhecido e documentado num ADR, que não impede a v1;
  - `aberto`: falta fazer.

Uma linha `técnico` com situação `aberto` reprova o S6-A5.

<!-- pendencias:inicio -->
| ID | Origem | Pendência | Tipo | Situação | Referência |
|---|---|---|---|---|---|
| B1 | Fase 0 | Arquivo Figma "MCP Apps for Claude", parte da identidade visual | humano | aberto | BLOQUEIOS.md |
| B2 | Fase 0 | Licença do SnowUI para uso em produto vendido | humano | aberto | BLOQUEIOS.md |
| B3 | Sprint 6 | Certificado de assinatura de código do Windows | humano | aberto | BLOQUEIOS.md |
| B4 | Sprint 5 | Download do modelo DeepFilterNet | humano | resolvido | BLOQUEIOS.md, ADR 0015 |
| B5 | Sprint 6 | Download do FFmpeg LGPL para o instalador | humano | aberto | BLOQUEIOS.md |
| B6 | Sprint 6 | Chave de assinatura do atualizador | humano | aberto | BLOQUEIOS.md, docs/distribuicao.md |
| P01 | Sprints 0 a 5 | CI do GitHub Actions nunca conferido; falha no `cargo test` desde a Sprint 2 | técnico | resolvido | ADR 0016, item 23; CI verde na execução 48738287402 (c26b913) |
| P02 | Sprint 0 | Medições adiadas (prévia com trechos curtos, grafo de cortes em 2 h, WER real, legendas em 4K) | técnico | resolvido | Sprints 2, 3 e 4 |
| P03 | Sprints 0 e 1 | Restos no primeiro computador: `C:\dev\pvk` e dados de execuções do accept anteriores ao isolamento | humano | aberto | Relatórios das Sprints 0 e 1 (fora da pasta do projeto) |
| P04 | Sprint 1 | Long tasks medidas no Playwright com IPC simulado, sem o custo do vídeo no player | técnico | limite aceito | ADR 0010 |
| P05 | Sprint 1 | RAM ociosa medida no build de debug | técnico | limite aceito | Relatório da Sprint 1; ADR 0016, item 22 |
| P06 | Sprints 1 e 2 | Medidas de desempenho com fontes sintéticas | técnico | limite aceito | Amostras reais desde a Sprint 3 (ADR 0013); 2 h e 4K no S6 |
| P07 | Sprints 1 e 2 | O app não foi usado à mão; arrastar, diálogos e atalhos têm só testes de componente | humano | aberto | Teste de aceitação manual recomendado antes de distribuir |
| P08 | Sprint 1 | Duração de MKV e WebM sem duração por stream | técnico | resolvido | `ae-media/src/probe.rs` lê a tag `DURATION` |
| P09 | Sprint 1 | Testes Rust deixam pastas em `%TEMP%` | técnico | resolvido | Os testes apagam a pasta ao fim; só sobra quando um teste falha |
| P10 | Sprints 1 a 4 | Templates, Receitas e Histórico com telas vazias, e telas sem feature flag | técnico | resolvido | Telas completas nas Sprints 4 e 5 |
| P11 | Sprint 1 | A métrica de dados não mede o que o app grava em `%TEMP%` | técnico | limite aceito | Relatório da Sprint 1; ADR 0016, item 22 |
| P12 | Sprint 1 | A CLI não recebia pastas no `import` | técnico | resolvido | `expand_media_paths`, compartilhado com o app |
| P13 | Sprint 2 | Apontamentos da auditoria que abriram a Sprint 3 | técnico | resolvido | Relatório da Sprint 3 |
| P14 | Sprint 2 | Com ruído forte, o detector larga a fala cedo e não acha respirações | técnico | limite aceito | ADR 0011 |
| P15 | Sprint 2 | Uma sugestão maior trazia de volta uma região rejeitada (modo personalizado) | técnico | resolvido | `ae-cuts/src/reprocess.rs`: a sugestão volta só em pedaços em volta da região |
| P16 | Sprint 2 | Amostra pequena do S2-A1 no Suave | técnico | limite aceito | ADR 0012, item 9 |
| P17 | Sprint 2 | Retomada de análise interrompida não exercitada pela sonda do app | técnico | limite aceito | Relatório da Sprint 2; ADR 0016, item 22 |
| P18 | Sprint 2 | Prévia meio quadro adiantada por pulo; prévia e exportação podem diferir em um quadro por corte | técnico | limite aceito | ADR 0012, item 15 e consequências |
| P19 | Sprint 2 | A prévia não aplica a atenuação das respirações | técnico | limite aceito | Relatório da Sprint 2; ADR 0016, item 22 |
| P20 | Sprint 2 | Escolha da faixa de voz em mídia com várias faixas | técnico | resolvido | Sprint 3 (`VoiceChoice`) |
| P21 | Sprint 2 | Cenas detectadas e não usadas | técnico | limite aceito | ADR 0012, consequências; ADR 0016, item 22 |
| P22 | Sprint 2 | Desfazer é global, entre mídias | técnico | limite aceito | ADR 0012, itens 1 e 2; ADR 0016, item 22 |
| P23 | Sprint 2 | Monitor de RAM e VRAM por tarefa e log por tarefa (§6) | técnico | resolvido | ADR 0016, item 21 (VRAM não registrada, com o motivo) |
| P24 | Sprint 2 | Takes repetidos e vícios de linguagem | técnico | resolvido | Sprint 3 |
| P25 | Sprint 3 | Métrica com amostras reais não rodou no segundo computador | humano | aberto | `config-local/amostras-reais.txt` ficou no primeiro computador |
| P26 | Sprint 3 | Tempos das palavras calibrados em voz sintética | técnico | limite aceito | ADR 0013 |
| P27 | Sprint 3 | Fixture de vícios com só 2 vícios | técnico | limite aceito | Relatório da Sprint 3; ADR 0016, item 22 |
| P28 | Sprints 3 a 5 | Metas de desempenho medidas em um computador só | humano | aberto | Rodar `cargo xtask accept` no outro computador |
| P29 | Sprint 3 | Motivo da fila de revisão sem checagem de tipo no i18n | técnico | resolvido | O `as never` saiu da `ReviewQueue` |
| P30 | Sprint 4 | Emoji sem a fonte Noto Color Emoji | humano | limite aceito | Escolha do usuário, ADR 0014, item 10 |
| P31 | Sprint 4 | Bordas de bloco de legenda não arrastáveis | técnico | limite aceito | ADR 0014, item 36 |
| P32 | Sprint 4 | Animação contínua na medida do S4-A4 | técnico | resolvido | Passada com pop na Sprint 5 |
| P33 | Sprint 4 | Nomes dos templates sem i18n | técnico | resolvido | `templateLabel` usa `captions.templates.<id>` |
| P34 | Sprint 4 | Queda isolada do S4-A4 (94,4%) | técnico | limite aceito | Relatório da Sprint 4; ADR 0016, item 22 |
| P35 | Sprint 5 | Aceitar ou recusar o critério proposto para o S5-A2 | humano | aberto | ADR 0015, item 37 |
| P36 | Sprint 5 | Tamanho do cache da voz | técnico | resolvido | ADR 0016, item 19 |
| P37 | Sprint 5 | Voz tratada atravessando cortes sem teste de interface | técnico | resolvido | ADR 0016, item 20 |
| P38 | Sprint 5 | Glossário ilegível ignorado | técnico | resolvido | ADR 0016, item 17 |
| P39 | Sprint 5 | Erro do lote sem código, só em inglês | técnico | resolvido | ADR 0016, item 17 |
<!-- pendencias:fim -->
