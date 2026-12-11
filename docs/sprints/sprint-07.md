# Sprint 7 — Efeitos sonoros (v2)

- **Período:** 2026-12-11
- **Branch:** `sprint/07-sound-effects`
- **Resultado:** CONCLUÍDA COM RESSALVAS. `accept --sprint 7` com exit code 0 (7 de 7 métricas) e `verify` completo com exit code 0 (11 de 11 passos). Auditoria: três ciclos, o último reprovado só por documentação de processo, corrigida depois (ADR 0018).

## O que foi feito

Pela ordem das tarefas de `docs/PROGRESSO.md`. As decisões estão no ADR 0017.

1. **Biblioteca procedural (S7-T01, S7-T02).**
   - Há 10 categorias com 4 variantes cada, num total de 40 sons, sintetizados em `crates/ae-effects/src/generate.rs`.
   - Nenhuma amostra vem de terceiros, e a mesma semente produz as mesmas amostras em qualquer máquina.
   - Cada som é normalizado em Rust (BS.1770-4) para −18 LUFS, com true peak de no máximo −1 dBTP.
   - Os sons são gravados no primeiro uso em `%LOCALAPPDATA%\ParecerEdit\effects\builtin-v1` (1115158).
2. **Importação de sons do usuário (S7-T03).**
   - O FFmpeg decodifica o arquivo, e uma cópia normalizada vai para `%APPDATA%\ParecerEdit\effects`.
   - A licença é obrigatória. O original nunca é escrito (7f64363).
3. **Operações no projeto (S7-T04).**
   - `Sfx` guarda âncora em palavra ou na mídia, volume, deslocamento, aparo e o estado ativo.
   - `Emphasis` guarda as palavras marcadas como destaque ou impacto.
   - O mapeamento passa pelo mapa de cortes, e um efeito some com a palavra cortada (27815af).
4. **Motor de sugestões (S7-T05).**
   - Gatilhos: cenas, entradas de bloco de legenda e palavras marcadas.
   - Regras de orçamento por minuto, intervalo mínimo e nenhuma repetição consecutiva.
   - Um efeito sobre a fala é deslocado para uma pausa ou tem o volume reduzido.
   - Modos: Automático, Sugestões e Manual. As recusas são lembradas (8359fbf, 9828bd0, 05314ce).
5. **Bus de efeitos na exportação (S7-T06).**
   - O Rust mistura os efeitos num bus estéreo em tempo de saída e o codifica em FLAC.
   - O bus é somado à voz modelada antes do ganho final e do limitador, e as duas medições de loudness o incluem.
   - A exportação do app, o lote e a CLI levam os efeitos.
   - Um som ausente para a exportação com o nome dele (c98c3c0, 8e532af, 4505953).
6. **Comandos do app e interface (S7-T07).**
   - A ferramenta [Efeitos] tem modo, intensidade e o botão de sugerir.
   - Cada efeito da lista pode ser aceito, recusado, ativado, desativado, trocado, ajustado no volume, ouvido e excluído.
   - A biblioteca é navegável por categoria, com player. Um som entra na posição do cursor, e a importação pede a licença.
   - A timeline ganhou uma faixa de efeitos.
   - Na prévia, a Web Audio toca o que a exportação toca: efeitos ativos e aceitos. O disparo usa o tempo de mídia de cada quadro apresentado, o mesmo relógio das legendas, a partir das posições calculadas pelo Rust (6048e14, ef7a498).
7. **Integração legendas × efeitos (S7-T08).**
   - A transcrição marca uma palavra como destaque ou impacto.
   - Um teste confere as quatro ligações: pop no destaque, bass hit no impacto, whoosh na entrada do bloco e click quando o template anima a entrada (ef7a498, 6cb7b57).
