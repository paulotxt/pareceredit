# ADR 0012 — Decisões da Sprint 2 (operações, cortes, análises, timeline, prévia)

- **Status:** aceito; os itens 7 e 16 foram revistos no ADR 0013 (itens 1 e 4)
- **Data:** 2026-12-09
- **Sprint:** 2

## Contexto

A Sprint 2 trouxe a primeira automação (cortes) sobre a arquitetura não destrutiva. Várias escolhas não estavam fechadas na especificação, e duas delas são **desvios** do que ela ou um ADR anterior pedem (itens 13 e 15). Ficam registradas juntas, com a medição que as sustenta. O VAD tem um ADR próprio (0011).

## Decisão

### Operações e desfazer

1. **Cada edição é um comando: uma lista de mudanças nas operações, gravada com o seu inverso, aplicada numa transação.** Desfazer e refazer reaplicam essas listas e sobrevivem a fechar o projeto. O "estado" do critério S2-A4 é a tabela `operation` como está no SQLite: o teste compara todas as colunas de todas as linhas, lidas por uma segunda conexão.
2. **A revisão do projeto cresce a cada comando, e também a cada desfazer e refazer.** Ela serve para uma tarefa saber se o projeto mudou enquanto trabalhava; por isso não volta atrás.
3. **A pilha de desfazer é global do projeto** (como pede a §4); a interface mostra as edições da mídia selecionada.
4. **Uma edição preparada sobre uma visão antiga do projeto é recusada inteira** (`StoreError::Conflict`), sem gravar nada, nem as mudanças que vinham antes dela no mesmo comando. A regra de concorrência da §4 (o resultado de uma tarefa não sobrescreve o que o usuário editou depois) fica atendida de outro jeito nesta sprint: as tarefas longas são as análises, que não gravam operações; as sugestões de corte são calculadas dentro do próprio comando, sobre o estado atual, entram sempre como sugestões e nunca substituem uma operação ajustada ou rejeitada (item 7).

### Motor de cortes

5. **Respiração é som a manter, com as mesmas margens da fala, a não ser quando a regra é cortar respirações.** A atenuação (−12 dB no Equilibrado, −15 dB no Dinâmico) vale para as respirações que ficam no resultado e não leva confiança: o detector de respiração responde sim ou não. Cortar respirações existe só no modo personalizado.
6. **As margens são esticadas, na mesma proporção, até somarem a pausa mantida.** No Suave, 180 + 120 ms viram 210 + 140 ms para dar os 350 ms. No início e no fim do arquivo vale só a margem do lado que tem fala. Quando as margens já somam mais que a pausa mantida, valem as margens: no Dinâmico ficam 100 + 60 = 160 ms de silêncio, e não os 120 ms da pausa mantida.
7. **Rodar o motor de novo:**
   - apaga só os resultados do próprio motor que o usuário não ajustou;
   - descarta a sugestão que toca uma operação ajustada do mesmo tipo: a versão do usuário fica;
   - descarta a sugestão que tem mais da metade dentro de uma região rejeitada;
   - mantém aceito o corte que substitui (em mais da metade) um corte que estava aceito.

   **Limite conhecido da regra da região rejeitada** (apontado pela auditoria): ela mede quanto da sugestão nova está dentro da região. Uma sugestão que contém a região rejeitada e tem mais que o dobro do tamanho dela não é descartada, e aceitá-la corta o que o usuário tinha rejeitado. Entre as três intensidades isso não acontece: sobre o mesmo silêncio, o corte menor cobre pelo menos 77% do maior (650 de 840 ms num silêncio de 1 s, do Suave para o Dinâmico). Acontece no modo personalizado, quando cortar respirações junta num corte só os dois silêncios em volta de uma respiração, ou quando as margens mudam muito de uma rodada para a outra. A correção (a sugestão que contém uma região rejeitada é descartada ou aparada) fica para a Sprint 3. **Corrigido na Sprint 3:** as regiões rejeitadas são recortadas de toda sugestão (ADR 0013, item 1).
