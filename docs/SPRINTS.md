# Plano de sprints

## Regras gerais (valem para todas as sprints)

- Toda sprint termina com algo **exportável**, com `cargo xtask verify` e `cargo xtask accept --sprint NN` terminando em exit code 0.
- Os critérios marcados **[M]** são medidos pelo `accept` e gravados em `docs/sprints/sprint-NN-metricas.json`. Os demais são verificados por testes automatizados citados no relatório da sprint.
- Uma sprint da v2 só começa se a Fase 0 escolheu o escopo v1 + v2.

### Critérios comuns a toda sprint

- **C1:** o `verify` completo passa: fmt, clippy com `-D warnings`, testes Rust, lint, typecheck e testes do frontend, e `cargo deny`.
- **C2:** o código de produção não tem `todo!()`, `unimplemented!()`, `TODO` sem ADR, dado falso nem botão sem ação. O auditor faz essa busca.
- **C3:** os originais ficam intocados: o hash das fixtures é o mesmo antes e depois do `accept`.
- **C4:** o relatório `docs/sprints/sprint-NN.md` está completo e o `PROGRESSO.md` está atualizado.
- **C5:** todo texto novo da interface passa pelo i18n.

---

## Sprint 0 — Fundação e provas técnicas

**Objetivo:** preparar o ambiente e o esqueleto do repositório, e eliminar os riscos técnicos antes de construir em cima deles.

**Entregas:**

1. Workspace Cargo com os crates da `ESPECIFICACAO` §2.1 (vazios, mas compilando).
2. App Tauri 2 com React, Vite, TypeScript, Tailwind, shadcn/ui, Zustand e i18n, com o `tauri-specta` gerando os bindings.
3. `xtask` com `doctor`, `verify`, `accept` e `fixtures`. Configurações de ferramentas: `.gitignore`, `rustfmt.toml`, `clippy.toml`, `deny.toml`, ESLint, Prettier, Vitest e Playwright.
4. CI no GitHub Actions, se houver remoto.
5. Gerador de fixtures sintéticas com gabarito (`ESPECIFICACAO` §13).
6. ADRs iniciais: 0001 (stack e versões fixadas), 0002 (modelo de tempo) e 0003 (estrutura de crates).
7. Provas técnicas. Cada uma vira um ADR com o resultado e a decisão. Se uma falhar, adote o plano B indicado e registre.

| Prova | O que testar | Plano B |
|---|---|---|
| **P1 — Prévia com pulos** | Proxy servido por `stream://` com suporte a Range. Reproduzir uma lista de 50 cortes com dois `<video>` que se revezam, `requestVideoFrameCallback` e fades no Web Audio. | Gerar uma prévia rápida em baixa resolução já cortada. |
| **P2 — Motor de legendas nativo + WASM** | Renderizar o mesmo bloco nos dois alvos, medir a diferença de pixels e o tempo por quadro. Testar a estratégia de sobreposição na exportação (pipe rawvideo ou segmentos com alfa). | Prévia em Canvas 2D a partir do layout calculado pelo motor (display list), aceitando diferença de antialiasing. |
| **P3 — Transcrição** | `whisper-rs` com Vulkan (ou CPU) transcrevendo a fixture de fala numa pasta com acento, recebendo PCM e nunca um caminho. Medir WER e tempo. Verificar se os bindings expõem o VAD e o DTW do whisper.cpp. | — |
| **P4 — FFmpeg externo** | Progresso por `-progress pipe:1`, cancelamento, Job Object (matar o app de teste e confirmar que o ffmpeg morre junto), classificação do stderr. | — |
| **P5 — Exportação com 300 cortes** | Grafo em arquivo, cortes alinhados a quadro, fades de áudio, duração correta. | — |

**Critérios de aceite:**

- **S0-A1:** `cargo xtask doctor` imprime o perfil completo de ambiente e hardware e o grava em `docs/ambiente.md`.
- **S0-A2:** o app abre uma janela com o layout base e textos vindos do i18n, e `pnpm tauri build` gera o executável (debug é aceitável).
- **S0-A3:** os bindings TypeScript são gerados, e um teste falha se estiverem desatualizados.
- **S0-A4 [M] (P1):** o atraso do pulo é de até 1 quadro em pelo menos 95% dos 50 cortes, medido por `requestVideoFrameCallback`.
- **S0-A5 [M] (P2):** a diferença de pixels entre nativo e WASM é de até 0,5%, e o WASM renderiza um bloco em até 8 ms por quadro 1080p.
- **S0-A6 [M] (P3):** WER de até 10% na fixture TTS, sem nenhum erro com caminho acentuado.
- **S0-A7 [M] (P4):** o cancelamento encerra o ffmpeg em até 1 s, e o ffmpeg não sobrevive à morte do processo pai (20 de 20 tentativas).
- **S0-A8 [M] (P5):** a duração exportada é a esperada ± 1 quadro, sem descontinuidade de amostra acima do limiar nas emendas.
- **S0-A9:** ADRs 0001 a 0008 escritos (stack, tempo, crates e P1 a P5).

