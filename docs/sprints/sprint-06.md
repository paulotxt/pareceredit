# Sprint 6 — Estabilidade e distribuição da v1

- **Período:** 2026-12-10 a 2026-12-11
- **Branch:** `sprint/06-estabilidade-v1`
- **Resultado:** CONCLUÍDA. `accept --sprint 6` com exit code 0 (8 de 8), `verify` completo com exit code 0 e auditoria APROVADA no ciclo 2.

## O que foi feito

Pela ordem das tarefas de `docs/PROGRESSO.md`:

1. **Perfil de memória (S6-T01, S6-A1).**
   - Um arquivo sintético de 2 h é importado, analisado e transcrito pela CLI.
   - A CLI roda num Job Object, criada suspensa, com o FFmpeg dentro do job.
   - A regra foi fixada antes de medir (ADR 0016, itens 1 a 6).
2. **Ponta a ponta com 4K e com 2 h (S6-T02).**
   - A CLI gera o proxy e faz cortes, transcrição, legendas, cadeia da voz e exportação.
   - O que é conferido:
     - o arquivo validado, com duração a ±0,5 s;
     - os blocos de legenda e os três arquivos de legenda;
     - o áudio;
     - o tamanho do cache da voz.
   - O cache da voz continua em float de 32 bits, com 11,0 MiB por minuto (item 19).
3. **Recuperação após travamento (S6-T03, S6-A2).**
   - Uma sonda edita até o app ser morto em instantes sorteados.
   - Na reabertura, o projeto precisa estar íntegro e com todo comando confirmado (itens 7 a 9).
4. **Revisão dos estados de erro (S6-T04).** Nenhum erro some em silêncio (item 17):
   - pastas ilegíveis na importação aparecem na CLI, no lote e no app;
   - um glossário ilegível é erro;
   - uma tarefa que entra em pânico falha com a mensagem do pânico;
   - os erros do WebView vão para o log;
   - uma `ErrorBoundary` envolve a interface;
   - os erros do player chegam ao usuário;
   - o lote tem tipos de falha com mensagem em português.
5. **Configurações completas (S6-T05).**
   - Pastas do app.
   - Cache com limite e LRU, mais o botão de limpar.
   - "Usar meu FFmpeg", com a ordem pasta escolhida → pasta do instalador → PATH.
   - Encoder preferido (itens 11 a 13).
6. **`THIRD_PARTY.md` completo (S6-T06, S6-A4).** O `cargo xtask licenses --check` confere todo pacote Rust e npm, com versão e licença.
7. **Instalador e atualizador (S6-T07, S6-A3).**
   - Instalador NSIS por usuário, em português, com a CLI `ae.exe`.
   - Um gancho de desinstalação apaga as chaves de registro do app.
   - `cargo xtask installer --check` instala numa pasta de `target/`, abre o app, importa e exporta pela CLI instalada e desinstala.
   - O atualizador oficial do Tauri é disparado pelo usuário e só é registrado com uma chave pública.
   - A chave depende de ação humana: B6.
   - As sondas só existem em builds com a feature `probes` (item 14).
8. **Documentação do usuário (S6-T08):** `docs/usuario/`.
9. **Pendências anteriores (S6-T09, S6-A5).**
   - **Playwright da voz tratada atravessando cortes** (item 20).
   - **Monitor por tarefa** (item 21):
     - cada linha de log da tarefa leva o id dela;
     - o pico de RAM do processo durante a tarefa é registrado;
     - a VRAM não é registrada, porque o Windows não a dá por processo.
   - **Classificação das pendências da v1** em `docs/v1-pendencias.md` (item 22), lida pelo `accept`.
   - **O CI nunca tinha sido conferido.** Ele falhava no `cargo test` desde a Sprint 2. O `verify` agora imprime a seção `failures:` de um teste que falha.

