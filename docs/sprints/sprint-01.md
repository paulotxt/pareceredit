# Sprint 1 — Esqueleto ponta a ponta

- **Período:** 2026-12-09
- **Branch:** `sprint/01-importar-ver-exportar`
- **Resultado:** todos os critérios cumpridos. As duas primeiras auditorias reprovaram a sprint e a terceira aprovou; as correções estão na seção "Auditoria". Os limites de método das medições estão no ADR 0010 e na seção "Pendências".

## O que foi feito

1. **Sondagem e classificação** (`ae-media/src/probe.rs`, `ae-core/src/media.rs`): ffprobe em JSON, com detecção de VFR, HDR (HLG, PQ, Dolby Vision), rotação, várias faixas de áudio, taxas de amostragem diferentes, pasta do OneDrive e arquivo só na nuvem.
2. **Projeto em SQLite** (`ae-store`): modo WAL, migrações, cinco backups rotativos, `fast_hash` por conteúdo e cache endereçado por chave. Um teste mata o processo no meio da importação e reabre o projeto.
3. **Gerenciador de tarefas** (`ae-tasks`): fila com prioridade, limites por classe de recurso, cancelamento, progresso e eventos.
4. **Proxy** (`ae-media/src/proxy.rs`, `transcode.rs`, `encoder.rs`): H.264 a 720 de altura, taxa constante, GOP de 0,5 s, tone mapping de HDR (`zscale` + `mobius`), encoder de hardware com fallback e escrita atômica.
5. **Miniaturas** em sprite, cortadas do proxy.
6. **Exportação sem edição** (`ae-export`): nunca grava por cima da fonte, e o arquivo só chega ao destino depois de validado (streams, duração com tolerância de 1 quadro, 5 pontos decodificados).
7. **Shell Tauri**: comandos de projeto, importação, tarefas e exportação; eventos por um único `Channel<AppEvent>`; protocolo `stream://`; logs em arquivo e "Exportar diagnóstico".
8. **Interface**: tela inicial com projetos recentes, importação por diálogo, pasta e arrastar, biblioteca de mídia, player sobre o proxy com timecode e atalhos (espaço, J/K/L, setas), tira de miniaturas, painel de informações com avisos, lista de tarefas com progresso e cancelamento, avisos de erro, configurações e botão Exportar (Ctrl+E).
9. **CLI `ae`**: `probe`, `import`, `proxy`, `export` e `encoders`, com saída em JSON.
10. **`cargo xtask accept --sprint 1`**, medindo S1-A1 a S1-A5 pela CLI, pelo app real e pelo Playwright.
11. **Pendências da auditoria da Sprint 0**: erro claro quando `LOCALAPPDATA` não existe; a métrica de dados passa a vigiar todo o `%LOCALAPPDATA%`; a sonda de layout confere também a barra superior.
12. **Fixtures na versão 2**, com o gabarito de classificação por arquivo e a luminância de referência SDR da fixture HDR.
13. **ADR 0010** e o índice de ADRs em `docs/DECISOES.md`.
14. **Sonda de fluxo no app real** (`PARECEREDIT_PROBE_FLOW`): o webview percorre criar projeto, importar, proxy, tocar, exportar, diagnóstico e reabrir pelos comandos da interface, e o `accept` confere o resultado de fora.
15. **Aviso nativo de falha ao iniciar**, com texto do catálogo pt-BR.

## Arquivos criados e alterados

Lista completa: `git diff --name-status main..sprint/01-importar-ver-exportar`.

| Área | Arquivos |
|---|---|
| `(raiz)` | 2 |
| `apps/desktop` | 44 |
| `crates/ae-cli` | 2 |
| `crates/ae-core` | 3 |
| `crates/ae-export` | 5 |
| `crates/ae-media` | 12 |
| `crates/ae-store` | 6 |
| `crates/ae-tasks` | 3 |
| `docs` | 6 |
| `xtask` | 6 |

89 arquivos em relação ao `main`.

Principais arquivos novos:

- `crates/ae-media/src/{probe,proxy,transcode,encoder,thumbnails,atomic}.rs`
- `crates/ae-store/src/{project,fast_hash,cache}.rs` e `crates/ae-store/tests/project.rs`
- `crates/ae-tasks/src/manager.rs`
- `crates/ae-export/src/{export,validate}.rs` e `crates/ae-export/tests/export.rs`
- `crates/ae-cli/src/main.rs`
- `apps/desktop/src-tauri/src/{commands,state,dto,paths,diagnostics,import,recent,stream}.rs`
- `apps/desktop/src/features/{layout,media,player,project,settings,tasks,timeline}/`
- `apps/desktop/src/{lib/backend.ts,store/app.ts,test/fixtures.ts}`, `apps/desktop/src/features/probe/flowProbe.ts` e `apps/desktop/e2e/proxy-progress.spec.ts`
- `xtask/src/sprint01.rs`
- `docs/adr/0010-decisoes-da-sprint-1.md`

## Resultados

### `cargo xtask verify`

Exit code 0 depois das correções da segunda auditoria: rustfmt, clippy, testes Rust, ESLint, typecheck, Prettier, Vitest (28 testes), Playwright (2 testes), licenças do npm e `cargo deny`. Log em `logs/verify.log`.

### `cargo xtask accept --sprint 1`

Máquina: i7-1165G7, Iris Xe, Windows 10, FFmpeg 9.1. Métricas completas em [`sprint-01-metricas.json`](sprint-01-metricas.json).

| Item | Medido | Meta | Passou | Observação |
|---|---|---|---|---|
| `S1-A1` Fixtures importadas e lidas de volta do projeto como no gabarito | 8 of 8 | = 8 | sim | vfr, hdr, rotation, audio tracks and coded size read back from the project file; 8 assets stored |
| `S1-A2` Luminância do proxy HDR contra a referência SDR | -3,208 % | within +-10 | sim | proxy 121.8, reference 125.8 (8-bit luma, fixture hdr_hlg) |
| `S1-A3-sondagem` Abrir e sondar, pior arquivo | 0,062 s | < 2 | sim | slowest: uhd; 8 files |
| `S1-A3-proxy` Proxy de 10 min em 1080p30, fração da duração | 0,098 x | <= 0.5 | sim | 59 s with h264_qsv (hardware), encoder detection included; proxy of 153 MB; synthetic source (testsrc2) |
| `S1-A4` Fixtures exportadas e validadas | 8 of 8 | = 8 | sim | streams, duration within 1 frame and 5 decoded points |
| `S1-app-fluxo` Fluxo completo no app real (criar, importar, proxy, tocar, exportar, reabrir, segundo projeto) | 9 of 9 | = 9 | sim | 9 passos; detalhe de cada um no JSON |
| `S1-A5-ram` RAM ociosa (app + WebView2) | 107,34 MB | < 300 | sim | 7 processes, 20 s after start, debug build, no project open |
| `S1-INV-dados` Entradas em `%LOCALAPPDATA%` e `%APPDATA%` fora de `ParecerEdit` | 0 entries | = 0 | sim | 197 files under ParecerEdit; both folders started empty for the runs |
| `S1-A5-longtasks` Maior tarefa na thread principal durante o proxy | 0 ms | <= 50 (no long task) | sim | 182 progress events in 8.7 s (21 per second), 0 long tasks; control block of 120 ms seen as 120 ms; Edge with simulated IPC |

Exit code 0, em duas execuções seguidas. `fixtures unchanged: true`.

### `cargo xtask accept --sprint 0`

Repetido por causa das mudanças nas sondas (commit `95b0d2e` e correções da auditoria): exit code 0, 14 de 14 itens. `S0-A2` passou a conferir 6 regiões (a barra superior entrou) e encontrou as 6; `S0-INV-dados` encontrou 0 entradas fora de `ParecerEdit` nas pastas de dados isoladas.

## Critérios de aceite

| Critério | Situação | Evidência |
|---|---|---|
| C1 | cumprido | `cargo xtask verify` com exit code 0 |
| C2 | cumprido | busca por `todo!(`, `unimplemented!(`, `TODO` e `FIXME` no código de produção sem resultado |
| C3 | cumprido | `fixtures unchanged: true` nos dois `accept` |
| C4 | cumprido | este relatório e `docs/PROGRESSO.md` |
| C5 | cumprido | todos os textos novos estão em `pt-BR.json`; os testes de componente procuram os textos pelo catálogo |
| S1-A1 [M] | cumprido | métrica `S1-A1` |
| S1-A2 [M] | cumprido | métrica `S1-A2` |
| S1-A3 [M] | cumprido | métricas `S1-A3-sondagem` e `S1-A3-proxy` |
| S1-A4 [M] | cumprido | métrica `S1-A4` |
| S1-A5 [M] | cumprido | métricas `S1-A5-ram` e `S1-A5-longtasks` |
| S1-A6 | cumprido | `crates/ae-store/tests/project.rs`: `closing_and_reopening_restores_everything` e `killing_the_process_does_not_corrupt_the_project` |