8. **Aceite, documentação e relatório (S7-T09).**
   - `xtask/src/sprint07.rs` faz as medições.
   - Página nova `docs/usuario/efeitos.md`, com o sumário e as páginas de primeiros passos e de dados atualizados.
   - ADR 0017 aceito.

## Resultados

`cargo xtask accept --sprint 7` (log em `logs/accept07b.log`, métricas em `docs/sprints/sprint-07-metricas.json`):

| Critério | Medição | Alvo | Resultado |
|---|---|---|---|
| S7-A3 (biblioteca) | pior arquivo a 0,010 LU de −18 LUFS (40 de 40 entre −18,0 e −18,0; true peak máximo −2,3 dBTP) | ±1 LU | ok |
| S7-A3 (importados) | pior a 0,006 LU (trecho de fala sob caminho acentuado, tom a −40 dB e estalo saturado; true peak máximo −3,4 dBTP) | ±1 LU | ok |
| S7-A1 | 25 testes, 0 falhas (proptest das regras e motor) | ≥ 10 | ok |
| S7-A2 | 4 testes, 0 falhas | ≥ 1 | ok |
| S7-A4 | 4 testes, 0 falhas (PCM do bus e exportação real com `astats` em janelas) | ≥ 4 | ok |
| S7-A4 (exportação) | 2 testes, 0 falhas | ≥ 2 | ok |
| S7-A4 (lote) | 2 testes, 0 falhas | ≥ 2 | ok |

As fixtures não mudaram (hash BLAKE3 antes e depois). Os testes de exportação rodam com `AE_REQUIRE_H264=1` no aceite: sem encoder H.264 eles falham, em vez de passar vazios. As fontes importadas no aceite são cópias geradas em `target/accept/sprint07`, e o teste confere que o arquivo escolhido não foi escrito.

`cargo xtask verify` completo (log em `logs/verify07.log`): rustfmt, clippy, cargo test, eslint, typecheck, prettier, Vitest, Playwright (13 de 13), licenças npm, cargo deny e lista de terceiros, todos ok.

Frontend: os testes novos cobrem o painel (10), a prévia, a leitura em faixas e os avisos de falha (11) e a marcação na transcrição (1).

## Critérios de aceite

- **S7-A1:** proptest em `place.rs` cobre orçamento por minuto, intervalo mínimo, nenhuma repetição consecutiva e nenhum efeito sobre fala acima do limiar. O motor (`tests/suggest.rs`, 12 testes) cobre modos, recusas, deslocamento pela fala e cortes posteriores.
- **S7-A2:** `effects_on_words_follow_the_cuts_and_go_with_their_word` corta e desfaz o corte.
- **S7-A3 [M]:** medido pelo `ebur128` do FFmpeg, independente do normalizador, pela regra fixada antes da medição (ADR 0017, item 4).
- **S7-A4:** no PCM do bus e numa exportação real: ativo em −25 dB na janela dele, desativado e excluído em −inf.

## Problemas encontrados

- **Âncora dos blocos de legenda (corrigido em 05314ce).** O efeito de entrada de um bloco que aparece antes da palavra perdia o lugar. Agora a posição da palavra na saída é a âncora, e o deslocamento fica salvo.
- **Modo Manual (05314ce).** O modo apagava efeitos já aceitos. Agora tira só as sugestões pendentes e substituíveis.
- **Som ausente (05314ce, 4505953).** Um efeito cujo som sumiu era descartado em silêncio. Agora fica marcado no projeto, aparece na interface e impede a exportação com uma mensagem que traz o nome do som (invariante 9).
- **Arquivo FLAC restante no lote (4505953).** Uma falha deixava o bus temporário. Um guarda de descarte o remove.
- **Sons grandes na prévia (ef7a498).** O protocolo `stream` responde sem `Range` só a arquivos de até 4 MiB. Um som importado de 30 s em float tem cerca de 11 MiB. A prévia agora lê em faixas (ADR 0017, item 14).
- **Mocks dos testes e2e (eac034a).** O primeiro `verify` completo falhou no Playwright: o teste de 60 fps exige nenhum alerta, e o comando novo `effects_view`, pedido a cada revisão, não tinha resposta simulada. Os seis mocks passaram a respondê-lo. O teste de 60 fps agora usa 480 efeitos na faixa da timeline (4 por minuto em 2 h) e continua passando.
- **Duração de importação (7f64363).** Com `ceil` sobre `0.6f32`, o silêncio de enchimento ganhava uma amostra a mais. A conta passou a usar `round`.