10. **Apontamentos da 1ª auditoria e lacunas da especificação v1 (S6-T12).**
    - A auditoria reprovou a sprint só por C4: faltava a seção "Arquivos criados e alterados" neste relatório.
    - Ela também achou itens da especificação v1 que nenhum relatório tinha registrado. Uma varredura da §5 e da §11, item por item, achou mais.
    - Tudo foi implementado, e não adiado (ADR 0016, itens 24 e 25; P40 a P55):
      - reencontrar mídia ausente pelo arquivo ou por uma pasta, pelo nome e pelo `fast_hash`;
      - I e O marcam um trecho e Delete o corta;
      - J, K e L com velocidade e para trás;
      - paleta de comandos (Ctrl+K);
      - configurações do projeto na barra superior;
      - status de salvamento real;
      - estado de cada módulo na aba dele;
      - teclas da fila de revisão sem foco;
      - Ctrl+Z num campo de texto fica com o campo.
    - Erros que a auditoria apontou:
      - ffprobe e checagens de versão no Job Object;
      - falha ao terminar a árvore de processos vai para o log;
      - `settings.json` danificado é guardado e avisado;
      - caminho inexistente na importação é informado;
      - a galeria de templates avisa quando não consegue lê-los;
      - o glossário danificado ganhou testes no lote e no app.

## Resultados

`cargo xtask accept --sprint 6` com exit code 0 (8 de 8), rodado em 2026-12-11 sobre `378aaec`, depois das correções da primeira auditoria, na máquina principal (RTX, NVENC disponível).

<!-- metricas:inicio -->
| Métrica | Medido | Meta | Situação | Nota |
|---|---|---|---|---|
| S6-A1 | 1074,2 MiB | ≤ 1536 MiB (1,5 GB) | ok | pico do job de 1255 MiB menos o modelo (181 MiB); 7272 s de fala, análises e transcrição na CPU com `small-q5_1` em 1353 s; maior processo 1197 MiB; regra do ADR 0016, itens 1 a 6 |
| S6-A2 | 20 de 20 | = 20 | ok | 20 mortes em instantes sorteados (semente `0x5eed0006`); toda reabertura íntegra e com a última revisão confirmada; em 8 delas o comando em voo também foi gravado; desfazer e refazer conferidos em 21 reaberturas |
| S6-A3 | passou | = 1 | ok | `ParecerEdit_1.0.0_x64-setup.exe` (37,9 MiB); instalou, o app abriu e ficou aberto, a CLI instalada (`ae 1.0.0`) importou e exportou 38,7 s, e o desinstalador removeu tudo |
| S6-A4 | 352 de 352 | 100% | ok | pacotes Rust e npm do app e da CLI em `THIRD_PARTY.md`, com versão e licença |
| S6-A5 | 0 itens técnicos abertos | = 0 | ok | 61 itens classificados em `docs/v1-pendencias.md`; abertos, todos humanos: B1, B2, B3, B5, B6, P03, P07, P25, P28, P35 |
| S6-E2E-4k | passou | = 1 | ok | proxy de 10,0 s em 2 s; exportação de 6,2 s com `h264_nvenc` em 12 s (2 blocos de legenda, 3 arquivos de legenda, voz com preset Podcast); pico do job 2091 MiB na exportação; cache da voz 2 MiB |
| S6-E2E-2h | passou | = 1 | ok | proxy de 7271,9 s em 173 s; exportação de 5774,3 s com `h264_nvenc` em 2682 s (1312 blocos de legenda, 3 arquivos de legenda, voz com preset Podcast); pico do job 608 MiB na exportação; cache da voz 1332 MiB |
| S6-INV-dados | 0 entradas | = 0 | ok | 189 arquivos em `ParecerEdit`, perfil do WebView2 incluído |

Fixtures sem alteração (`fixtures_unchanged: true`).
<!-- metricas:fim -->

As linhas da tabela foram geradas a partir de `sprint-06-metricas.json` (medição de 2026-12-11 sobre 378aaec), sem número digitado à mão.

O CI no GitHub (windows-latest, FFmpeg do Chocolatey, só o encoder Media Foundation) passou na execução 48738287402.

## Critérios de aceite