---

## Sprint 1 — Esqueleto ponta a ponta

**Objetivo:** importar, ver e exportar, ainda sem edição. Prova a espinha dorsal do app.

**Entregas:**

1. Layout completo (sidebar, área central, painel direito, barra superior), tela inicial e tela de projetos.
2. Projetos: criar, abrir e salvar, em SQLite com migrações e backups.
3. Importação: arrastar e soltar, arquivo, pasta e vários arquivos.
4. ffprobe e classificação da mídia: VFR, HDR, rotação, várias faixas de áudio, OneDrive.
5. Geração de proxy com tone mapping, progresso e cancelamento.
6. Miniaturas.
7. Player com o protocolo `stream://` e painel de informações do material.
8. Exportação sem edição, com validação.
9. Gerenciador de tarefas básico: fila, prioridade, cancelamento e eventos.
10. Logs em arquivo e o botão "Exportar diagnóstico".

**Critérios de aceite:**

- **S1-A1 [M]:** todas as fixtures (normal, VFR, HDR, rotação, duas faixas, 4K, pasta com acento) importam sem erro e são classificadas como no gabarito.
- **S1-A2 [M]:** o proxy da fixture HDR tem luminância média a ±10% da referência SDR do gabarito, ou seja, não sai "lavado".
- **S1-A3 [M]:** abrir e sondar leva menos de 2 s por arquivo, e o proxy de 10 min fica dentro da meta da §12.
- **S1-A4 [M]:** a exportação sem edição passa na validação (streams, duração ± 1 quadro, 5 pontos decodificados).
- **S1-A5 [M]:** RAM ociosa abaixo de 300 MB, e nenhuma long task acima de 50 ms na thread principal durante a geração de proxy (medido no Playwright).
- **S1-A6:** fechar e reabrir o projeto restaura tudo, e matar o processo durante a importação e reabrir não corrompe o projeto (teste).

---

## Sprint 2 — Análise, cortes e timeline básica

**Objetivo:** primeira automação de verdade, já com a arquitetura não destrutiva completa.

**Entregas:**

1. Análises com cache endereçado por conteúdo: waveform em pirâmide, VAD, cenas, loudness e respiração.
2. Gerenciador de tarefas completo: classes de recurso, paralelismo e retomada.
3. Motor de cortes com 3 intensidades e o modo personalizado, margens, fades e atenuação de respiração.
4. Operações sugeridas, aceitas e rejeitadas, com fixação dos ajustes manuais.
5. Mapa de tempo.
6. Pilha global de desfazer e refazer, persistida.
7. Timeline em Canvas: vídeo, waveform, regiões de corte, playhead, zoom e arraste de bordas.
8. Prévia com pulos.
9. Botão [CORTES] com estados.
10. Exportação com cortes.
11. CLI: `ae process --cuts <intensidade>`.

**Critérios de aceite:**

- **S2-A1 [M]:** na fixture com silêncios de gabarito, pelo menos 95% das bordas detectadas ficam a até 50 ms do gabarito, em cada intensidade.
- **S2-A2 [M]:** nenhum corte invade a fala por mais de 30 ms (comparado às palavras do gabarito).
- **S2-A3:** trocar a intensidade depois de 5 ajustes manuais preserva 100% deles, e cortes rejeitados não voltam (teste).
- **S2-A4:** proptest com 200 sequências aleatórias de comandos: desfazer tudo volta ao estado inicial byte a byte, e refazer tudo volta ao estado final.
- **S2-A5 [M]:** reabrir o projeto não recalcula nenhuma análise (100% de acerto no cache), e mudar o `algo_version` de uma análise invalida só ela.
- **S2-A6 [M]:** na exportação com cortes, a duração é a soma dos trechos ± 1 quadro, sem estalos nas emendas.
- **S2-A7 [M]:** a análise inicial de 10 min fica dentro da meta, e a timeline roda a 60 fps num projeto de 2 h (Playwright com dados simulados).

---

## Sprint 3 — Transcrição e edição pelo texto