## Pendências

- **Fora do escopo desta sprint:** a música (passo 6 da ordem fixa) entra na Sprint 8, entre a modelagem e o acabamento, que ficaram separados no grafo para isso.
- **Bloqueios B5 e B6** (`docs/BLOQUEIOS.md`): continuam abertos e não dependem desta sprint.
- **Sondagem `crates/ae-effects/tests/bus_probe.rs`:** fica no repositório, ignorada por padrão. Ela reproduz a medição do bus de 2 h citada no ADR 0017, item 12.

## Arquivos criados e alterados

- **Novos:**
  - `crates/ae-effects/`: `generate`, `dsp`, `loudness`, `library`, `import`, `place`, `project`, `suggest`, `bus`, `catalog` e testes;
  - `apps/desktop/src-tauri/src/effects.rs`;
  - `apps/desktop/src/features/effects/` (`EffectsPanel`, `preview` e testes);
  - `xtask/src/sprint07.rs`;
  - `docs/adr/0017-decisoes-da-sprint-7.md`;
  - `docs/usuario/efeitos.md`.
- **Alterados:**
  - `ae-core`: `OpKind::Emphasis` (o `OpKind::Sfx` já existia);
  - `ae-export`: bus no grafo e nas medições;
  - `ae-audio`: `finishing_filters_stereo`;
  - `ae-media`: `EncodeSpec.audio_inputs`;
  - `ae-batch`: catálogo e bus;
  - CLI;
  - app: `paths`, `dto`, `commands`, `batch`, `settings`, `lib`;
  - frontend: store, `backend`, `types`, `AppShell`, `moduleState`, `Player`, `Timeline`, `TranscriptPanel`, i18n;
  - documentação do usuário.

## Auditoria

### Ciclo 1: REPROVADA

O motivo foi o invariante 9. Todos os critérios S7-A1 a S7-A4 e C1 a C5 tinham evidência medida. Os achados e as correções, todos em 8dd6a76:

1. **Bloqueante.** A prévia descartava em silêncio a falha ao ler ou decodificar um som, e o som ficava mudo até o fim da sessão.
   - Agora a falha vira um aviso e vai para o log, uma vez por som. A próxima reprodução tenta de novo.
   - Uma falha ao iniciar o som também é reportada.
   - Há testes para os dois casos.
2. **Bloqueante.** O botão de ouvir engolia a falha de reprodução. Agora ele usa `playMedia`, e o evento de erro do elemento chama `reportMediaError`.
3. **Não bloqueante.** O motor ignorava (`unwrap_or_default`) um efeito fixo que não podia ser lido. Agora `suggestions` devolve `Result`, e a rodada para antes de gravar qualquer coisa. Há um teste para isso.
4. **Não bloqueante.** Sem encoder H.264, os testes de exportação passavam vazios. Agora o aceite define `AE_REQUIRE_H264`, e com ela a falta de encoder é falha.
5. **Não bloqueante.** Uma rodada com intensidade menor podia apagar efeitos aceitos.
   - Agora um efeito aceito fica como está em qualquer modo e intensidade, e conta como espaço fixo.
   - O ADR 0017, item 11, foi atualizado, e há um teste para isso.
6. **Não bloqueante.** A visão dos efeitos descartava (`.ok()`) parâmetros ilegíveis. Agora devolve erro `Corrupt`.
7. **Não bloqueante.** A documentação foi corrigida: o `PROGRESSO.md` passou a citar 6cb7b57, e esta seção foi criada.

