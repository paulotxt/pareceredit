# Sprint 11 — Estabilidade da v2 e release 2.0

- **Período:** 2026-12-15 a 2026-12-16
- **Branch:** `sprint/11-v2-release`
- **Resultado:** CONCLUÍDA. O 2º ciclo de auditoria aprovou sobre 34b62a1, sem ressalvas. Os critérios S11-A1 e S11-A2 passaram no `accept` completo, com exit code 0. O S11-A3, o relatório final, é impresso depois do merge e da tag `v2.0.0` (ADR 0023, item 19). Três métricas da regressão reprovam com a ressalva que o ADR 0023 fixou antes de medir, e a condição de cada ressalva foi conferida na mesma rodada.

## O que foi feito

Pela ordem das tarefas de `docs/PROGRESSO.md`. As regras de medição estão no ADR 0023, escrito antes de medir (e33f879), com as notas de cada tarefa.

1. **Regras (S11-T01, e33f879).**
   - Regressão das Sprints 1 a 10 num JSON só, sem regravar os históricos.
   - Mapa de ressalvas, com a condição de cada uma.
   - Perfil de memória e CPU, com o limite de RAM da §12.
   - Instalação da v2 sobre o instalador da v1 gravado na Sprint 6.
   - Relatório final, revisão de UX e a conferência da Sprint 7 por esta auditoria.
2. **Regressão (S11-T02, eb8ab82 e 1d6e310).**
   - `xtask/src/sprint11.rs` chama em sequência as funções de medição de `accept --sprint 1` a `accept --sprint 10`, sem mudar nenhum limite. Uma sprint que falha vira métrica reprovada, e a regressão segue.
   - Cada critério [M] das Sprints 1 a 10 precisa de pelo menos uma métrica com o seu id.
   - Sonda de teto de quadros nova, `apps/desktop/e2e/fps-ceiling.spec.ts`: uma página vazia no mesmo Edge, medida logo antes de cada timeline de 60 fps.
   - A primeira rodada achou quatro falhas de harness, corrigidas no harness (ver "Problemas encontrados").
3. **Perfil de memória e CPU (S11-T03, 227693a, 9da2061 e bb5437c).**
   - Projeto de 10 min em 1080p30, feito a partir da `fala-base.mp4` repetida e escalada, com cortes, legendas Kinetic, cadeia de voz (podcast), música com ducking, 10 efeitos sonoros, B-roll, reenquadramento 9:16, LUT com cor e kit com logo, abertura e encerramento.
   - A exportação pela CLI roda num Job Object. `xtask/src/memory.rs` ganhou o tempo de CPU somado do job (`JobObjectBasicAccountingInformation`).
   - A montagem do perfil achou dois defeitos do produto, corrigidos com teste (9da2061; ver "Problemas encontrados").
4. **Revisão de UX (S11-T04, 1c662ce).**
   - `src/i18n/keys.test.ts`: toda chave de texto usada no código existe em `pt-BR.json`, e nenhuma chave do arquivo fica sem uso.
   - `src/lib/shortcuts.ts`: um mapa único de atalhos alimenta os handlers e a lista mostrada ao usuário. `shortcuts.test.ts` confere que não há colisões.
   - Diálogo novo `ShortcutsDialog.tsx`, aberto pela paleta de comandos.
   - Todo `ErrorCode` e todo tipo de tarefa têm texto, e os testes conferem isso.
5. **Versão 2.0.0 e instalação sobre a v1 (S11-T05, 227693a e bb5437c).**
   - Versão 2.0.0 no workspace Cargo, no `ae-store`, no app Tauri e no `package.json`. O `tauri.conf.json` não fixa versão própria, então o Tauri usa a do `Cargo.toml` do app.
   - `ae_store::SCHEMA_VERSION` (`MIGRATIONS.len()`), usado na migração, na abertura e no teste.
   - `xtask/src/upgrade.rs`: instala a v1, cria o estado com a própria v1, instala a v2 por cima e confere projetos e configurações (ADR 0023, itens 13 a 18, com a nota do item 17).