**Entregas:**

1. Gerenciador de modelos: manifesto, download com retomada e SHA-256, importação offline e seleção por perfil de hardware.
2. Transcrição com VAD, glossário, timestamps de palavra refinados e confiança.
3. Painel de transcrição sincronizado com o player.
4. Edição pelo texto: apagar palavras corta o vídeo.
5. Detecção de vícios de linguagem e de takes repetidos.
6. Fila de revisão: cortes no limite, palavras com baixa confiança, vícios e takes.
7. Buscar e substituir.
8. CLI: `ae process --transcribe`.

**Critérios de aceite:**

- **S3-A1 [M]:** WER de até 10% na fixture TTS. Nas amostras reais, se houver, reporte o WER sem meta fixa.
- **S3-A2 [M]:** erro mediano de início de palavra de até 80 ms contra o gabarito do TTS.
- **S3-A3:** apagar N palavras no texto gera exatamente os cortes correspondentes, e a exportação bate com o texto restante (retranscrever a saída dá WER de até 10% em relação ao texto esperado).
- **S3-A4 [M]:** nos vícios inseridos na fixture, precisão de pelo menos 0,9 e revocação de pelo menos 0,7.
- **S3-A5 [M]:** na fixture de take repetido, o sistema sugere manter o último take.
- **S3-A6:** um download de modelo interrompido é retomado, um SHA-256 inválido é rejeitado e a importação manual funciona sem rede (testes).
- **S3-A7 [M]:** a transcrição de 10 min fica dentro da meta do perfil de hardware.

---

## Sprint 4 — Legendas

**Entregas:**

1. Motor de legendas completo (nativo + WASM) e schema de template versionado.
2. Os 6 templates da v1 e a galeria renderizada pelo motor.
3. Painel de estilo e importação de fontes.
4. Segmentação PT-BR e blocos derivados dos cortes.
5. Edição individual de blocos, com fixação.
6. Camada de prévia no player e áreas seguras.
7. Exportação com a legenda gravada na imagem, mais SRT, VTT e ASS.
8. Botão [LEGENDAS].

**Critérios de aceite:**

- **S4-A1 [M]:** em 20 quadros amostrados, a diferença de pixels entre prévia e exportação é de até 0,5%.
- **S4-A2:** os testes de segmentação cobrem limite de caracteres, caracteres por segundo, duração mínima e a regra de não quebrar depois de artigo ou preposição (snapshot de 30 casos).
- **S4-A3:** alterar os cortes atualiza os blocos, e os blocos fixados não mudam (teste).
- **S4-A4 [M]:** com legenda animada a 30 fps na prévia, pelo menos 97% dos quadros são apresentados (`requestVideoFrameCallback`).
- **S4-A5:** os SRT, VTT e ASS exportados passam num parser, e os tempos batem com a timeline editada.
- **S4-A6 [M]:** a exportação de 10 min com cortes e legendas fica dentro da meta da §12.

---

## Sprint 5 — Áudio essencial, receitas e lote

**Entregas:**

1. Cadeia de áudio da voz com DeepFilterNet, presets, normalização em duas passagens e limitador.
2. Comparação antes/depois, medidor de LUFS e botão [ÁUDIO].
3. Receitas: salvar, editar e aplicar.
4. Processamento em lote de uma pasta, com relatório.
5. Presets de exportação por plataforma.
6. CLI: `ae batch <pasta> --recipe <nome>`.

**Critérios de aceite:**

- **S5-A1 [M]:** o loudness integrado da exportação fica a ±0,5 LU do alvo do preset, com true peak de até −1,0 dBTP.
- **S5-A2 [M]:** na fixture com ruído, o piso de ruído dos trechos sem fala cai pelo menos 15 dB, e o loudness da fala muda no máximo 1 dB antes da normalização.
- **S5-A3 [M]:** uma receita aplicada em lote a 3 fixtures gera 3 exportações validadas sem nenhuma interação, e uma fixture corrompida falha sozinha, sem interromper as outras.
- **S5-A4:** o bypass antes/depois alterna sem interromper a reprodução (teste de interface).

---

## Sprint 6 — Estabilidade e distribuição da v1

**Entregas:**

1. Testes com arquivos de 2 h e de 4K.
2. Perfil de memória e as correções que ele apontar.
3. Recuperação após travamento.
4. Revisão de todos os estados de erro.
5. Tela de configurações completa: modelos, cache, pastas, encoder e "usar meu FFmpeg".
6. `THIRD_PARTY.md`.
7. Instalador NSIS e atualizador configurado (a assinatura fica pendente, registrada).
8. Documentação do usuário em PT-BR, em `docs/usuario/`.
9. Tag `v1.0.0`.

