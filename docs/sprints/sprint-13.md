# Sprint 13 — Sequência de vários vídeos

- **Branch:** `sprint/13-sequence`, a partir de `main` com a Sprint 12
- **Período:** 2026-12-16 a 2026-12-18
- **Decisões:** [ADR 0025](../adr/0025-decisoes-da-sprint-13.md), com as regras de medição fixadas antes de qualquer código e os esclarecimentos de cada tarefa gravados antes do código dela
- **Pedido:** `DECISOES.md`, item 15 (vários vídeos em sequência, com dividir, reordenar, apagar com ripple e aparar)
- **Documentação do usuário:** [Sequência de vários vídeos](../usuario/sequencia.md)

## O que foi feito

1. **Prova do player (S13-T01).** Dois `<video>` alternados, o que toca e o que espera já posicionado. No Edge, 900 emendas entre proxies de 30 e 25 fps deram 0 quadros errados e 100 % em dia (atraso máximo de 0,82 quadro). O controle sem espera deu de 80 % a 86 %. A alternativa do item 13 (proxy da sequência renderizado) não foi necessária.
2. **Modelo (S13-T02).** `OpKind::Clip` (entrada e saída na fonte, `rank` com folga de 2^20), `Anchor::Sequence` com `asset_id` nulo, e `ae_core::sequence::SequenceMap`, com testes de propriedade. A posição de um clipe nunca é gravada: é a soma das durações de saída dos anteriores. O esquema do projeto não mudou.
3. **Comandos (S13-T03).** Crate `ae-sequence`: montar, começar por arrasto, desfazer (apaga também as operações da sequência inteira), inserir, mover, aparar, dividir, apagar e cortar um trecho, todos pela pilha de desfazer do projeto. Importar com sequência acrescenta um clipe no fim. Comandos do app e `ae sequence` na CLI.
4. **Timeline da sequência (S13-T04).** `SequenceTimeline.tsx`, com clipes de vários vídeos, miniaturas, emendas, ripple, ímã, aparar, dividir, apagar e trecho. Arrastar da lista usa eventos de ponteiro (`videoDrag.ts`). O espelho `sequence.ts` é comparado ao microssegundo com um gabarito escrito pelo Rust.
5. **Player da sequência (S13-T05).** `sequenceEngine.ts` e `SequencePlayer.tsx`, pela prova. A prévia mostra a imagem e o som dos proxies; os controles que valem só na prévia de um vídeo ficam desativados, com dica. Sonda do app `PARECEREDIT_PROBE_SEQUENCE` para o S13-A1.
6. **Exportação (S13-T06).** Um segmento por clipe, pelo pipeline do seu vídeo, levado ao formato da sequência com barras. Os segmentos são emendados por cópia (concat), num codificador só, conferidos pelo ffprobe antes da emenda. O som de cada segmento sai em WAV, cortado na borda acumulada de amostras, e a sequência inteira é normalizada uma vez. As vinhetas do primeiro clipe entram uma vez cada. O formato da sequência fica nas configurações do projeto, com lados pares.
7. **Música da sequência (S13-T07).** Uma faixa de música da sequência, com ducking próprio, que abaixa sob a fala de cada clipe. A fala e a música andam com os quadros em que cada clipe começa no arquivo exportado. Seção "Música da sequência" no painel de faixas e `ae sequence music` na CLI.
8. **Intercâmbio (S13-T08).** `ae_interop::Edit`, com várias fontes. O arquivo de um vídeo ficou igual byte a byte. Cada clipe entra com os mesmos quadros da exportação (`TimeMap::within`). No app, "Exportar sequência" oferece os três formatos; na CLI, `ae sequence interchange`.

## Resultados

### Rodada depois do 1º ciclo da auditoria, sobre 1e707b3

- `cargo xtask verify` (completo): exit code 0, 11 de 11 passos (`logs/verify13b.log`).
- `cargo xtask accept --sprint 13`: exit code 0, 7 de 7 (`logs/accept-s13f.log`, `docs/sprints/sprint-13-metricas.json`):
  - S13-A1 50 de 50, 0 errados, atraso de 0,29 a 0,81 quadro (controle 42 de 50);
  - S13-A2 6 de 6 (575 de 575 quadros, −16,0 LUFS);
  - S13-A3 3 de 3, com o S10-A1 pela regra dele;
  - S13-A4 60,0 fps, 300 quadros, nenhum acima de 25 ms (teto 60,0);
  - S13-A5 6 de 6.