6. **Documentação do usuário (S11-T06, fb6dd15 e bb5437c).**
   - Página nova `docs/usuario/novidades-2.0.md`: o que a v2 soma, como atualizar da 1.0 e o que não volta para a 1.0.
   - `docs/usuario/atalhos.md` atualizada com o mapa único, e um link no `README` do usuário.
7. **Fechamento (S11-T07).** `verify` e `accept` completos, este relatório, auditoria, merge e tags.

## Resultados

`cargo xtask accept --sprint 11` sobre 97b34bc (log em `logs/accept-s11c.log`; métricas em `docs/sprints/sprint-11-metricas.json`): exit code 0, 110 métricas, 107 aprovadas e 3 com ressalva, fixtures sem mudança.

| Critério | Medição | Alvo | Resultado |
|---|---|---|---|
| S11-A1 | 104 métricas de 29 critérios [M] das Sprints 1 a 10; nenhuma reprovada sem ressalva; nenhum critério [M] sem métrica | 0 problemas | ok |
| S11-A2 | 1 (todos os passos do ADR 0023, itens 13 a 18) | 1 | ok |
| S11-perfil-ram | pico de 733,1 MiB no job; maior processo 717 MiB; `ae` com 86 MiB | ≤ 1536 MiB (§12) | ok |
| S11-perfil-cpu | 91,7 s de CPU; 131 s de relógio para 481 s exportados (0,27× a duração), com `h264_nvenc` | registro, sem limite (ADR 0023, item 12) | registrado |
| S11-teto-fps-s2 | 59,99 fps na página vazia, antes do S2-A7-timeline | diagnóstico | registrado |
| S11-teto-fps-s8 | 56,37 fps na página vazia, antes do S8-A3 | diagnóstico | registrado |

### Ressalvas aplicadas pelo mapa do ADR 0023

| Métrica | Medição | Alvo | Ressalva | Condição na mesma rodada |
|---|---|---|---|---|
| S5-A2-speech | −1,030 LU | ±1,0 LU | ADR 0015, item 37 | `S5-A2-speech-vs-clean` passou: −0,227 LU |
| S8-A3 | 56,865 fps | ≥ 58 fps | B7 e B9: teto de quadros da máquina | a sonda de teto deu 56,37 fps, abaixo de 58 |
| S9-A3-picture | 1,220 % | ≤ 1 % | ADR 0020, item 24, nota da S9-T07 | `S9-A3-speech` 0,584 %, `S9-A3-hlg` 0,437 % e `S9-A3-paridade` 0,156 % passaram |

Na mesma rodada, o S2-A7-timeline deu 59,995 fps, com a sonda a 59,99 fps. A timeline de 6 faixas do S8-A3 ficou 0,5 fps acima da página vazia medida logo antes dela. Ou seja, o que a segurou foi o teto da máquina naquele momento.

### Instalação da v2 sobre a v1 (S11-A2)

- **Instalador da v1:** `target/accept/v1-installer/ParecerEdit_1.0.0_x64-setup.exe`, SHA-256 `c2ec26288facdd45dfe8da4a7bdeda18015e814ed17ab5937b9ff9bdcf47dc84`.
  - Foi gravado em 2026-12-11 às 10:32, depois do último commit de código da Sprint 6 (378aaec, 10:23) e antes da tag `v1.0.0` (12:33).
  - `git diff 378aaec v1.0.0` fora de `docs/` é vazio, então o instalador é o código da `v1.0.0`.
