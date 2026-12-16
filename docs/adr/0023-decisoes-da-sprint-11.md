# ADR 0023 — Decisões da Sprint 11 (regressão, perfil, instalação sobre a v1 e release 2.0)

- **Status:** aceito
- **Data:** 2026-12-15
- **Sprint:** 11

## Contexto

A Sprint 11 fecha a v2. `docs/SPRINTS.md` pede seis entregas: regressão de v1 e v2, perfil de memória e CPU, revisão de UX, documentação do usuário, instalador com a tag `v2.0.0` e relatório final. Os critérios são três:

- **S11-A1:** todos os critérios [M] das Sprints 1 a 10 são reexecutados e aprovados, ou têm ressalva registrada.
- **S11-A2:** o instalador da v2 instala sobre a v1 preservando projetos e configurações (teste de migração do schema).
- **S11-A3:** o relatório final foi impresso, conforme a Etapa 2 do `PROMPT_INICIAL.md`.

Este ADR fixa as regras antes de qualquer medição. Três fatos pesam nelas:

1. **Três métricas já reprovam com ressalva registrada:**
   - S5-A2-speech, pelo ADR 0015, item 37;
   - S9-A3-picture, pelo ADR 0020, item 24, nota da S9-T07;
   - o S2-A7 passou a 58 fps no lugar de 60, pelo ADR 0012, item 23.
2. **Os testes de 60 fps dependem do teto da máquina.** Duas vezes, o teto de uma página vazia ficou abaixo de 58 fps (B7 e B9). Nos dois casos a causa era o ambiente, não a timeline.
3. **A Sprint 7 encerrou com o último ciclo de auditoria reprovado** só por documentação, corrigida depois (ADR 0018). O objetivo do projeto pede, para cada sprint, um veredito APROVADA ou APROVADA COM RESSALVAS.

## Decisão

### Regressão (S11-A1)

1. **O que roda.** `cargo xtask accept --sprint 11` chama, em sequência, as mesmas funções de medição de `accept --sprint 1` a `accept --sprint 10`, sem mudar nenhum limite. A Sprint 0 fica de fora: seus critérios eram provas técnicas, e o critério S11-A1 cita as Sprints 1 a 10.
2. **Nada de histórico sobrescrito.** As métricas vão só para `docs/sprints/sprint-11-metricas.json`, com o número da sprint de origem de cada uma. Os `sprint-NN-metricas.json` das Sprints 1 a 10 ficam como foram gravados no fechamento de cada uma.
3. **Uma sprint que falha não para as outras.** Um erro na medição de uma sprint vira uma métrica reprovada com a mensagem, e a regressão segue para a próxima.
4. **Cobertura.** Cada critério marcado [M] nas Sprints 1 a 10 de `docs/SPRINTS.md` precisa de pelo menos uma métrica cujo id comece pelo id do critério. São exemplos `S2-A1-soft` para S2-A1 e `S6-A1` para S6-A1. Um critério [M] sem métrica reprova o S11-A1, a menos que esteja no mapa de ressalvas abaixo.
5. **Regra.** O S11-A1 passa se toda métrica das Sprints 1 a 10 passa ou está no mapa de ressalvas abaixo. O mapa vale também para as métricas que não são [M], como `INV-dados`, fluxo do app e contagens de testes. Uma reprovação fora do mapa reprova o S11-A1. Nesse caso, a correção é no produto ou no harness, nunca no limite.
6. **Mapa de ressalvas, fixado aqui:**

   | Métrica | Ressalva | Condição |
   |---|---|---|
   | S5-A2-speech | ADR 0015, item 37: a regra conta como perda de fala o ruído que o DeepFilterNet tira | Só vale se `S5-A2-speech-vs-clean` passar na mesma rodada |
   | S9-A3-picture | ADR 0020, item 24, nota da S9-T07: segunda reamostragem do croma 4:2:0 na imagem colorida | Só vale se `S9-A3-speech`, `S9-A3-hlg` e `S9-A3-paridade` passarem na mesma rodada |
   | S2-A7-timeline e S8-A3 | B7 e B9: teto de quadros da máquina | Só vale se a sonda de teto (item 7) der menos de 58 fps na mesma rodada |
   | S3-A1 e S9-A1 com amostras reais | B8 e a ausência de amostras reais: o critério com amostras reais não é medido | O critério [M] conta como coberto pelas métricas sintéticas |