8. **A CLI aceita todas as sugestões**, porque não há quem revise.
9. **Silêncios com duração a até 50 ms do mínimo de corte ficam fora da comparação do S2-A1.** A fixture tem silêncios com exatamente 1,0 s e 0,3 s, que são os mínimos do Suave e do Dinâmico. Com o erro de detecção que o próprio critério admite (50 ms), cortar ou não cortar esses silêncios está certo dos dois jeitos. O S2-A2 (invasão da fala) é medido sobre todos os cortes, sem exceção. A confiança de cada corte sai do mesmo raciocínio: 50% para o silêncio que mal passa do mínimo, subindo até 100% no que tem o dobro do mínimo ou mais.

### Exportação e tempo

10. **Os quadros mantidos acompanham o tempo acumulado da saída.** Arredondar cada borda ao quadro mais próximo, isoladamente, somava os erros: na fixture, com 5 cortes, a exportação saiu 64 ms diferente da soma dos trechos. Agora cada trecho começa no quadro mais próximo do seu início e o seu tamanho é o que falta para o total de quadros acompanhar o tempo exato de saída. O erro fica em meio quadro, com qualquer número de cortes (teste de propriedade em `timemap.rs`).
11. **Na exportação, os ganhos são aplicados antes dos cortes, com o som ainda no tempo da fonte**, e cada emenda recebe 10 ms de fade de cada lado. O grafo vai num arquivo ao lado da saída e é apagado no fim.
12. **O áudio decodificado é colocado no tempo do arquivo** (`aresample=…:async=1:first_pts=0`). Sem isso, numa mídia cuja faixa de áudio começa em 1,0 s, o som chegava às análises 0,98 s adiantado, e todo corte cairia quase um segundo antes do lugar. As fixtures começam em zero e dão os mesmos números com e sem a correção; o caso tem teste próprio em `ae-media`.

### Análises e interface