### Rodada final sobre fe51e62, com o ambiente livre

- `cargo xtask verify` (completo): exit code 0, 11 de 11 passos (`logs/verify13.log`). Inclui `cargo test`, Vitest, Playwright com os testes de quadros, `cargo deny` e as licenças.
- `cargo xtask accept --sprint 13`: exit code 0, 7 métricas, 7 aprovadas (`logs/accept-s13e.log`, `docs/sprints/sprint-13-metricas.json`):
  - **S13-A1:** 50 de 50 passagens entre vídeos em dia, 0 quadros errados, atraso de 0,29 a 0,81 quadro. Controle sem espera, só registrado: 32 de 50, atraso de −1,21 a −0,20;
  - **S13-A2:** 6 de 6. 575 quadros para 575 esperados; os 4 lados de emenda no quadro certo (maior diferença 0,34); o controle de 1 quadro para trás e para a frente reprovado em todos os lados; −16,0 LUFS; fontes intactas; um corte aceito dentro de cada clipe; 3 segmentos conferidos antes da emenda;
  - **S13-A3:** 3 de 3 taxas (30, 25 e 30000/1001 fps), com 7 clipes de 3 fontes e os três controles vistos nos três formatos. No mesmo teste, os 20 casos do S10-A1 passaram pela regra dele, com a fixture real. O teste com arquivos reais (`ae-batch`) também passou;
  - **S13-A4:** 60,0 fps (59,999), 299 quadros, 95 % em até 16,8 ms, nenhum acima de 25 ms. Teto da página vazia logo antes: 60,0 fps;
  - **S13-A5:** 6 de 6, com a CLI v2.0.0 compilada da tag: o projeto da v2.0.0 abre igual; os cortes editados pela versão nova são lidos pela v2.0.0; com uma sequência, a v2.0.0 recusa com mensagem e exit diferente de zero; depois de "Desfazer a sequência", ela lê o projeto de novo.

### Outras provas

- **S10-A1 sem mudança:** o arquivo de teste de antes da S13-T08 (`git show b9f05ed:crates/ae-interop/tests/roundtrip.rs`), sem nenhuma alteração, rodou contra os escritores novos: 20 casos, os 2 da fixture real incluídos (`logs/s10a1-old-test.log`).
- **Arquivo de um vídeo igual:** os três formatos ficaram iguais byte a byte em 36 casos, contra arquivos gravados antes da mudança.
- **Ducking da música da sequência:** no teste de integração, a música mede −36,8 dB antes da fala, −41,0 dB na rampa e −51,9 dB sob a fala, 15,1 dB de ducking, com o ataque antes da emenda.
- **Prova do player (S13-T01):** 900 emendas, 0 quadros errados, atraso máximo de 0,82 quadro.

### O app da v2.0.0 com um projeto com sequência (ADR 0025, item 23, só observado)

- **Montagem:**
  - o instalador `ParecerEdit_2.0.0_x64-setup.exe` foi instalado em `target/accept/s13-v2app`, com `%APPDATA%` e `%LOCALAPPDATA%` falsos e sem atalhos, como no S11-A2;
  - esse instalador foi gerado às 15:27 de 2026-12-16, antes da tag v2.0.0. O único commit de código entre os dois (8de1f88) mexe nas teclas de atalho e nas configurações, não na abertura de um projeto.
- **Projeto:** uma cópia do projeto da rodada do S13-A5, com a sequência montada pela versão nova, aberta pela lista de projetos recentes. A página foi conduzida pelo protocolo de depuração do WebView2.
- **O que o app da 2.0.0 mostrou:**
  - o projeto abre, com o vídeo, a ficha dele e as tarefas de proxy e de análise concluídas;
  - logo depois, dois avisos "Algo deu errado", "Erro interno. Exporte o diagnóstico em Configurações.", com o detalhe técnico `stored data is not valid: unknown variant `clip`, ...`. O log registra os dois avisos (`command failed code=Internal`);
  - o painel de cortes mostra "Nenhum corte sugerido ainda", embora o projeto tenha cortes aceitos: a 2.0.0 não consegue ler as operações.