| Critério | Situação | Evidência |
|---|---|---|
| C1 | cumprido | `cargo xtask verify` completo com exit code 0 sobre `60d3ffc` (código igual ao de `378aaec`; depois dele só mudaram documentos): 385 testes Rust, Vitest com 149 testes em 27 arquivos e 13 testes do Playwright, com a timeline a 60,0 quadros por segundo |
| C2 | cumprido | busca por `todo!(`, `unimplemented!(`, `TODO` e `FIXME` no código de produção sem resultado |
| C3 | cumprido | `fixtures_unchanged: true` no `accept --sprint 6` |
| C4 | cumprido | este relatório (com "Arquivos criados e alterados"), `docs/PROGRESSO.md`, `docs/v1-pendencias.md` e `docs/usuario/` |
| C5 | cumprido | textos novos em `pt-BR.json` (`settings.folders`, `settings.cache`, `settings.ffmpeg`, `settings.encoder`, `settings.update`, `settings.damaged`, `batch.failure`, `relink`, `player.marks`, `palette`, `tools.state`, `projectSettings` e erros da interface) |
| S6-A1 [M] | cumprido | `S6-A1` (1074,2 MiB de 1536) |
| S6-A2 [M] | cumprido | `S6-A2` (20 de 20) |
| S6-A3 | cumprido | `S6-A3`, com o instalador 1.0.0 |
| S6-A4 | cumprido | `S6-A4` e `cargo xtask licenses --check` |
| S6-A5 | cumprido | `S6-A5` (0 itens técnicos abertos) |

## Problemas encontrados

- **CI vermelho sem ninguém ver:**
  - **Sintoma:** desde a Sprint 2, todo push falhava no `cargo test` do CI: `ae-media --test ffmpeg_process` e depois `ae-export --test export`.
  - **Por que ninguém viu:** o `gh` só foi autenticado nesta sprint.
  - **Por que o log não mostrava a causa:** a saída dos testes vai para `logs/verify.log`, que o runner não mostra.
  - **O que não deu certo:** um passo no workflow para mostrar o log foi recusado no push, porque o token não tem o escopo `workflow`. Ele foi revertido.
  - **O que foi feito:** o próprio `verify` passou a imprimir a falha.
- **Instalador deixava `HKCU\Software\pareceredit\ParecerEdit`** depois de desinstalar. Um gancho NSIS apaga a chave, menos numa atualização.
- **CI vermelho na cancelação do FFmpeg:**
  - **Sintoma:** no runner, o `.part` de uma exportação cancelada ficava preso (erro 32 do Windows).
  - **Causa:** o `ffmpeg.exe` do Chocolatey é um shim que roda o FFmpeg real como filho. Matar o shim deixava o filho vivo, com o arquivo aberto.
  - **Correção:** cada processo filho ganha o próprio Job Object com kill-on-close, e cancelar encerra a árvore inteira e espera ela acabar. Um arquivo ainda ocupado (antivírus) é tentado de novo por até 2 s (ADR 0016, item 23).
  - **Teste novo:** `cancel_stops_ffmpeg_behind_a_launcher` roda o FFmpeg atrás de um `.cmd`. Sem a correção, ele falha localmente com o erro 32.
  - O CI ficou verde na execução 48738287402.
- **Legendas queimadas com o encoder do runner:** com o `h264_mf`, a comparação dava 0,9496. As bordas de cor mudam com o encoder; o teste agora compara só pixels longe das bordas, para cada encoder disponível (1,0 com NVENC e com Media Foundation).
- **Disco cheio:** um `verify --quick` falhou no linker com 4 GB livres. `target/debug` tinha 135 GB; `cargo clean --profile dev` liberou o espaço e a nova execução passou. O commit da versão 1.0.0 foi feito antes de essa nova execução terminar; a causa era só o disco.
- **Accept testando o instalador antigo:** depois da troca para a versão 1.0.0, a pasta do bundle tinha os instaladores 0.1.0 e 1.0.0. O S6-A3 pegava o primeiro `-setup.exe` da pasta e passou com o 0.1.0. Agora ele usa o instalador com a versão do workspace e falha se a CLI instalada informar outra versão. O accept foi rodado de novo.
- **Teto de quadros da máquina abaixo de 60 por segundo:** o `cargo xtask verify` completo sobre `378aaec` passou em todas as etapas (385 testes Rust, Vitest com 149 testes em 27 arquivos, 12 dos 13 testes do Playwright, licenças, `cargo deny`), menos `timeline-fps.spec.ts` (S2-A7): 56,9 quadros por segundo, meta ≥ 58.
  - Três execuções isoladas deram 56,6, 56,7 e 56,6.
  - O mesmo teste sobre o frontend de `7ce745c`, `a551c09` e `5ac34ba` deu 56,8, 56,7 e 56,7. `7ce745c` tem o mesmo frontend de `13b3572`, cujo verify completo tinha passado mais cedo no mesmo dia. Não é uma regressão do código.
  - Os quadros eram regulares: mediana de 17,6 ms, p95 de 18,1 ms, pior de 18,6 ms, nenhum acima de 25 ms. Uma página vazia no mesmo Edge 158 deu 55,0 quadros por segundo sem janela e 55,4 com janela, com o monitor em 60 Hz. O ritmo de quadros do sistema caiu, e a timeline acompanha esse teto.
  - A meta não foi mudada. Registrado como B7. Com o Lightroom, o CapCut e o Brave fechados, a página vazia voltou a 58,3 quadros por segundo (mediana 16,7 ms), o teste da timeline deu 60,0 (p95 16,8 ms) e o `verify` completo terminou com exit code 0.