7. **Sonda de teto de quadros.** Um teste Playwright novo, `fps-ceiling.spec.ts`, mede os quadros por segundo de uma página vazia no mesmo Edge e com o mesmo método de contagem dos testes de timeline. Ele roda logo antes de S2-A7-timeline e de S8-A3. O valor vai para o JSON como diagnóstico, sem limite próprio. O limite de 58 fps das timelines não muda.
8. **Correção do harness.** Um harness pode falhar por razão sua, como um nome de passo que mudou ou um caminho que mudou de lugar. Nesse caso, a correção vai no harness, com uma nota neste ADR e no relatório. Um limite nunca muda.

### Sprint 7

9. A auditoria da Sprint 11 confere também o item que ficou aberto na Sprint 7: o `PROGRESSO.md` corrigido depois do 3º ciclo. Se o auditor da Sprint 11 confirmar, a linha da Sprint 7 ganha, na coluna do auditor, "APROVADA COM RESSALVAS (conferida pela auditoria da Sprint 11, ADR 0023)". A Sprint 7 não ganha um quarto ciclo: quem decide é a auditoria da Sprint 11, que confere também as métricas da Sprint 7 pela regressão. O ADR 0018 continua valendo como registro.

### Perfil de memória e CPU

10. **O que se mede.** Um projeto de 10 min em 1080p, montado a partir da `fala-base.mp4` em `target/`, com tudo o que a v2 soma à exportação e que a CLI sabe aplicar:
    - cortes e legendas com um template animado;
    - a cadeia da voz;
    - música com ducking;
    - efeitos sonoros;
    - reenquadramento 9:16 e uma LUT;
    - um kit de marca com logo, abertura e encerramento.

    Se a CLI não aplicar algum desses itens, ele fica de fora, e o relatório diz qual. A exportação roda num Job Object, como a do S6-A1, com o FFmpeg dentro do job.
11. **Métrica S11-perfil-ram:** o pico de memória do job, com o mesmo limite da §12 da especificação, "processando": abaixo de 1,5 GB. A exportação não carrega modelo.
12. **Diagnóstico S11-perfil-cpu:** o tempo de CPU somado do job, o tempo de relógio e a razão sobre a duração. São só registro, sem limite. A meta da §12 para a exportação (≤ 1× a duração) é para cortes e legendas, que o S4-A6 já mede na regressão. Esta exportação soma mais etapas, e um limite novo para ela não está na especificação.

### Instalação da v2 sobre a v1 (S11-A2)

13. **O instalador da v1** é `target/release/bundle/nsis/ParecerEdit_1.0.0_x64-setup.exe`, gravado na Sprint 6. Antes de compilar a v2, ele é copiado para `target/accept/v1-installer/`, e o SHA-256 vai para o relatório. Depois de instalado, o `ae --version` dele tem de dizer `1.0.0`, senão o teste falha.
14. **Versão 2.0.0** no workspace Cargo, no `package.json` e no `tauri.conf.json`. Sem isso, o teste compararia a 1.0.0 com ela mesma.
15. **O estado da v1 é feito pela v1:**
    - a CLI instalada da v1 importa uma cópia da fixture num projeto e aplica cortes;
    - o app instalado da v1 abre uma vez, com `%APPDATA%` e `%LOCALAPPDATA%` falsos, e grava as próprias configurações;
    - o teste muda nelas valores que o usuário poderia mudar, sem mudar o formato do arquivo.
16. **Depois, a v2:**
    - o instalador da v2 instala por cima, na mesma pasta;
    - a CLI instalada da v2 diz `2.0.0`, abre o projeto e o lista;
    - o app instalado da v2 abre com as mesmas pastas falsas.
17. **O que passa:**
    - o `user_version` do schema do projeto subiu para o da v2;
    - as operações, as revisões e o histórico de desfazer da v1 continuam iguais;
    - o projeto exporta pela v2;
    - as configurações têm os valores gravados pela v1;
    - o desinstalador remove o app instalado.
18. **Isolamento.** O teste recusa rodar se o ParecerEdit estiver instalado de verdade nesta máquina, como o S6-A3. Assim ele não troca nem apaga a instalação do usuário. A instalação vai para uma pasta de `target/`.

### Relatório final (S11-A3)