- **Arquivo do projeto:** a 2.0.0 gravou nele, pelo WAL do SQLite (`-wal` e `-shm`), sem mexer na sequência. A conferência compara as tabelas de uma cópia sem o `-wal` com as de uma cópia com ele (o arquivo principal sozinho não mostra nada em modo WAL):
  - **mudaram:** `media_asset.proxy` (de nulo para o proxy que ela gerou no cache falso) e um `analysis_record` (a análise de cenas). Ela também criou um backup em `projeto com sequência.autoedit.backups`;
  - **ficaram iguais:** `operation` (12 linhas, a sequência incluída), `command` (o histórico de desfazer), `edit_state`, `project`, `setting`, `transcript` e `word`.
  - A primeira versão deste registro (1e707b3) dizia que nada tinha sido gravado, porque comparou só o SHA-256 do arquivo principal. O 2º ciclo da auditoria achou o erro.
- **Desinstalação:** o app foi desinstalado pelo próprio desinstalador; não ficou nenhuma chave de registro.
- **Leitura:** a v2.0.0 não recusa o projeto na abertura, como a CLI recusa: ela abre, avisa do erro, grava o proxy e a análise do vídeo e deixa as operações intactas. Isso fica registrado aqui, fora do critério (item 23). A primeira tentativa de instalação, pelo Git Bash, ficou parada sem gravar nada e foi encerrada; a segunda, pelo PowerShell, terminou com exit code 0.

### Rodada sobre b43b1e5, com o teto do ambiente a 56 fps (B15)

`accept --sprint 13` com exit code 1 (`logs/accept-s13d.log`): S13-A2, S13-A3 e S13-A5 aprovados; S13-A4 a 56,9 fps com a página vazia a 56,1, e S13-A1 com 45 de 50 (0 quadros errados, atraso máximo de 1,02 quadro). Na suíte e2e inteira logo depois, só os testes de quadros reprovaram. Com os programas do usuário fechados, a rodada final acima passou.

## Critérios de aceite

| Critério | Medição | Resultado |
|---|---|---|
| S13-A1 [M] | Passagens entre vídeos na prévia em dia (≤ 1 quadro), 0 errados, pela sonda do app (item 19) | 50 de 50, 0 errados — aprovado |
| S13-A2 [M] | Exportação de 3 fixtures (16:9 acentuada, 9:16 pela rotação, 25 fps): duração ± 1 quadro, quadro certo nas emendas, −16 ± 0,5 LUFS (item 20) | 6 de 6 (575 de 575 quadros, −16,0 LUFS) — aprovado |
| S13-A3 | FCPXML, EDL e XML de uma sequência de 3 fontes lidos de volta pelo parser independente; S10-A1 passando (item 21) | 3 de 3 taxas; S10-A1 20 de 20 — aprovado |
| S13-A4 [M] | Timeline de 20 clipes e 2 h a ≥ 58 fps, no máximo 5 % acima de 25 ms (item 22) | 60,0 fps, 0 acima de 25 ms — aprovado |
| S13-A5 | Projeto da v2.0 abre igual; a v2.0 recusa com mensagem só o projeto com sequência (item 23) | 6 de 6 — aprovado |

## Problemas encontrados