- **Commit depois de uma verificação que falhou:** f603b85 foi feito com o `verify --quick` reprovado no clippy, porque os comandos estavam encadeados com `;`. A correção veio no commit seguinte (10d98d4). Os commits seguintes só são feitos quando a verificação passa.
- **Lacunas da especificação fora da tabela de pendências:** a tabela do S6-A5 só cobria o que os relatórios tinham registrado. A primeira auditoria achou itens da §5 e da §11 sem linha e sem implementação. A varredura completa e a implementação estão no item 10 acima.
- **Strings com continuação de linha** foram colapsadas por um script de edição em `sprint06.rs`. Foi corrigido. Dois arquivos alterados por engano foram restaurados com `git restore` antes de qualquer commit.

## Arquivos criados e alterados

Gerado de `git diff --name-status main...HEAD` (129 arquivos: 47 criados, 82 alterados). A = criado, M = alterado.

- **(raiz):**
  - M `Cargo.lock`
  - M `Cargo.toml`
  - M `THIRD_PARTY.md`
- **apps/desktop:**
  - M `apps/desktop/package.json`
- **apps/desktop/e2e:**
  - M `apps/desktop/e2e/audio-bypass.spec.ts`
  - A `apps/desktop/e2e/player-marks.spec.ts`
  - A `apps/desktop/e2e/treated-voice.ts`
  - A `apps/desktop/e2e/voice-cuts.spec.ts`
- **apps/desktop/src:**
  - M `apps/desktop/src/bindings.ts`
  - M `apps/desktop/src/features/batch/RecipesView.test.tsx`
  - M `apps/desktop/src/features/batch/RecipesView.tsx`
  - M `apps/desktop/src/features/captions/CaptionLayer.tsx`
  - M `apps/desktop/src/features/captions/CaptionsPanel.tsx`
  - M `apps/desktop/src/features/captions/TemplateGallery.tsx`
  - A `apps/desktop/src/features/captions/TemplatesView.test.tsx`
  - M `apps/desktop/src/features/captions/TemplatesView.tsx`
  - M `apps/desktop/src/features/layout/AppShell.test.tsx`
  - M `apps/desktop/src/features/layout/AppShell.tsx`
  - A `apps/desktop/src/features/layout/CommandPalette.test.tsx`
  - A `apps/desktop/src/features/layout/CommandPalette.tsx`
  - A `apps/desktop/src/features/layout/ErrorBoundary.test.tsx`
  - A `apps/desktop/src/features/layout/ErrorBoundary.tsx`
  - A `apps/desktop/src/features/layout/moduleState.ts`
  - M `apps/desktop/src/features/media/InfoPanel.tsx`
  - A `apps/desktop/src/features/media/Relink.test.tsx`
  - A `apps/desktop/src/features/media/Relink.tsx`
  - M `apps/desktop/src/features/player/Player.test.ts`
  - M `apps/desktop/src/features/player/Player.tsx`
  - A `apps/desktop/src/features/probe/stressProbe.ts`
  - A `apps/desktop/src/features/project/ProjectSettings.test.tsx`
  - A `apps/desktop/src/features/project/ProjectSettings.tsx`
  - M `apps/desktop/src/features/review/ReviewQueue.test.tsx`
  - M `apps/desktop/src/features/review/ReviewQueue.tsx`
  - A `apps/desktop/src/features/settings/PreferencesSettings.test.tsx`
  - A `apps/desktop/src/features/settings/PreferencesSettings.tsx`
  - M `apps/desktop/src/features/settings/SettingsView.tsx`
  - A `apps/desktop/src/features/settings/UpdateSettings.test.tsx`
  - A `apps/desktop/src/features/settings/UpdateSettings.tsx`
  - M `apps/desktop/src/features/transcript/TranscriptPanel.tsx`
  - M `apps/desktop/src/i18n/locales/pt-BR.json`
  - A `apps/desktop/src/lib/backend.errors.test.ts`
  - M `apps/desktop/src/lib/backend.ts`
  - A `apps/desktop/src/lib/keys.ts`
  - M `apps/desktop/src/lib/types.ts`
  - M `apps/desktop/src/main.tsx`
  - M `apps/desktop/src/store/app.ts`
  - M `apps/desktop/src/test/setup.ts`