## Auditoria

**Primeira auditoria (commit `f2cb3f6`): REPROVADA.** O `verify` e o `accept` passaram, mas o auditor apontou:

| # | Apontamento | Correção |
|---|---|---|
| 1 | O fluxo do app real nunca foi executado: o accept media tudo pela CLI e os testes de interface usavam IPC simulado | Sonda de fluxo no app real e métrica `S1-app-fluxo` |
| 2 | C5: rótulos "Video" e "Text" dos diálogos e nome do diagnóstico fixos em `backend.ts` | Chaves `dialogs.*` em `pt-BR.json` |
| 3 | `S1-A1` comparava o que o `ae import` imprimia, não o que foi gravado | `ae list` reabre o projeto e o accept compara os assets lidos |
| 4 | A validação comparava só a duração do contêiner | Compara também a duração do stream de vídeo (`validate.rs`, com teste) |
| 5 | Long tasks sem controle positivo; taxa real de 21 eventos por segundo, não 30 | O teste bloqueia a thread por 120 ms e exige a detecção; ADR corrigido |
| 6 | Erro de `LOCALAPPDATA` ausente invisível no release | Caixa de diálogo nativa em `main.rs` |
| 7 | O accept da Sprint 1 não repetia o invariante de `%LOCALAPPDATA%` | Métrica `S1-INV-dados` |
| 8 | Relatório listava `cancel.rs` como novo; diário e tabela do `PROGRESSO.md` incompletos | Corrigidos |
| 9 | Exceção do SQLite à regra de caminho para biblioteca C sem registro | ADR 0010, item 9 |

**Segunda auditoria (commit `17de1ec`): REPROVADA.** O `verify` passou; o `accept --sprint 1` saiu com exit 1 na execução do auditor (`S1-app-fluxo`: projeto sem proxy gravado). Sete dos nove apontamentos anteriores foram dados como resolvidos.

| # | Apontamento | Correção |
|---|---|---|
| 1 | Com o proxy já no cache, `ensure_derived` voltava cedo e o projeto ficava com `"proxy": null` | `state.rs`: a referência é gravada também quando o proxy vem do cache; a sonda ganhou o passo "segundo projeto reusa o cache" e o accept confere os dois projetos |
| 2 | O accept rodava o app sobre os dados reais do usuário, então o resultado dependia de execuções anteriores e a lista de recentes do usuário recebia o projeto da sonda | `fresh_app_data`: `LOCALAPPDATA` e `APPDATA` do app apontam para pastas vazias em `target/accept`; o accept exige exatamente um proxy no cache; passou duas vezes seguidas |
| 3 | Relatório e `PROGRESSO.md` com contagens e commit desatualizados | Corrigidos; a tabela de arquivos é gerada do `git diff` |
| 5 | Versão do Windows com caractere quebrado no diagnóstico | Só o número do build é mantido (`windows_build`, com teste) |
| 6 | A linha "closed" nunca chegava ao log | O log é fechado no evento `Exit` do Tauri |
| 7 | Espaços sobrando na nota de uma métrica | Corrigido |
| 10 | Checagem de fora do exportado olhava só codec e duração do contêiner | Confere também a faixa de áudio e a duração do stream de vídeo |

Os itens 4, 8 e 9 da segunda auditoria (não bloqueantes) ficaram como pendências, abaixo.

**Terceira auditoria (commit `b0540c0`): APROVADA**, sem ressalvas. O auditor rodou o `verify` (exit 0) e o `accept --sprint 1` duas vezes seguidas sem limpar nada (exit 0 nas duas, 9 de 9 itens), deu os três apontamentos bloqueantes como resolvidos e conferiu por fora que os dados reais do app não foram tocados. Melhorias não bloqueantes que ele deixou, a tratar na Sprint 2:

1. A métrica de dados (`data_folder_metric`) só enxerga gravações feitas pelas variáveis de ambiente. Uma gravação pela API de pastas conhecidas do Windows cairia na pasta real e a métrica passaria. Exigir que `webview/EBWebView` exista na pasta isolada e comparar o topo das pastas reais antes e depois.
2. O passo "segundo projeto" da sonda confere "nenhuma tarefa na fila" cedo demais para pegar uma tarefa enfileirada depois do evento. Esperar um pouco e consultar `tasksSnapshot`, ou comparar a data do proxy.
3. O caminho do proxy vindo do cache (`state.rs`) só é coberto pela sonda; falta teste unitário.

## Problemas encontrados

- **Vulnerabilidade no SQLite embutido** (RUSTSEC-2026-0459, CVE-2026-119375): o `cargo deny` reprovou o `verify` completo no fim da sprint. O `rusqlite` subiu de 0.40.2 para 0.43.0, que embute um SQLite corrigido (commit `e689147`). O `verify --quick` não roda o `cargo deny`, por isso a falha só apareceu no `verify` completo.
- **Tone mapping:** em HLG, `hable` escurece a imagem em 19% e `mobius` com os parâmetros padrão em 11%, fora da meta de ±10%. A cadeia adotada é `mobius` com joelho 0,7 e branco de referência em 203 nits.
- **Primeira compilação do shell** com as dependências novas levou 28 minutos nesta máquina. As seguintes são incrementais.
- **Tipos gerados:** `f64` vira `number | null` nos bindings do tauri-specta. Os DTOs passaram a usar `u32` (ADR 0010).
- **Leitura do progresso no teste de long tasks:** a primeira versão lia a barra antes de o React desenhar o último evento e via 99%. O teste agora espera o desenho.
- **`pnpm exec prettier <caminho>` falha no Git Bash** (o caminho é convertido). Usa-se `pnpm run format`.

## Pendências

- **Long tasks medidas fora do app real.** O critério S1-A5 pede o Playwright, e é assim que está: Edge com o IPC simulado, a 30 eventos por segundo. Não cobre o custo de decodificar vídeo no player ao mesmo tempo (ADR 0010).
- **RAM ociosa medida no build de debug** e sem projeto aberto.
- **Proxy de 10 minutos medido numa fonte sintética** (`testsrc2`), mais fácil de decodificar que vídeo de câmera. Vídeos reais do usuário entram nas métricas a partir da Sprint 3.
- **O app não foi usado à mão.** O fluxo completo roda no app real pela sonda (`S1-app-fluxo`), com uma fixture sintética de 44 s. Arrastar e soltar, os diálogos de arquivo, os atalhos do player e o cancelamento de tarefa pela interface não são exercitados pela sonda; têm só testes de componente.
- **A duração do vídeo não é validada quando a fonte não a registra por stream** (MKV e WebM, o padrão do OBS). Nesses casos vale só a duração do arquivo. Contar quadros ou ler a tag `DURATION` resolve; fica para a Sprint 2, junto com os cortes.
- **Os testes Rust deixam pastas `pareceredit-*-<pid>` em `%TEMP%`.**
- **Templates, Receitas e Histórico** aparecem na sidebar e levam a telas vazias, como na Sprint 0 (a especificação pede o layout completo desde o início). Avaliar feature flag quando as telas existirem.
- **As execuções do accept anteriores ao isolamento** deixaram o projeto da sonda em `%APPDATA%\ParecerEdit\recent.json` e cache em `%LOCALAPPDATA%\ParecerEdit` desta máquina; da Sprint 0 sobrou também `%LOCALAPPDATA%\com.pareceredit.app`. Não foram apagados (fora da pasta do projeto); podem ser removidos pelo usuário.
- **A métrica de dados** vale para `%LOCALAPPDATA%` e `%APPDATA%` (pastas isoladas e vazias no início). O que o app grava em `%TEMP%` não é medido.
- **A CLI não recebe pastas** no `import`; a busca recursiva existe só no app (`src-tauri/src/import.rs`).
- **CI do GitHub Actions** continua sem conferência (`gh` sem login).
- **Bloqueios humanos** B1 a B3 em `docs/BLOQUEIOS.md` seguem abertos.