1. **Arrastar e soltar do HTML no Windows.** O Tauri 2 recebe os arquivos soltos na janela, e o WebView2 não entrega `dragover` nem `drop` à página. O arrasto da lista de mídia passou a usar eventos de ponteiro (ADR 0025, item 6).
2. **Primeiro arrasto.** Inserir só o vídeo arrastado tiraria da timeline o vídeo que estava nela. O primeiro arrasto monta os dois de uma vez (`ae_sequence::start`).
3. **Desfazer a sequência.** Sem apagar a música da sequência, a v2.0.0 continuaria recusando o projeto pela âncora desconhecida. "Desfazer a sequência" apaga toda operação da sequência inteira, e o S13-A5 grava uma antes de desfazer para cobrir o caso.
4. **Medição do ducking.** O primeiro teste da música da sequência não mostrava ducking, mas o barramento da música estava certo (−44 para −59 dB). A medida usava `-ss` e `-t` depois do `-i`, que são opções de saída, e o filtro via o arquivo inteiro. Com a busca antes do `-i`, o teste mediu 15,1 dB.
5. **Regras do S13-A2 mais estritas.** Depois da primeira rodada, o empate passou a ser exato (sem a folga de 0,5) e o controle passou a valer em cada lado de cada emenda. As rodadas seguintes passaram com as regras novas.
6. **Música fora da grade de quadros.** Na primeira versão, a música ficava no microssegundo do `SequenceMap`, e clipes de duração fora da grade de quadros a deslocariam até meio quadro cada. Agora ela anda com o quadro em que o clipe começa no arquivo, como a fala (teste de unidade com clipes de 4,01 s e 4,03 s a 25 fps).
7. **PDB corrompido.** Uma sessão interrompida deixou o PDB de um teste corrompido (LNK1285). O arquivo foi apagado dentro de `target/` e o teste recompilou.
8. **Exportação por cima de um arquivo lido (1º ciclo da auditoria).** A exportação da sequência comparava a saída só com os vídeos. Uma saída com o nome da música da sequência, de uma vinheta ou do som de um gravador externo trocaria esse arquivo do usuário (invariante 1). A exportação de um vídeo já bloqueava esse caso. Agora a biblioteca e o app conferem a mesma lista (`SequenceEdits::inputs`), em bbdbf9e, com um teste para cada tipo de arquivo. Sem a correção, o teste novo exportou por cima da música (`logs/s13-guard-control.log`).
9. **Conferências do S10-A1 no parser (1º ciclo da auditoria).** Ao ler várias fontes, o parser do FCPXML deixou de exigir, com uma fonte só, que o asset estivesse no formato da sequência e que todo `asset-clip` apontasse para ele. As duas conferências voltaram para o caso de uma fonte.
10. **Teto de quadros do ambiente (B15).** Numa rodada, a página vazia caiu para 56,1 fps (antes 60,0), e o S13-A1 e o S13-A4 reprovaram junto, com o navegador do usuário aberto. Com os programas fechados, a rodada final mediu de novo.

## Pendências

- **Camadas na prévia da sequência:** legendas, voz tratada, efeitos sonoros, enquadramento, cor e a música da sequência não aparecem na prévia da sequência; entram na exportação (ADR 0025, item 12).
- **Faixa de música na timeline da sequência:** não existe; o início de cada trecho é um campo numérico.
- **Ajustes de regiões do ducking:** os ajustes soltos por região (presos à fonte) não valem para a música da sequência.
- **Aviso antecipado de vídeo não analisado:** a seção da música da sequência não avisa antes da exportação; o erro só aparece ao exportar, com o nome do vídeo.
- **Música e sobreposições de cada vídeo, sobreposições que atravessam clipes e transições entre clipes:** fora da exportação da sequência nesta sprint (item 17).
- **Pulos de corte dentro de um clipe no player da sequência:** não medidos. Os clipes da sonda do S13-A1 não têm corte, e a regra foi fixada antes da medição.
- **Nível das vinhetas na sequência:** não medido. O teste confere segmentos e quadros; a validação da exportação confere a janela de loudness.
- **Intercâmbio com taxas misturadas num editor de verdade:** não testado. No FCPXML, uma fonte de 29,97 numa sequência de 25 fps tem o `start` na borda de 1/25 s, não na do próprio formato. No XML do Premiere, a taxa do `file` é a da sequência.
- **Número da versão:** o workspace continua em 2.0.0, a mesma versão da tag que recusa projetos com sequência. A troca de versão fica para a publicação. Resolvido depois da sprint: versão 2.1.0 em 48a40ee (ADR 0026).

## Arquivos criados e alterados

`git diff --stat main...HEAD` em fe51e62: 104 arquivos, 31 criados e 73 alterados. Os commits da rodada final e do 1º ciclo de auditoria acrescentam documentos, a guarda da exportação (`crates/ae-batch/src/sequence.rs`, `crates/ae-batch/tests/sequence.rs`, `apps/desktop/src-tauri/src/sequence.rs`) e o parser do teste (`crates/ae-interop/tests/roundtrip.rs`).

**Criados:**