- **Passos medidos:**
  1. A v1 instalada diz `ae 1.0.0`, e o app da v1 abriu.
  2. A CLI da v1 fez um projeto com 7 operações, `user_version` 3.
  3. A v2 instalada por cima diz `ae 2.0.0` e lista as mesmas 7 operações. Operações, revisão e histórico de desfazer ficaram iguais aos da v1.
  4. O `user_version` continua 3, que é o da v2: o schema não mudou (ADR 0023, nota do item 17).
  5. O app da v2 abriu com as mesmas pastas. As configurações no formato da v1 (modelo, limite do cache e encoder) foram preservadas, sem cópia `.damaged`.
     - O app da v1 não grava configurações sozinho, só quando o usuário muda uma preferência. Na rodada, ele abriu e não gravou nada ("arquivo gravado pela v1 ao abrir: false"), e o teste escreveu o `settings.json` no formato da v1 (ADR 0023, nota sobre o item 15).
     - O app da v2 lê as configurações depois da linha de log que o teste espera. Por isso, a leitura do arquivo da v1 pela v2 é provada pelo teste de unidade `the_settings_file_of_the_v1_is_read_with_its_values`, com os quatro campos da v1.
  6. A v2 reenquadrou o projeto em 9:16 e exportou 38,7 s.
  7. A v1 ainda abre o projeto só reenquadrado, porque o tipo `Reframe` já existia nela.
  8. Com um kit de marca aplicado pela v2, a v1 recusa o projeto com uma mensagem (`unknown variant `brand``), e a v2 continua abrindo o arquivo.
  9. A desinstalação terminou.

### Verify

`cargo xtask verify` completo sobre o código de bb5437c (log em `logs/verify11b.log`; os commits seguintes só mudam documentos): exit code 0, 11 de 11 passos.

- `cargo test`: 569 testes, 0 falhas, 5 ignorados.
- Vitest: 222 testes em 41 arquivos.
- Playwright: 23 testes e 2 pulados, que só rodam no `accept`: `colour-parity.spec.ts` e `fps-ceiling.spec.ts`.

Depois das correções do 1º ciclo de auditoria, o `verify` completo rodou de novo sobre 8de1f88 (`logs/verify11c.log`; c5ff7e9 só muda documentos): exit code 0, 11 de 11 passos. O `cargo test` deu 570 testes, 0 falhas e 5 ignorados, com o teste novo das configurações da v1. A Vitest deu 222 testes em 41 arquivos, e o Playwright 23 testes, com os mesmos 2 pulados.

A primeira rodada completa (`logs/verify11.log`) falhou no Playwright. As duas timelines deram 56,8 e 56,6 fps, e a sonda de teto deu 56,3 fps, com outros programas abertos na máquina. Isso ficou registrado como B13. Com os programas fechados, a sonda deu 60,0 fps e o `verify` passou. Nenhum limite mudou.

## Critérios de aceite

- **S11-A1:** a regra é a do ADR 0023, itens 1 a 8. Toda métrica das Sprints 1 a 10 tem de passar ou estar no mapa de ressalvas, com a condição cumprida na mesma rodada. Todo critério [M] tem de ter métrica. Rodadas com `AE_S11_ONLY` ou `AE_S11_SPRINTS` (só para desenvolvimento) nunca passam o S11-A1.
- **S11-A2:** a regra é a do ADR 0023, itens 13 a 18, com a nota do item 17. O teste recusa rodar se o ParecerEdit estiver instalado de verdade na máquina, e a instalação vai para uma pasta de `target/` com `%APPDATA%` e `%LOCALAPPDATA%` falsos.
- **S11-A3:** o relatório final é impresso na conversa depois do merge e da tag `v2.0.0`, e o mesmo texto fica em `docs/sprints/relatorio-final.md` (ADR 0023, item 19).

## Problemas encontrados

- **Harness da primeira regressão (1d6e310).** A primeira rodada (`logs/accept-s11a.log`) reprovou quatro métricas por causa dos testes, não do produto:
  - O S2-app-fluxo contava o estilo de legenda do kit da Sprint 10 como borda ajustada.
  - As sondas do S3 e do S4 exigiam 6 templates, e agora são 9.
  - O S6-A5 achou B8 e B10 sem classificação em `docs/v1-pendencias.md`.

  Tudo foi corrigido no harness e nos documentos, com nota no ADR 0023. Nenhum limite mudou.