- **apps/desktop/src-tauri:**
  - M `apps/desktop/src-tauri/Cargo.toml`
  - M `apps/desktop/src-tauri/gen/schemas/acl-manifests.json`
  - M `apps/desktop/src-tauri/gen/schemas/desktop-schema.json`
  - M `apps/desktop/src-tauri/gen/schemas/windows-schema.json`
  - A `apps/desktop/src-tauri/installer-hooks.nsh`
  - M `apps/desktop/src-tauri/src/batch.rs`
  - M `apps/desktop/src-tauri/src/captions.rs`
  - M `apps/desktop/src-tauri/src/commands.rs`
  - M `apps/desktop/src-tauri/src/diagnostics.rs`
  - M `apps/desktop/src-tauri/src/dto.rs`
  - M `apps/desktop/src-tauri/src/edits.rs`
  - M `apps/desktop/src-tauri/src/lib.rs`
  - A `apps/desktop/src-tauri/src/monitor.rs`
  - A `apps/desktop/src-tauri/src/preferences.rs`
  - M `apps/desktop/src-tauri/src/probe.rs`
  - M `apps/desktop/src-tauri/src/recent.rs`
  - M `apps/desktop/src-tauri/src/settings.rs`
  - M `apps/desktop/src-tauri/src/state.rs`
  - M `apps/desktop/src-tauri/src/stream.rs`
  - M `apps/desktop/src-tauri/src/transcription.rs`
  - A `apps/desktop/src-tauri/src/updater.rs`
  - M `apps/desktop/src-tauri/tauri.conf.json`
  - A `apps/desktop/src-tauri/tauri.installer.conf.json`
  - A `apps/desktop/src-tauri/tauri.release.conf.json`
- **crates/ae-audio:**
  - M `crates/ae-audio/src/preview.rs`
- **crates/ae-batch:**
  - M `crates/ae-batch/src/batch.rs`
  - M `crates/ae-batch/src/lib.rs`
  - M `crates/ae-batch/src/pipeline.rs`
  - M `crates/ae-batch/tests/batch.rs`
- **crates/ae-cli:**
  - M `crates/ae-cli/src/main.rs`
- **crates/ae-cuts:**
  - M `crates/ae-cuts/src/lib.rs`
  - M `crates/ae-cuts/src/project.rs`
  - M `crates/ae-cuts/tests/project.rs`
- **crates/ae-export:**
  - M `crates/ae-export/src/export.rs`
  - M `crates/ae-export/tests/export.rs`
- **crates/ae-media:**
  - M `crates/ae-media/Cargo.toml`
  - M `crates/ae-media/src/atomic.rs`
  - M `crates/ae-media/src/decode.rs`
  - M `crates/ae-media/src/discover.rs`
  - M `crates/ae-media/src/ffmpeg.rs`
  - M `crates/ae-media/src/lib.rs`
  - M `crates/ae-media/src/platform/mod.rs`
  - M `crates/ae-media/src/platform/windows.rs`
  - M `crates/ae-media/src/probe.rs`
  - A `crates/ae-media/src/tools.rs`
  - M `crates/ae-media/tests/ffmpeg_process.rs`
- **crates/ae-store:**
  - M `crates/ae-store/Cargo.toml`
  - M `crates/ae-store/src/cache.rs`
  - M `crates/ae-store/src/lib.rs`
  - M `crates/ae-store/src/project.rs`
  - A `crates/ae-store/src/relink.rs`
  - M `crates/ae-store/tests/project.rs`