- Núcleo: `crates/ae-core/src/sequence.rs`; o crate `crates/ae-sequence` (`Cargo.toml`, `src/lib.rs`, `tests/commands.rs`, `tests/commands.proptest-regressions`); `crates/ae-batch/src/sequence.rs`; `crates/ae-batch/tests/sequence.rs`.
- App: `src-tauri/src/sequence.rs`; `features/player/SequencePlayer.tsx`, `sequenceEngine.ts`, `sequencePlayback.ts` e o teste; `features/probe/SequenceProbe.tsx`, `seams.ts` e o teste; `features/project/SequenceFormat.tsx`; `features/timeline/SequenceTimeline.tsx`, `colors.ts`, `sequence.ts`, `sequence.fixture.json`, `sequenceEdit.ts`, `videoDrag.ts` e os testes; `features/tracks/SequenceMusic.tsx` e `fields.tsx`; e2e `sequence-timeline.spec.ts` e `sequence-fps.spec.ts`.
- Documentos e medição: `docs/adr/0025-decisoes-da-sprint-13.md`, `docs/usuario/sequencia.md`, `xtask/src/sprint13.rs`, este relatório e `docs/sprints/sprint-13-metricas.json`.

**Alterados (principais):**

- Núcleo: `ae-core` (`ops.rs`, `timemap.rs` com `within`), `ae-batch` (`pipeline.rs`, `interchange.rs`), `ae-interop` (os três escritores, `lib.rs` com `Edit`, e o parser do teste), `ae-tracks` (`common.rs` com `Track`, `music.rs`, `ducking.rs`), `ae-export`, `ae-media`, `ae-store`, `ae-effects`, `ae-cli`.
- App: `commands.rs`, `dto.rs`, `interchange.rs`, `tracks.rs`, `lib.rs`, `bindings.ts`, `AppShell.tsx`, `ExportDialog.tsx`, `TracksPanel.tsx`, `Timeline.tsx`, `MediaList.tsx`, `ProjectSettings.tsx`, os painéis de áudio, legendas e imagem, `backend.ts`, `store/app.ts`, `store/playhead.ts`, `pt-BR.json` e os testes e2e que passaram a simular os comandos novos.
- Medição: `xtask/src/accept.rs`, `fixtures.rs` (fixture de 25 fps), `main.rs`, `sprint10.rs`.
- Documentos: `docs/BLOQUEIOS.md` (B15), `docs/DECISOES.md`, `docs/PROGRESSO.md`, `docs/usuario/README.md`.

## Auditoria

### Ciclo 1 (sobre e3c4752): REPROVADA

O auditor rodou o `verify` completo e o `accept --sprint 13` por conta própria (exit code 0 nos dois; S13-A1 50 de 50, S13-A4 60,0 fps, teto 60,0). Ele reproduziu também a prova do S10-A1 com o arquivo de teste antigo. A reprovação veio por dois problemas:

1. A exportação da sequência não conferia a música, as vinhetas nem o som do gravador externo antes de gravar (invariante 1). Corrigido em bbdbf9e (problema 8).
2. Faltava o registro do app da v2.0 com um projeto com sequência (ADR 0025, item 23). Feito acima, e corrigido no 2º ciclo.

Correções menores, todas feitas:
- as conferências de uma fonte no parser do FCPXML (problema 9);
- o B15 citava o commit errado para `accept-s13c.log`;
- os commits 4ccc4c6 e 7f82ee6 faltavam no PROGRESSO.

### Ciclo 2 (sobre b6d8cae): REPROVADA

O código foi aprovado. O auditor rodou o `verify` completo (11 de 11) e o `accept --sprint 13` (7 de 7, S13-A4 a 60,0 fps com o teto a 60,0). Ele conferiu a guarda da exportação, o controle dela e o parser.

A reprovação foi de documentação:
1. O registro do app da v2.0 dizia que ele não gravou nada no projeto. Isso estava errado: o SHA-256 do arquivo principal não vê o WAL. O registro foi reescrito acima, com a comparação das tabelas.
2. A seção deste ciclo ainda tinha o marcador do rascunho.

Regra daqui em diante: toda conferência de que um projeto não foi gravado inclui o `-wal` e o `-shm`, ou compara as tabelas.

### Ciclo 3 (sobre 35c396b): APROVADA

Nenhuma ressalva. Entre 1e707b3 e 35c396b só mudaram documentos, então o auditor aproveitou as medições do ciclo 2 (`verify` 11 de 11, `accept` 7 de 7). Ele refez a comparação das tabelas com o `-wal`, numa cópia, e ela confere com o relatório: mudaram `media_asset.proxy` e `analysis_record`; `operation` e `command` ficaram iguais; o arquivo principal tem o mesmo hash. Os critérios S13-A1 a S13-A5 e C1 a C5 estão aprovados.