**Critérios de aceite:**

- **S6-A1 [M]:** importar, analisar e transcrever um arquivo de 2 h sem passar de 1,5 GB de RAM (sem contar o modelo).
- **S6-A2 [M]:** matar o processo em pontos aleatórios da edição e reabrir dá projeto íntegro em 20 de 20 vezes, sem perder nenhum comando confirmado.
- **S6-A3:** o instalador é gerado e instala, e o app instalado abre, importa e exporta uma fixture (smoke test automatizado pela CLI instalada).
- **S6-A4:** o `THIRD_PARTY.md` cobre 100% das dependências (verificado por script).
- **S6-A5:** não há bloqueio técnico aberto na v1, só bloqueios humanos.

---

## Sprint 7 — Sound effects (v2)

**Entregas:**

1. Biblioteca procedural com geradores de whoosh, impact, pop, click, glitch, riser, bass hit, transition, cinematic e ambient, normalizada em loudness.
2. Importação de efeitos do usuário, com licença registrada.
3. Navegador da biblioteca com player.
4. Motor de sugestões a partir de cenas, entradas de legenda e palavras destacadas, com as regras de densidade.
5. Modos Automático, Sugestões e Manual.
6. Faixa de efeitos na timeline.
7. Integração legendas × efeitos: pop no destaque, whoosh na entrada, bass hit no impacto, click na animação.
8. Botão [SOUND EFFECTS].

**Critérios de aceite:**

- **S7-A1:** proptest das regras: orçamento por minuto, intervalo mínimo, nenhuma repetição consecutiva e nenhum efeito sobre fala acima do limiar.
- **S7-A2:** efeitos ancorados em palavras acompanham as mudanças de corte e somem quando a palavra é cortada (teste).
- **S7-A3 [M]:** todos os arquivos da biblioteca têm loudness a ±1 LU do alvo.
- **S7-A4:** desativar, substituir ou excluir um efeito individual aparece corretamente na exportação (teste).

---

## Sprint 8 — Música, ducking e timeline multipista (v2)

**Entregas:**

1. Faixa de música: importar, aparar e ajustar volume.
2. Ducking calculado a partir do VAD, como envelope editável.
3. Detecção de batida (opcional, para alinhar cortes).
4. Timeline multipista: vídeo extra (B-roll, logo, sobreposições ancoradas na timeline), música, efeitos e legendas.
5. Mover, aparar e excluir em todas as faixas.
6. Ordem de renderização completa.

**Critérios de aceite:**

- **S8-A1 [M]:** durante a fala, a música fica pelo menos 10 dB abaixo do nível sem fala, e as transições do ducking não têm cliques.
- **S8-A2:** um B-roll ancorado na timeline fica no lugar quando os cortes mudam, enquanto as legendas ancoradas na fala se movem (teste das duas âncoras).
- **S8-A3 [M]:** uma timeline com 6 faixas e 2 h mantém 60 fps na rolagem.

---

## Sprint 9 — Reenquadramento, zoom e cor (v2)

**Entregas:**

1. Detecção de rosto (ONNX em CPU) com suavização One Euro.
2. Reenquadramento 9:16, 1:1 e 4:5, com áreas seguras.
3. Zoom de ênfase nas palavras destacadas.
4. LUT `.cube`, exposição, contraste e saturação.

**Critérios de aceite:**

- **S9-A1 [M]:** com detecções simuladas (trajetória conhecida com ruído), o recorte mantém o alvo dentro do quadro em pelo menos 98% dos quadros, com jitter abaixo do limiar definido no ADR. Com amostras reais, se houver, reporte as medições.
- **S9-A2:** o zoom não ultrapassa a resolução disponível sem avisar (teste).
- **S9-A3:** a LUT dá o mesmo resultado na prévia e na exportação (diferença de até 1% em quadros amostrados).

---

## Sprint 10 — Kit de marca e interoperabilidade (v2)

**Entregas:**

1. Kits de marca: fontes, cores, logo, vinhetas, templates e glossário por cliente.
2. Exportação FCPXML, EDL e XML do Premiere.
3. Legendas como vídeo com alfa (ProRes 4444).
4. Sincronização de áudio externo por correlação.
5. Templates Documentário, Kinetic Typography e Dinâmico.
6. Diarização opcional, com uma cor por locutor.

**Critérios de aceite:**