- **Pasta de saída nova (9da2061).** `ae process --export <pasta nova>` falhava com "arquivo não encontrado" quando o projeto tinha música ou sobreposição. A conferência "a saída não é uma fonte" resolvia uma pasta que ainda não existia. Agora a pasta é criada antes. O teste `the_music_exports_into_a_folder_that_does_not_exist_yet` falha sem a correção e passa com ela.
- **Fontes na exportação pela CLI (9da2061).** A CLI só carregava as fontes com `--captions`. Um projeto com legendas falhava ao exportar sem essa opção. Agora toda exportação carrega as fontes. Essa correção não tem teste no `cargo test`: quem a cobre é o S11-perfil-ram, que põe as legendas com `--captions` e exporta, na medição, sem essa opção. O app não tinha nenhum dos dois defeitos.
- **Medidas de tempo da prévia na rodada parcial.** A rodada parcial `logs/accept-s11b.log` (`AE_S11_SPRINTS=2,3,4`, só para desenvolvimento) deixou três medidas abaixo do limite, depois de terem passado na primeira rodada:
  - S2-previa-pulos: 43 de 50, com limite de 48;
  - S2-previa-longos: 21 de 24, com limite de 23;
  - S4-A4: 94,2 %, com limite de 97 %.

  A hipótese é a carga da máquina, como no B13: as três contam quadros apresentados em tempo real pelo player. Nenhum limite mudou. A rodada válida é a completa, `logs/accept-s11c.log`, feita com os programas fechados, e nela as três passaram: 50 de 50, 24 de 24 e 100 % (ADR 0023, nota sobre a rodada parcial).
- **Teste de atualização.** A primeira versão do S11-A2 tinha dois erros:
  - Conferia o app aberto pela data do log, que o Windows só atualiza quando o arquivo fecha. Agora confere a linha `starting version="X"`.
  - Esperava que a v1 recusasse o projeto reenquadrado, mas o `Reframe` já existia na v1. Agora o teste usa um kit de marca (bb5437c).
- **Disco cheio (B12).** Depois da troca de versão, o link de um teste falhou (`LNK1318`) com 3,6 GB livres. O usuário autorizou uma limpeza única das pastas de build antigas: 947 pastas apagadas, 80 GB livres. Resolvido.
- **Teto de quadros (B13).** Ver "Verify". Resolvido com os programas fechados.
- **Arquivos com fim de linha CRLF.** Um script de edição gravou CRLF em três arquivos LF. Eles foram corrigidos antes do commit.

## Auditoria

- **1º ciclo (sobre c14f6c1): REPROVADA.** Os critérios S11-A1 e S11-A2 passaram pela medição, e a Sprint 7 foi conferida (ver abaixo). Os cinco apontamentos foram corrigidos no mesmo dia:
  1. O `PROGRESSO.md` estava desatualizado: cabeçalho de verificação, status e diário da T07. Foi atualizado, com o ciclo de auditoria.
  2. O item 15 do ADR 0023 mudou sem nota: a v1 não grava configurações sozinha. A nota foi acrescentada no ADR, aqui e no comentário de `xtask/src/upgrade.rs`, com o teste de unidade da leitura.
  3. Os rótulos das teclas dos atalhos ("Espaço", "I e O", "Shift + arrastar"…) estavam fora do i18n. Foram para `shortcuts.keys.<id>` no `pt-BR.json`, e o teste compara o texto traduzido com o guia do usuário.
  4. A instabilidade da rodada parcial não constava no relatório. Agora consta em "Problemas encontrados".
  5. O ADR dizia que as duas correções da exportação tinham teste. A das fontes não tem teste no `cargo test`, e o texto agora cita o S11-perfil-ram como cobertura.

  As correções mudam o diálogo de atalhos do app, um teste de unidade, um comentário e documentos. Nenhuma muda o que o `accept` mede: o diálogo de atalhos não entra em nenhuma métrica, e o `upgrade.rs` só mudou no comentário. Por isso, o `accept` sobre 97b34bc continua valendo. O `verify` completo foi repetido sobre o código corrigido (ver "Verify").