Depois das correções, `cargo xtask verify` completo terminou com exit code 0 (11 de 11) e `accept --sprint 7` com exit code 0 (7 de 7).

### Ciclo 2: REPROVADA

1. **Bloqueante (regressão da correção 5 do ciclo 1).** Manter todo efeito aceito tornou permanente o que o modo Automático aceitara, contra a regra de reprocessamento da `ESPECIFICACAO.md` §5. Rodar o Automático de novo com outra intensidade não mudava nada. Correção em 2cf713e:
   - aceitar passou a ser o que fixa um efeito (`pinned = true`);
   - o motor voltou a substituir todo resultado automático não fixado;
   - o botão novo **Manter** fixa um efeito que o modo Automático aceitou;
   - aceitar um efeito já aceito pelo modo Automático também o fixa: antes o comando não fazia nada, porque o estado não mudava;
   - o ADR 0017, item 11, registra a regra e o histórico;
   - testes novos: Automático em Alta seguido de Baixa diminui o conjunto, e o efeito aceito pelo usuário sobrevive.
2. **Médio.** Uma marca de destaque ou impacto ilegível sumia em silêncio. Agora `marks()` devolve `Result`, e há teste.
3. **Médio.** Uma recusa com parâmetros ilegíveis perdia o gatilho. Agora a rodada para sem gravar, e há teste.
4. **Baixo.** Um modo ou intensidade ilegível nas preferências caía no padrão sem aviso. Agora fica registrado no log, e há teste.
5. **Baixo.** O caminho `Corrupt` da visão dos efeitos não tinha teste. Ele foi extraído para `cause_of` e testado.
6. **Cosmético.** Uma falha do botão de ouvir gerava dois avisos. Agora gera um só, e há teste.

**Teto de quadros do ambiente.** O primeiro `verify` completo depois de 2cf713e falhou no S2-A7, o teste de 60 fps da timeline, com 56,5 fps contra o mínimo de 58. Reproduzi três vezes, entre 56,5 e 56,7 fps.
- Uma rodada sem nenhum efeito na faixa deu 56,66 fps. A faixa de efeitos não é a causa.
- Uma página vazia no mesmo Edge deu 54,9 e 55,0 fps.
- O código da timeline não mudou desde o `verify` aprovado de 8dd6a76.
- O Edge não foi atualizado (pasta 158.0.4370.61, de 07/12), a sessão é local e a máquina estava sem carga.

Pouco depois, a página vazia voltou a 58,8 fps, e o `verify` completo passou com o mesmo código e o mesmo critério de 58 fps. O critério não foi alterado.

Depois das correções do ciclo 2, `cargo xtask verify` completo terminou com exit code 0 (11 de 11) e `accept --sprint 7` com exit code 0 (7 de 7: S7-A1 com 25 testes e S7-A2 com 4).

### Ciclo 3: REPROVADA, só pelo C4

Todos os critérios técnicos ficaram OK: S7-A1 a S7-A4, C1, C2, C3 e C5. O motivo foi o `PROGRESSO.md` desatualizado: o cabeçalho de verificação ainda era o da Sprint 6, o status estava `EM ANDAMENTO` e o diário não tinha entradas da Sprint 7.

Corrigido depois do ciclo, com os três achados não bloqueantes:

- o `PROGRESSO.md` atualizado;
- o painel só oferece "tirar as sugestões pendentes" no modo Manual quando há alguma que ele possa tirar, porque uma sugestão alterada pelo usuário fica fixada; há teste para isso;
- a redação do item 11 do ADR 0017 sobre o modo Manual;
- a contagem de testes deste relatório.

Com o limite de três ciclos atingido, a sprint fecha como `CONCLUÍDA COM RESSALVAS` (ADR 0018).