- **S10-A1:** FCPXML, EDL e XML passam num schema ou parser, com cortes idênticos ao mapa de tempo (teste).
- **S10-A2 [M]:** a sincronização de áudio externo erra no máximo 1 quadro na fixture com offset conhecido.
- **S10-A3 [M]:** o vídeo de legendas com alfa, sobreposto à exportação sem legendas, reproduz a exportação com legendas (diferença de até 0,5%).

---

## Sprint 11 — Estabilidade da v2 e release 2.0

**Entregas:**

1. Regressão completa de v1 e v2.
2. Perfil de memória e CPU.
3. Revisão de UX: consistência, atalhos e estados de erro.
4. Documentação do usuário atualizada.
5. Instalador e tag `v2.0.0`.
6. Relatório final.

**Critérios de aceite:**

- **S11-A1:** todos os critérios [M] das Sprints 1 a 10 são reexecutados e aprovados, ou têm ressalva registrada.
- **S11-A2:** o instalador da v2 instala sobre a v1 preservando projetos e configurações (teste de migração do schema).
- **S11-A3:** o relatório final foi impresso, conforme a Etapa 2 do `PROMPT_INICIAL.md`.

---

## Sprint 12 — Timeline de edição de um vídeo (tempo editado)

Ampliação do escopo pedida pelo usuário em 2026-12-16 (`DECISOES.md`, item 15).

**Entregas:**

1. Timeline no tempo editado: os cortes aceitos fecham o espaço e os trechos mantidos viram clipes encostados; a visão da fonte (a timeline das Sprints 2 a 11) continua a um clique.
2. Edição de clipes: escolher, aparar as bordas com prévia ao vivo, apagar com ripple, dividir no playhead e marcar um trecho para cortar, tudo desfazível.
3. Navegação de editor: roda rola, Ctrl+roda aproxima, arrastar no ruler e no playhead percorre o vídeo, ímã nas bordas, no playhead, nas peças e nas batidas.
4. Cabeçalho das faixas, menu do botão direito e atalhos novos no guia e no diálogo de atalhos.

**Critérios de aceite:**

- **S12-A1:** a ida e volta entre tempo da fonte e tempo editado é exata em toda borda de clipe e coerente com o `TimeMap` do Rust, em testes de propriedade com cortes aleatórios (teste).
- **S12-A2:** dividir, apagar com ripple, aparar as duas bordas de um clipe e desfazer cada um produzem os cortes esperados e voltam ao estado anterior (e2e com IPC simulado).
- **S12-A3 [M]:** a timeline no tempo editado mantém ≥ 58 quadros por segundo rolando e aproximando um projeto de 2 h com milhares de cortes (regra do S2-A7, ADR 0012, item 23).

---

## Sprint 13 — Sequência de vários vídeos

Ampliação do escopo pedida pelo usuário em 2026-12-16 (`DECISOES.md`, item 15). O ADR da sprint detalha o modelo antes de qualquer código; a primeira tarefa é uma prova da reprodução sem pausa entre vídeos.

**Entregas:**

1. Clipes de sequência: um trecho de um vídeo (entrada e saída na fonte), que pode ser dividido, reordenado e repetido; a posição é sempre derivada. Projeto sem sequência abre como antes.
2. Timeline de sequência: arrastar vídeos da lista, reordenar com ripple, ímã; um clique num clipe escolhe o vídeo dos painéis.
3. Player da sequência, sem pausa nas emendas.
4. Exportação da sequência: um segmento por clipe no formato da sequência, emendado sem segunda codificação do vídeo, com loudness final da sequência inteira e vinhetas uma vez só.
5. Música da sequência, com ducking derivado da fala de cada clipe.
6. FCPXML, EDL e XML do Premiere com vários vídeos.

**Critérios de aceite:**

- **S13-A1 [M]:** na prévia, a passagem de um vídeo para o outro atrasa no máximo 1 quadro (medida como o S2-previa-pulos).
- **S13-A2 [M]:** a exportação de uma sequência com 3 fixtures (16:9, 9:16, pasta acentuada, taxas de quadros diferentes) tem a duração da soma ± 1 quadro, o quadro certo de cada lado de cada emenda e −16 ± 0,5 LUFS.
- **S13-A3:** FCPXML, EDL e XML de uma sequência são lidos de volta por um parser independente com os mesmos clipes (teste); o S10-A1 continua passando.
- **S13-A4 [M]:** a timeline de uma sequência de 20 clipes e 2 h mantém ≥ 58 quadros por segundo.
- **S13-A5:** um projeto da v2.0 abre igual; a v2.0 recusa com mensagem só um projeto que usa a sequência (teste).