13. **DESVIO da §7 da especificação: a waveform vai para a interface como JSON, não como binário.** Vai só o trecho visível, já reduzido a cerca de um par de picos por pixel do dispositivo (no máximo 8 192 pares), pedido de novo só quando a visão fica parada por 80 ms; a última waveform lida fica em memória no shell. A §7 quer binário para não trafegar "JSON gigante"; com o trecho limitado, o JSON tem dezenas de KB no pior caso. O `tauri::ipc::Response` binário exigiria tirar esse comando dos bindings gerados pelo tauri-specta.
14. **A waveform é desenhada na grade de pixels do dispositivo**, uma barra por pixel físico. Desenhada em pixels CSS, numa tela com escala de 150% cada linha caía entre dois pixels e precisava ser suavizada: a timeline de 2 h ficou em 39,5 quadros por segundo numa janela de 1920×1080. Na grade de pixels ficou em 60, com escala de 100%, 125%, 150% e 175%.
15. **DESVIO do ADR 0004: a prévia pula os cortes com um seek num único elemento de vídeo, que continua tocando**, e não com os dois elementos que a prova P1 mediu. O ADR 0004 tinha rejeitado o elemento único por esperar que cada seek congelasse a imagem por vários quadros. Isso não se confirmou, e a decisão foi revista com medição:

    - A prova P1 (`S0-A4`) passou a medir **o player do produto**, na mesma lista de 50 cortes e com a mesma régua (do último quadro de um trecho ao segundo quadro mostrado depois dele, menos os dois quadros ideais; adiantado reprova tanto quanto atrasado). Antes ela media uma classe à parte (`cutPlayer.ts`), que o produto não usava e que saiu do código.
    - O `accept` da Sprint 2 repete a medição no proxy, que é o que o produto toca, e faz as duas que o ADR 0004 tinha deixado para esta sprint: trechos mantidos de 1 e 2 quadros, e um arquivo longo.

    | Pulos retomados no quadro certo, com até 1 quadro de diferença | Resultado |
    |---|---|
    | Lista da prova P1, fixture original (keyframe a cada 1 s, com quadros B) | 50 de 50, de −0,51 a +0,01 quadro. Em uma de quatro execuções foram 49, com um pulo 8 quadros atrasado |
    | Lista da prova P1, proxy da fixture (keyframe a cada 0,5 s) | 50 de 50, de −0,51 a +0,01 quadro. Na auditoria, em uma de duas execuções foram 49: o primeiro pulo da lista saiu 1,52 quadro atrasado, no quadro certo |
    | Trechos de 15 quadros alternados com trechos de 1 e 2, proxy da fixture | 9 de 12, de −1,94 a +0,96 quadro, nenhum quadro errado. Os 3 de fora são os pulos para dentro dos trechos de 1 quadro |
    | Cortes de 19 a 23 s, proxy de 10 min em 1080p | 24 de 24, de −0,51 a +0,01 quadro |

    O seek é disparado quando o último quadro antes do corte vai para a tela e cai no começo do primeiro quadro depois do corte. O pulo sai meio quadro adiantado: aquele último quadro fica na tela por uns 17 ms em vez de 33. Foi a melhor de três variantes medidas na fixture original:

    - **seek na hora, sem pausar** (a escolhida): nenhum quadro errado, meio quadro adiantado;
    - **esperar o último quadro acabar para então fazer o seek:** um quadro do corte aparecia em todos os 50 pulos, porque quando o seek chegava o quadro seguinte já estava a caminho da tela;
    - **pausar no último quadro, fazer o seek e voltar a tocar:** nenhum quadro errado, mas voltar a tocar depois de um seek custa cerca de 45 ms, e o pulo sai um quadro atrasado.

    **Um trecho mantido de um único quadro quase não aparece na prévia:** os dois pulos seguidos trocam o quadro em poucos milissegundos, e o pulo para dentro dele sai de 1,7 a 1,9 quadro adiantado, sem nenhum quadro errado. Esperar uma atualização de tela antes do segundo pulo foi medido e não resolveu (o quadro ficava uns 20 ms na tela e o pulo seguinte saía 1,3 quadro atrasado), então o player ficou sem essa espera. O motor de cortes não deixa trechos tão curtos (a fala mínima mais as margens passam de 6 quadros); só uma edição à mão chega a isso, e a exportação o inclui normalmente. Trechos de 2 quadros ficam dentro da meta. Por isso a lista de trechos curtos reprova o `accept` só se um quadro errado aparecer, e o tempo dela é informativo.

    O que se perde diante dos dois elementos: o meio quadro de adiantamento (eles mediram 0,00); o pulo passa a depender do tempo do seek, que os dois elementos escondiam deixando o trecho seguinte pronto de antemão; e não há fade de áudio no pulo da prévia (a exportação tem). Não foram medidos monitores que não sejam de 60 Hz (a máquina tem um só) nem proxies de 2 h (a fixture de 2 h só é gerada no teste de estabilidade, Sprint 6). Se a medição piorar com mídia real, o player de dois elementos está no histórico (`apps/desktop/src/player/cutPlayer.ts`, até o commit `c9f4cc9`).
16. **Cenas são procuradas no proxy quando o app analisa** (mesma imagem, decodificação mais rápida) **e no original quando a CLI analisa** (ela não gera proxy). As duas leituras usam a mesma chave de cache, então o resultado guardado não diz de qual imagem veio (apontado pela auditoria). A origem entra na chave na Sprint 3, antes de alguma coisa usar as cenas. **Corrigido na Sprint 3** (ADR 0013, item 4).
17. **A lista de revisão mostra 100 itens por vez.** Um vídeo de 2 h tem milhares de cortes.
18. **Todo erro de comando é gravado no log, em `CommandError::new`**, além de chegar ao usuário.

### Organização do código

19. **O `ae-cuts` tem duas camadas.** O motor (`suggest`, `reprocess`) é puro e não conhece arquivo nem banco. A camada de projeto (`project.rs`) lê as análises do cache e grava as operações como comandos; por ela o `ae-cuts` depende de `ae-analysis` e `ae-store`. O app e a CLI usam a mesma camada.
20. **A descoberta de mídia** (extensões aceitas, busca recursiva em pastas) saiu do shell para `ae-media`, e a CLI passou a aceitar pastas no `import`.
21. **Planicidade espectral com uma FFT própria de 512 pontos** (40 linhas em `breath.rs`), em vez de uma dependência.

### Medições