- **2º ciclo (sobre 34b62a1): APROVADA.** Os cinco apontamentos foram dados como resolvidos, sem problemas novos.
  - O auditor confirmou que o `accept` sobre 97b34bc continua valendo: entre 97b34bc e 34b62a1, o código só ganhou um teste, os rótulos dos atalhos foram para o i18n (com as mesmas teclas) e o `upgrade.rs` mudou só nos comentários.
  - Observação sem correção exigida: o arquivo que o teste de atualização escreve tem 3 dos 4 campos da v1. O `save` da v1 gravaria também `"ffmpeg_folder": null`, e com `#[serde(default)]` o resultado é o mesmo.

## Sprint 7

O ADR 0023, item 9, pede que esta auditoria confira o item que ficou aberto na Sprint 7: o `PROGRESSO.md` corrigido depois do 3º ciclo. As métricas da Sprint 7 passaram na regressão desta sprint. O auditor confirmou a correção no 1º ciclo, e a linha da Sprint 7 em `docs/PROGRESSO.md` passou a dizer "APROVADA COM RESSALVAS (conferida pela auditoria da Sprint 11, ADR 0023)".

## Pendências

- **Bloqueios humanos abertos** (`docs/BLOQUEIOS.md`): B1, B2, B3, B5, B6, B8 e B10. Nenhum critério da Sprint 11 depende deles.
- **Lacunas da v1** listadas em `docs/v1-pendencias.md`, como P03.
- **Teto de quadros da máquina:** as timelines a 60 fps dependem de a máquina não estar ocupada. Com outros programas abertos, a página vazia já fica abaixo de 58 fps.

## Arquivos criados e alterados

Lista de `git diff --name-status main...HEAD`, com este relatório (37 arquivos).

- **Novos (11):**
  - `apps/desktop/e2e/fps-ceiling.spec.ts`
  - `apps/desktop/src/features/layout/ShortcutsDialog.tsx`
  - `apps/desktop/src/i18n/keys.test.ts`
  - `apps/desktop/src/lib/shortcuts.test.ts`
  - `apps/desktop/src/lib/shortcuts.ts`
  - `docs/adr/0023-decisoes-da-sprint-11.md`
  - `docs/sprints/sprint-11-metricas.json`
  - `docs/sprints/sprint-11.md`
  - `docs/usuario/novidades-2.0.md`
  - `xtask/src/sprint11.rs`
  - `xtask/src/upgrade.rs`
- **Alterados (26):**
  - `Cargo.lock`
  - `Cargo.toml`
  - `apps/desktop/package.json`
  - `apps/desktop/src-tauri/Cargo.toml`
  - `apps/desktop/src-tauri/src/settings.rs`
  - `apps/desktop/src/features/layout/AppShell.tsx`
  - `apps/desktop/src/features/probe/flowProbe.ts`
  - `apps/desktop/src/i18n/locales/pt-BR.json`
  - `crates/ae-batch/src/pipeline.rs`
  - `crates/ae-batch/tests/music.rs`
  - `crates/ae-cli/src/main.rs`
  - `crates/ae-store/Cargo.toml`
  - `crates/ae-store/src/lib.rs`
  - `crates/ae-store/src/project.rs`
  - `docs/BLOQUEIOS.md`
  - `docs/DECISOES.md`
  - `docs/PROGRESSO.md`
  - `docs/usuario/README.md`
  - `docs/usuario/atalhos.md`
  - `docs/v1-pendencias.md`
  - `xtask/Cargo.toml`
  - `xtask/src/accept.rs`
  - `xtask/src/main.rs`
  - `xtask/src/memory.rs`
  - `xtask/src/sprint02.rs`
  - `xtask/src/sprint06.rs`