---

## Sprint 14 — Prévia completa da sequência

Ampliação do escopo pedida pelo usuário em 2026-12-18 (`DECISOES.md`, item 16). Ela fecha a pendência do ADR 0025, item 12: a prévia da sequência mostra só a imagem e o som dos proxies, enquanto a exportação tem as camadas de cada vídeo. O ADR da sprint fixa as regras de medição antes de qualquer código.

**Entregas:**

1. Legendas de cada vídeo na prévia da sequência, pelo mesmo motor da exportação (invariante 5), no formato da sequência, trocadas na emenda junto com o vídeo que entra.
2. Enquadramento, zoom de ênfase e cor de cada vídeo na prévia da sequência.
3. Voz tratada e efeitos sonoros de cada clipe na prévia da sequência.
4. Música da sequência na prévia, com o ducking da exportação.
5. Os controles que hoje ficam desativados no modo sequência (Antes/Depois da voz, área segura das legendas, quadro inteiro) passam a valer nele.

**Critérios de aceite:**

- **S14-A1 [M]:** em 20 quadros amostrados de uma sequência de 3 vídeos com legendas, entre eles os dois lados de cada emenda, a diferença de pixels da legenda entre a prévia da sequência e a exportação da sequência é de até 0,5% (regra do S4-A1).
- **S14-A2 [M]:** com as camadas ligadas, a passagem de um vídeo para o outro continua atrasando no máximo 1 quadro (regra do S13-A1), e os pulos de corte dentro de um clipe também (regra do S2-previa-pulos).
- **S14-A3 [M]:** a cor e o enquadramento da prévia da sequência dão o mesmo resultado que a exportação da sequência, com diferença de até 1% em quadros amostrados de cada clipe (regra do S9-A3).
- **S14-A4 [M]:** na prévia da sequência, a voz tratada e a música da sequência ficam no máximo 1 quadro distantes da imagem, em cada clipe e depois de cada emenda.
- **S14-A5 [M]:** com legenda animada a 30 fps na prévia da sequência, pelo menos 97% dos quadros são apresentados (regra do S4-A4).

---

## Sprint 15 — Faixas da sequência

Ampliação do escopo pedida pelo usuário em 2026-12-18 (`DECISOES.md`, item 16). Ela fecha as pendências de faixas do relatório da Sprint 13 e do ADR 0025, item 17. As transições entre clipes e as sobreposições que atravessam clipes continuam fora, porque exigem uma segunda codificação.

**Entregas:**

1. Faixa de música da sequência na timeline da sequência: desenho, arrastar, aparar, fades e o ducking desenhado, e soltar um arquivo de áudio nela.
2. Aviso, na seção da música da sequência, de um vídeo que ainda não foi analisado, antes da exportação.
3. A música e as sobreposições de cada vídeo entram na exportação e na prévia da sequência, presas ao clipe.
4. Os ajustes de região do ducking também valem para a música da sequência.

**Critérios de aceite:**

- **S15-A1 [M]:** a timeline de uma sequência de 20 clipes e 2 h, com a faixa de música e 50 trechos, mantém ≥ 58 quadros por segundo (regra do S13-A4).
- **S15-A2 [M]:** na exportação de uma sequência com a música e uma sobreposição de cada vídeo, cada uma começa no quadro esperado ± 1 quadro, e a música abaixa sob a fala pela regra do S8-A1.
- **S15-A3:** arrastar, aparar, mudar os fades, apagar e desfazer na faixa de música da sequência produzem as operações esperadas (e2e com IPC simulado).
- **S15-A4:** a v2.0 continua lendo um projeto sem sequência e recusando com mensagem só um projeto com sequência, agora também com as faixas novas (teste, como o S13-A5).

---

## Sprint 16 — Transições entre clipes

Ampliação do escopo pedida pelo usuário em 2026-12-19 (`DECISOES.md`, item 18). Ela fecha a pendência do ADR 0025, item 17: a sequência emenda os clipes por corte seco. Cada segmento já é codificado com os mesmos parâmetros e um quadro-chave no início, então só a janela de cada transição precisa ser codificada de novo; o resto continua emendado por cópia. O ADR da sprint fixa as regras de medição e de onde vêm os quadros da transição antes de qualquer código.

**Entregas:**