19. Depois do merge e da tag `v2.0.0`, o agente imprime na conversa uma mensagem que começa com "RELATÓRIO FINAL", com:
    - a tabela de sprints;
    - os bloqueios humanos pendentes;
    - as ressalvas;
    - os comandos para rodar, testar e instalar o app.

    O mesmo texto fica em `docs/sprints/relatorio-final.md`.

### Revisão de UX

20. A revisão cobre três pontos, cada um com teste:
    - **Consistência:** toda chave de texto usada no código existe em `pt-BR.json`, e nenhuma chave do arquivo fica sem uso.
    - **Atalhos:** um único mapa de atalhos alimenta os handlers e a lista mostrada ao usuário, sem colisão entre eles.
    - **Estados de erro:** todo `ErrorCode` e todo tipo de tarefa tem texto, e nenhum erro de comando chega à tela sem mensagem.

## Nota sobre o item 17: o schema não mudou na v2

Ao escrever o teste do S11-A2, conferimos o histórico: entre a tag `v1.0.0` e a v2, a lista `MIGRATIONS` de `crates/ae-store/src/project.rs` é a mesma, com três passos. O `git diff --stat v1.0.0 HEAD -- crates/ae-store` só mostra mudanças em `edits.rs`. As novidades da v2 entram como novos tipos de operação na mesma tabela, e a v2 não precisou mudar o schema.

Por isso, a condição "o `user_version` subiu para o da v2" não se cumpre: ele já é o da v2 (3) no projeto da v1. Não criamos uma migração vazia só para fazer o número subir, porque ela não migraria nada e obrigaria a 1.0 a recusar projetos que ela ainda abre.

O primeiro ponto do item 17 passa a ser este:

- o `user_version` do projeto é igual ao da v2 (`MIGRATIONS.len()`) e a v2 o abre sem erro de versão;
- a v2 grava no projeto uma operação que só ela tem (o reenquadramento 9:16) e exporta com ela;
- de volta à v1: o tipo `Reframe` já estava na lista de operações da v1, então a CLI da v1 ainda abre o projeto só reenquadrado (o teste registra isso). A v2 criou três tipos novos: `Emphasis`, `ExternalAudio` e `Brand`. Com um kit de marca aplicado pela v2, a CLI da v1 recusa o projeto com uma mensagem, sem travar, e a v2 continua abrindo o arquivo igual. É esse comportamento, medido na primeira rodada do teste, que a nota de atualização para o usuário descreve.

Os demais pontos do item 17 continuam como estavam. O critério S11-A2 ("instala sobre a v1 preservando projetos e configurações") não muda.

## Nota sobre o item 15: a v1 não grava configurações sozinha

O item 15 previa que o app da v1, aberto uma vez, gravasse as próprias configurações, e que o teste só mudasse valores nelas. Na rodada medida (`logs/accept-s11c.log`), o app da v1 abriu e não gravou nada: a nota do S11-A2 diz "arquivo gravado pela v1 ao abrir: false". A causa está no código da tag `v1.0.0`: a v1 só chama `settings::save` quando o usuário muda uma preferência (`preferences.rs` e `transcription.rs`).

Por isso, o teste escreve o `settings.json` no formato da v1, com três dos quatro campos dela: modelo de transcrição, limite do cache e encoder. O teste não muda a regra: a v2 instalada por cima tem de manter o arquivo com os mesmos valores, sem cópia `.damaged`.

Isso tem um limite. O teste espera a linha `starting` do log do app da v2 e fecha o app logo depois, mas o app lê as configurações depois dessa linha. Assim, a falta de cópia `.damaged` não prova sozinha que a v2 leu o arquivo. A leitura é provada por um teste de unidade: `the_settings_file_of_the_v1_is_read_with_its_values`, em `apps/desktop/src-tauri/src/settings.rs`. Ele lê um arquivo como o `save` da v1 o grava, com os quatro campos, e confere todos os valores e a falta de cópia `.damaged`.

Esta nota foi escrita depois do 1º ciclo de auditoria da Sprint 11, que apontou a mudança. O critério S11-A2 não muda.

## Notas de harness da primeira regressão

A primeira rodada (`logs/accept-s11a.log`) reprovou quatro métricas. Em todas, o produto fazia o que devia, e o que estava desatualizado era o teste. Nenhum limite mudou (item 6).

