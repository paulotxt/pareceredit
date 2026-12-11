# Sprint 6 — Estabilidade e distribuição da v1

- **Período:** 2026-12-10 a 2026-12-11
- **Branch:** `sprint/06-estabilidade-v1`
- **Resultado:** _a preencher depois do accept e da auditoria._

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

## Resultados

`cargo xtask accept --sprint 6` com exit code 0, rodado depois da última correção (`13b3572`), na máquina principal (RTX, NVENC disponível).

<!-- metricas:inicio -->
| Métrica | Medido | Meta | Situação | Nota |
|---|---|---|---|---|
| S6-A1 | 1073,1 MiB | ≤ 1536 MiB (1,5 GB) | ok | pico do job de 1254 MiB menos o modelo (181 MiB); 7272 s de fala, transcrição na CPU com `small-q5_1` em 1461 s; maior processo 1197 MiB; regra do ADR 0016, itens 1 a 6 |
| S6-A2 | 20 de 20 | = 20 | ok | 20 mortes em instantes sorteados (semente `0x5eed0006`); toda reabertura íntegra e com a última revisão confirmada; em 7 delas o comando em voo também foi gravado; desfazer e refazer conferidos em 21 reaberturas |
| S6-A3 | passou | = 1 | ok | `ParecerEdit_1.0.0_x64-setup.exe` (37,8 MiB); instalou, o app abriu e ficou aberto, a CLI instalada (`ae 1.0.0`) importou e exportou 38,7 s, e o desinstalador removeu tudo |
| S6-A4 | 352 de 352 | 100% | ok | pacotes Rust e npm do app e da CLI em `THIRD_PARTY.md`, com versão e licença |
| S6-A5 | 0 itens técnicos abertos | = 0 | ok | 45 itens classificados em `docs/v1-pendencias.md`; abertos, todos humanos: B1, B2, B3, B5, B6, P03, P07, P25, P28, P35 |
| S6-E2E-4k | passou | = 1 | ok | proxy em 2 s; edição e exportação de 6,2 s de 10 s com `h264_nvenc` em 12 s (2 blocos de legenda, 3 arquivos de legenda, voz com preset Podcast); pico do job 2124 MiB |
| S6-E2E-2h | passou | = 1 | ok | proxy de 7271,9 s em 174 s; exportação de 5774,3 s em 2844 s (1312 blocos de legenda, 3 arquivos); pico do job 614 MiB; cache da voz 1332 MiB (11,0 MiB por minuto) |
| S6-INV-dados | 0 entradas | = 0 | ok | 189 arquivos em `ParecerEdit`, perfil do WebView2 incluído |

Fixtures sem alteração (`fixtures_unchanged: true`).
<!-- metricas:fim -->

O CI no GitHub (windows-latest, FFmpeg do Chocolatey, só o encoder Media Foundation) passou na execução 48738287402.

## Critérios de aceite

| Critério | Situação | Evidência |
|---|---|---|
| C1 | cumprido | `cargo xtask verify` com exit code 0 no código final: 379 testes Rust, Vitest com 132 testes em 23 arquivos e 11 testes do Playwright |
| C2 | cumprido | busca por `todo!(`, `unimplemented!(`, `TODO` e `FIXME` no código de produção sem resultado |
| C3 | cumprido | `fixtures_unchanged: true` no `accept --sprint 6` |
| C4 | cumprido | este relatório, `docs/PROGRESSO.md`, `docs/v1-pendencias.md` e `docs/usuario/` |
| C5 | cumprido | textos novos em `pt-BR.json` (`settings.folders`, `settings.cache`, `settings.ffmpeg`, `settings.encoder`, `settings.update`, `batch.failure` e erros da interface) |
| S6-A1 [M] | cumprido | `S6-A1` (1073,1 MiB de 1536) |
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
- **Strings com continuação de linha** foram colapsadas por um script de edição em `sprint06.rs`. Foi corrigido. Dois arquivos alterados por engano foram restaurados com `git restore` antes de qualquer commit.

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

_A preencher._