- **crates/ae-tasks:**
  - M `crates/ae-tasks/Cargo.toml`
  - M `crates/ae-tasks/src/manager.rs`
- **crates/ae-transcribe:**
  - M `crates/ae-transcribe/src/models.rs`
- **docs:**
  - M `docs/BLOQUEIOS.md`
  - M `docs/DECISOES.md`
  - M `docs/PROGRESSO.md`
  - A `docs/distribuicao.md`
  - A `docs/v1-pendencias.md`
- **docs/adr:**
  - A `docs/adr/0016-decisoes-da-sprint-6.md`
- **docs/sprints:**
  - A `docs/sprints/sprint-06-metricas.json`
  - A `docs/sprints/sprint-06.md`
- **docs/usuario:**
  - A `docs/usuario/README.md`
  - A `docs/usuario/atalhos.md`
  - A `docs/usuario/audio.md`
  - A `docs/usuario/configuracoes.md`
  - A `docs/usuario/cortes.md`
  - A `docs/usuario/exportacao.md`
  - A `docs/usuario/legendas.md`
  - A `docs/usuario/primeiros-passos.md`
  - A `docs/usuario/problemas.md`
  - A `docs/usuario/receitas-e-lote.md`
  - A `docs/usuario/transcricao.md`
- **xtask:**
  - M `xtask/Cargo.toml`
  - M `xtask/src/accept.rs`
  - A `xtask/src/licenses.rs`
  - M `xtask/src/main.rs`
  - A `xtask/src/memory.rs`
  - M `xtask/src/sprint00.rs`
  - A `xtask/src/sprint06.rs`
  - M `xtask/src/verify.rs`

## Pendências

Todas estão em `docs/v1-pendencias.md`. As humanas abertas são:
- B1 e B2 (identidade visual e licença do SnowUI);
- B3 (certificado de assinatura de código);
- B5 (FFmpeg LGPL no instalador);
- B6 (chave do atualizador);
- uso manual do app;
- medidas no outro computador;
- decisão do critério do S5-A2;
- restos de pastas no primeiro computador.

## Auditoria

- **Ciclo 1: REPROVADA.** Único motivo de reprovação: C4, porque faltava a seção "Arquivos criados e alterados". Os outros apontamentos e as lacunas da especificação v1 que a varredura seguinte achou estão no item 10 de "O que foi feito" e nas linhas P40 a P55 de `docs/v1-pendencias.md`.
  - Seção de arquivos: este relatório.
  - Pendências da especificação fora da tabela: P40 a P55.
  - Job Object do ffprobe e das checagens de versão; aviso do `TerminateJobObject`; `settings.json` danificado: `1ae897a`.
  - Teste do glossário danificado; caminho inexistente na importação: `7ce745c`.
  - Tabela de métricas diferente do JSON: tabela gerada do JSON.
  - `RecipesView.test.tsx` com fim de linha trocado: arquivo restaurado.
  - Situação do ADR 0016: muda para aceito no merge.
- **Ciclo 2: APROVADA**, sem achado bloqueante.
  - O auditor conferiu os 10 apontamentos do ciclo 1 no código.
  - Ele rodou o `cargo xtask verify` completo sobre `bfefc65`, com exit code 0 (`logs/auditoria-06-c2-verify.log`): 385 testes Rust, Vitest com 149 testes em 27 arquivos e 13 testes do Playwright, com a timeline incluída. Esse run sobrescreveu o `logs/verify.log` do desenvolvedor, do qual resta o resumo em `logs/s6-verify2.log`, também com tudo ok.
  - Achados não bloqueantes, todos tratados antes do merge:
    - resultado e ciclo 2 deste relatório: preenchidos;
    - a nota do S6-A5 no JSON fala em 61 itens, e a tabela tem 62, porque o B7 (humano, resolvido) entrou depois da medição;
    - o commit 378aaec faltava na tarefa S6-T12 de `PROGRESSO.md`: incluído;
    - o `explorer` de "abrir pasta" fora do Job Object e a busca de mídia movida sem cancelamento: exceções registradas no ADR 0016, item 26;
    - ADR 0016: aceito.