1. Transição entre dois clipes vizinhos da sequência: dissolver e passar pelo preto, com duração em quadros. Ela é uma operação, com a posição sempre derivada (invariante 2).
2. Na exportação, só os quadros da janela de cada transição são codificados de novo, com as camadas dos dois clipes já aplicadas; o som dos dois lados é cruzado sem clique.
3. Na prévia da sequência, a transição aparece com as camadas dos dois clipes.
4. Na timeline da sequência, a transição aparece na emenda e pode ser criada, trocada, ter a duração mudada e ser apagada, com desfazer.
5. A exportação para FCPXML, EDL e XML do Premiere leva as transições.

**Critérios de aceite:**

- **S16-A1 [M]:** na exportação de uma sequência com uma transição de cada tipo, cada uma começa e termina no quadro esperado ± 1 quadro; no quadro do meio da dissolução, a cor é a mistura dos dois clipes, e no da passagem pelo preto, o quadro é preto.
- **S16-A2 [M]:** fora das janelas de transição, a diferença média por pixel em relação à mesma sequência exportada sem transições é de até 1% (regra do S9-A3), só os quadros das janelas passam por duas codificações, e a exportação com transições leva no máximo 25% a mais de tempo (emenda antes do código, ADR 0030, item 16).
- **S16-A3 [M]:** no cruzamento do som, não há clique (regra do S15-A2) e o nível não cai mais de 3 dB na dissolução.
- **S16-A4 [M]:** na prévia da sequência, o quadro do meio de cada transição dá o mesmo resultado que a exportação, com diferença de até 1% (regra do S9-A3), e a passagem continua atrasando no máximo 1 quadro (regra do S13-A1).
- **S16-A5:** criar, trocar o tipo, mudar a duração, apagar e desfazer uma transição na timeline da sequência produzem as operações esperadas (e2e com IPC simulado), e a timeline de 20 clipes com 19 transições mantém ≥ 58 quadros por segundo (regra do S13-A4).
- **S16-A6:** as transições saem no FCPXML, na EDL e no XML do Premiere, e os três arquivos passam pelo validador do S13-A3.
- **S16-A7:** a v2.0 continua lendo um projeto sem sequência e recusando com mensagem só um projeto com sequência, agora também com transições (teste, como o S13-A5).

---

## Sprint 17 — Sobreposições da sequência e música depois do pulo

Ampliação do escopo pedida pelo usuário em 2026-12-19 (`DECISOES.md`, item 18). Ela fecha as duas últimas pendências registradas da sequência: as sobreposições que atravessam clipes (ADR 0025, item 17) e a música da prévia que sai mais de 1 quadro do lugar logo depois de um pulo de corte (ADR 0028, causa 3; ADR 0029, "Resultado do A/B").

**Entregas:**

1. Faixa de sobreposições da sequência (imagem e texto), no tempo da sequência, que pode atravessar clipes e transições: desenho, arrastar, aparar, fades e apagar, com desfazer.
2. Na exportação, cada sobreposição da sequência é fatiada pelos segmentos que ela atravessa, sem segunda codificação, com o fade contínuo nas emendas.
3. Na prévia da sequência, as sobreposições da sequência aparecem por cima das camadas de cada vídeo.
4. Uma nova abordagem para a música depois do pulo de corte, medida em A/B antes de entrar, com o script do A/B parando quando o `accept` falha.

**Critérios de aceite:**

- **S17-A1 [M]:** na exportação, uma sobreposição que atravessa duas emendas (uma delas com transição) começa e termina no quadro esperado ± 1 quadro, e a opacidade nos dois lados de cada emenda difere no máximo 2%.
- **S17-A2 [M]:** a prévia e a exportação da sobreposição da sequência dão o mesmo resultado, com diferença de até 1% em quadros amostrados (regra do S9-A3).
- **S17-A3:** arrastar, aparar, mudar os fades, apagar e desfazer na faixa de sobreposições da sequência produzem as operações esperadas (e2e com IPC simulado), e a timeline mantém ≥ 58 quadros por segundo com 50 sobreposições (regra do S13-A4).
- **S17-A4 [M]:** na prévia da sequência, a música fica no máximo 1 quadro distante da imagem também no primeiro quadro depois de um pulo de corte, em pelo menos 95% dos pulos, sem piorar os quadros fora do pulo (medido como no ADR 0029, "Resultado do A/B", com 3 rodadas válidas de cada lado).
- **S17-A5:** a v2.0 continua lendo um projeto sem sequência e recusando com mensagem só um projeto com sequência, agora também com as sobreposições da sequência (teste, como o S13-A5).

---

## Sprint 18 — Cor das camadas queimadas