22. **O S2-A6 mede as emendas onde um estalo apareceria.** Os silêncios que o motor corta são quietos dos dois lados, e ali uma emenda sem fade também não estala. O `accept` exporta, pelo caminho do produto, cortes feitos no meio de 12 palavras e mede o maior degrau entre amostras a até 2 ms de cada emenda; depois renderiza as mesmas emendas sem fade, como controle. O limite é 0,02 da escala, e o controle sem fade precisa passar dele, senão a medição não vale. Medido: 0,004 da escala com os fades e 0,163 sem eles.
23. **Os testes de navegador rodam um por vez**, e o de quadros por segundo roda numa janela de 1920×1080 com escala de 150%, com 3 000 cortes e 240 miniaturas, sem ler o canvas de volta enquanto mede. O critério pede 60 quadros por segundo; o teste reprova abaixo de 58, ou com mais de 5% dos quadros acima de 25 ms. A folga é para o sistema tropeçar em alguns dos 300 quadros medidos, não para uma timeline lenta. Medido: 60,0, com nenhum quadro acima de 25 ms. Na auditoria, duas execuções: 59,80 (um quadro de 33,2 ms entre 299) e 59,99 (pior quadro de 16,9 ms). O auditor registrou o limiar de 58 como ressalva ao S2-A7.

## Alternativas consideradas

- **Guardar no cache os trechos de fala já decididos:** rejeitada. Mudar a intensidade ou um parâmetro rodaria o modelo de novo (ADR 0011).
- **Uma pilha de desfazer por mídia:** rejeitada; a especificação pede uma pilha global, e legendas e música vão cruzar mídias.
- **Arredondar cada borda de corte ao quadro mais próximo:** era a primeira versão; ver item 10.
- **`first_pts=0` só nas análises, e não na decodificação comum:** rejeitada. A transcrição (Sprint 3) precisa da mesma referência de tempo, e duas decodificações com referências diferentes seriam uma armadilha.
- **Player de dois elementos (ADR 0004) integrado ao player interativo:** não foi feito. Dobraria o controle do player (pausa, seek, timecode e atalhos sobre dois elementos que se revezam) para ganhar meio quadro; ver as medições do item 15.
- **Desenhar a waveform com um caminho só, em pixels CSS:** era a primeira versão; ver item 14.
- **`rustfft` para a planicidade espectral:** rejeitada; uma FFT de tamanho fixo cabe em 40 linhas.
- **`clap` na CLI:** adiada de novo. `ae process` tem três opções com valor.

## Consequências

- **Desfazer pode reverter uma edição de outra mídia** que não a selecionada. A visão da outra mídia é recarregada quando ela é selecionada; a interface ainda não avisa em qual mídia o desfazer agiu.
- **A prévia e a exportação podem divergir em um quadro por corte:** a prévia arredonda cada borda sozinha, a exportação acompanha o tempo acumulado (item 10).
- **Com a faixa de voz trocada, todas as análises de áudio são refeitas**; só as cenas são reaproveitadas.
- **A CLI analisa as cenas no original**, mais devagar que o app em fontes pesadas. Em 10 minutos de 1080p sintético a análise completa levou de 31 a 40 s (meta de 60 s).
- **Fluidez no app real:** a meta de 60 quadros por segundo do S2-A7 é medida no Edge sem interface, onde o relógio de quadros é exato. Na janela real desta máquina (Iris Xe, escala de 125%), a sonda mediu 60,0 quadros por segundo com zoom e rolagem a cada quadro, igual aos 60,0 com a janela parada; numa execução anterior tinha medido 54,0. A medição na janela real oscila com o que mais a máquina estiver fazendo, por isso a sonda só reprova abaixo de 30.
- **Mídia com a faixa de áudio começando antes do zero** tem o início do som aparado na análise, do mesmo jeito que o player faz.
- **O motor de cortes decide só pelo som** (fala, nível e respirações). A §9.1 lista também as cenas e as palavras como entrada, sem dizer o papel das cenas: elas são detectadas e guardadas no cache, e nada as usa ainda. Takes repetidos e vícios de linguagem dependem das palavras e entram com a transcrição, na Sprint 3.
- **A faixa de voz continua sendo a primeira faixa de áudio.** A escolha pelo usuário e o padrão pela faixa com mais fala (§8) dependiam do detector de fala, que chegou nesta sprint, e ainda não foram feitos; precisam entrar antes da transcrição (Sprint 3), que lê a mesma faixa.