- **S2-app-fluxo** (8 de 8 passos): a conferência de fora contava toda operação fixada e manual como "a borda ajustada", e achou 2. A segunda é o estilo de legenda do kit de marca, que a Sprint 10 pôs no mesmo fluxo. Esse estilo fica de propósito quando o kit é tirado (`remove_kit`: as legendas mantêm o estilo). A conferência agora conta só cortes, ajustados e rejeitados.
- **S3-app-fluxo e S4-app-fluxo:** a sonda do app exigia exatamente 6 templates. A Sprint 10 somou Documentário, Kinetic e Dinâmico no fim da lista, e agora são 9. O primeiro template, que a sonda usa, é o mesmo. No S4, as falhas seguintes (estilos, blocos fixados e arquivos exportados) vinham desse passo, que parava o fluxo.
- **S6-A5:** os bloqueios B8 e B10, abertos nas Sprints 9 e 10, não estavam classificados em `docs/v1-pendencias.md`. Os quatro bloqueios novos (B8 a B11) entraram na tabela com o tipo e a situação de `BLOQUEIOS.md`.

## Nota sobre a rodada parcial: medidas de tempo da prévia

A rodada parcial `logs/accept-s11b.log` (`AE_S11_SPRINTS=2,3,4`, só para desenvolvimento) deixou três medidas de tempo abaixo do limite: S2-previa-pulos com 43 de 50 (limite 48), S2-previa-longos com 21 de 24 (limite 23) e S4-A4 com 94,2 % (limite 97 %). Na rodada anterior, elas tinham passado.

A hipótese é a carga da máquina, como no B13: essas medidas contam quadros apresentados em tempo real pelo player do app. Nenhum limite mudou. Na rodada completa e válida, `logs/accept-s11c.log`, com os programas fechados, as três passaram: 50 de 50, 24 de 24 e 100 %.

## Defeitos do produto achados pelo perfil

A primeira montagem do perfil (itens 10 a 12) exportou pela CLI, numa pasta nova, um projeto com tudo o que a v2 soma. Ela achou dois defeitos do produto, ambos corrigidos:

- **Pasta de saída nova:** antes de exportar, o pipeline confere que a saída não é nenhuma das fontes (vídeo, música, sobreposições, vinhetas). Essa conferência resolve a pasta da saída, e ela ainda não existia. Resultado: `ae process --export <pasta nova>` falhava com "arquivo não encontrado" sempre que o projeto tinha música ou sobreposição. A pasta agora é criada antes da conferência, e o teste `the_music_exports_into_a_folder_that_does_not_exist_yet` cobre isso (ele falha sem a correção). É o mesmo tipo de defeito que a Sprint 10 corrigiu no `ae interchange`.
- **Fontes na exportação:** a CLI só carregava as fontes quando o comando trazia `--captions`. Um projeto que já tinha legendas falhava ao exportar sem essa opção ("the subtitle font is not available"). Agora toda exportação carrega as fontes. Esta correção não tem teste no `cargo test`. Quem a cobre é o S11-perfil-ram: o perfil põe as legendas com `--captions` e exporta, na medição, sem essa opção (`xtask/src/sprint11.rs`). Sem a correção, essa exportação falha.

O app não passava por nenhum dos dois: ele exporta numa pasta que já existe, escolhida pelo usuário, e carrega as fontes sempre que o projeto tem legendas (`commands.rs`, `edits.scene`).

## Alternativas consideradas

- **Rodar `accept --sprint N` para cada sprint.** Isso regravaria os JSON históricos, e as métricas de fechamento de cada sprint se perderiam. Descartada.
- **Mudar os limites de fps para o teto medido.** Seria afrouxar em silêncio. A sonda de teto só explica uma falha, e nunca muda o limite.
- **Gerar um "instalador da v1" a partir da tag `v1.0.0`.** Exigiria uma segunda compilação completa, com o disco em 31 GB livres. O instalador que a Sprint 6 gravou e testou é o próprio artefato da v1.

## Consequências

- A regressão leva horas, porque o S6-A1 e o ponta a ponta de 2 h ficam por volta de 75 min. Ela roda em segundo plano, uma sprint depois da outra, sem nada pesado em paralelo.
- Ao fim de cada sprint medida, `target/accept/sprintNN` é apagado. Fica tudo dentro da pasta do projeto e é regenerável, e isso protege o disco.