Ampliação do escopo pedida pelo usuário em 2026-12-19 (`DECISOES.md`, item 19). Ela fecha o defeito achado na Sprint 17: numa fonte sem marca de cor, as legendas e as sobreposições de um vídeo saem da exportação com a cor convertida como BT.601, enquanto a prévia as mostra sobre a imagem lida como BT.709. O amarelo (253, 254, 0) de uma legenda sai (255, 238, 0). O S4-A1 não pega o defeito, porque tolera 32 níveis por canal. O ADR da sprint fixa antes de qualquer código a regra de leitura de uma imagem sem marca, medida no Edge: BT.601 abaixo de 720 linhas e BT.709 a partir delas.

**Entregas:**

1. Uma imagem sem marca de matriz é lida como o WebView a lê, pela altura, em toda a exportação: a cadeia de cor, as camadas queimadas e as fatias da sequência.
2. As legendas e as sobreposições de um vídeo (imagem e vídeo) são compostas com a matriz e a faixa dos pixels da base; um vídeo de sobreposição é lido pela própria descrição; a descrição de antes volta depois das camadas.
3. A saída de um vídeo é marcada com a matriz dos seus pixels quando a fonte não tem marca e a mudança de altura mudaria a leitura (por exemplo, o "Teste rápido" de uma fonte HD).
4. Pendências pequenas da Sprint 17: o teste do texto da sequência que não desenha nada e o teto do S16-A4-quadro.

**Critérios de aceite:**

- **S18-A1 [M]:** em exportações de cinco fontes (sem marca HD, BT.709, BT.601, sem marca SD e BT.709 de faixa completa), com legenda de caixa sólida, imagem e vídeo de sobreposição, a cor média de cada região sólida, lida como o WebView lê a exportação, difere no máximo 3 níveis por canal da cor que a prévia mostra. O controle (a outra matriz) reprova, e a leitura concorda com a do Edge em até 2 níveis.
- **S18-A2 [M]:** as exportações "Original" saem com a descrição de cor da fonte; o "Teste rápido" de uma fonte HD sem marca e a exportação 1080p de uma fonte SD sem marca saem marcados com a matriz dos seus pixels, e a imagem delas difere em até 1 % da exportação "Original" da mesma fonte (regra do S9-A3).
- **S18-A3:** o grafo de uma exportação sem camadas de uma fonte HD (sem marca, BT.709, BT.601 e HDR) é o mesmo de antes, mais o `setparams` final com as marcas da fonte (teste; emenda da S18-T04 no ADR 0032, item 7).
- **S18-A4 [M]:** sem regressão no S4-A1, no S4-A4, no S9-A3, no S14-A3, no S16-A2, no S16-A4 (com o S16-A4-quadro até 1,10 %), no S17-A1 e no S17-A2.
- **S18-A5:** o texto da sequência que não desenha nada tem teste próprio da mensagem de erro.

---

## Sprint 19 — Sequência com fontes de cores diferentes

Ampliação do escopo pedida pelo usuário em 2026-12-19 (`DECISOES.md`, item 19). Ela fecha a pendência do ADR 0027, item 12: uma sequência com fontes de descrições de cor diferentes (por exemplo, um celular marcado BT.709 e uma gravação de tela sem marca) não emenda por cópia e falha com mensagem. Fecha também o caso que a Sprint 18 deixa: uma fonte SD sem marca numa sequência HD, cujos pixels BT.601 saem num segmento que o leitor adivinha como BT.709. O ADR da sprint fixa antes de qualquer código o espaço comum e as regras de medição.

**Entregas:**

1. Quando as fontes de uma sequência não dão a mesma leitura no tamanho da sequência, todo segmento é convertido para um espaço comum (BT.709 de faixa limitada, marcado), com as camadas queimadas na cor certa; quando dão, nada muda.
2. A prévia da sequência continua igual, e a exportação passa a ter, em cada clipe, a cor que a prévia mostra.

**Critérios de aceite:**

- **S19-A1 [M]:** uma sequência com clipes das cinco fontes da Sprint 18 exporta, com os segmentos emendados por cópia, e cada clipe difere em até 1 % da sua fonte lida como o WebView a lê (regra do S14-A3). O controle, sem a conversão, reprova.
- **S19-A2 [M]:** uma sequência cujas fontes dão a mesma leitura sai com a mesma descrição de cor e os mesmos quadros de antes.
- **S19-A3 [M]:** sem regressão no S14-A3, no S16-A2, no S16-A4 (com o teto da Sprint 18), no S17-A2 e no S18-A1, e a conversão custa no máximo 15 % a mais de tempo de exportação.
