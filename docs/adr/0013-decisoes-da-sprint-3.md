# ADR 0013 — Decisões da Sprint 3 (transcrição, edição pelo texto, vícios e takes)

- **Status:** em elaboração (fecha com a sprint; os itens marcados "a medir" ainda não têm número)
- **Data:** 2026-12-10
- **Sprint:** 3

## Contexto

A Sprint 3 traz a transcrição e tudo o que depende das palavras: edição pelo texto, vícios de linguagem, takes repetidos e fila de revisão. Ela começa pelos apontamentos da auditoria da Sprint 2, que mexem em decisões do ADR 0012. Várias escolhas não estavam fechadas na especificação, e três são **desvios** dela (itens 7, 9 e 14).

## Decisão

### Correções vindas da auditoria da Sprint 2

1. **Nada sugerido entra numa região rejeitada.** A regra do ADR 0012 (item 7) descartava só a sugestão com mais da metade dentro da região rejeitada, e uma sugestão maior que a contivesse passava inteira. Agora, das sugestões que sobram, as regiões rejeitadas são recortadas: a sugestão volta como os pedaços em volta delas (pedaço com menos de 40 ms é descartado). Conferido reintroduzindo o defeito: os testes do motor e o teste pelo arquivo de projeto (`crates/ae-cuts/tests/project.rs`) falham.
2. **O projeto registra as análises também quando elas vêm do cache.** `ensure_analysed` saía cedo quando não havia nada a rodar, e o segundo projeto com a mesma mídia ficava sem os registros. O `accept` da Sprint 2 passa a exigir 5 registros nos dois projetos da sonda.
3. **As análises que só ouvem o áudio não esperam o proxy.** Waveform, loudness, fala e respirações entram na fila na importação, junto com o proxy; só as cenas esperam por ele. Se o proxy falhar ou for cancelado, os cortes funcionam assim mesmo. As cenas não rodam sem proxy no app: nada as usa ainda (ADR 0012, consequências).
4. **A chave de cache das cenas diz de qual imagem elas vieram** (`picture=original` ou `picture=proxy;h=720`). Corrige o item 16 do ADR 0012.
5. **Uma análise ou um proxy é feito por uma tarefa só.** O shell guarda quais chaves de cache alguma tarefa na fila ou em andamento vai produzir; pedir de novo o que já está a caminho não cria outra tarefa. É isso que permite o botão de repetir (item 6) e as duas chamadas da análise (na importação e depois do proxy) sem trabalho dobrado.
6. **Análise ou proxy que falha ou é cancelado tem saída na interface.** O botão [CORTES] vira "Analisar o áudio" (ou "Analisar de novo", com o motivo da falha), e a área do player ganha "Gerar o proxy". Os dois chamam o mesmo comando, que põe na fila só o que falta.
7. **A tela Histórico lista os comandos do projeto** (os 200 mais recentes, com o que foi desfeito marcado). Antes dizia "Nenhuma ação registrada", o que deixou de ser verdade com a pilha de desfazer.
8. **O ganho de uma operação é escrito com o sinal à parte** na exportação. Um ganho entre −0,99 e −0,01 dB saía positivo.

### Planejado para o restante da sprint (texto final depois das medições)

9. **DESVIO da §9.2: a transcrição usa o VAD Silero próprio (ADR 0011) para separar os trechos de fala, e não o VAD embutido do whisper.cpp.** O do whisper.cpp só aceita o modelo por caminho de arquivo, o que quebra a regra de nunca passar caminho a biblioteca C e pediria mais um download. O áudio vai para o whisper em trechos de até cerca de 30 s cortados nas pausas; silêncios longos não são transcritos. A medir: WER, erro de início de palavra e tempo.
10. **As palavras são resultado de análise, não edição:** ficam no projeto (tabela `word`) e no cache, fora da pilha de desfazer. Corrigir o texto, confirmar uma palavra e apagar palavras são comandos, com inverso.
11. **Apagar palavras cria um corte manual ancorado na primeira palavra apagada**, com o trecho no tempo da fonte. A âncora `Word` leva também a mídia (`asset_id`), para a operação continuar localizável se a mídia for transcrita de novo.
12. **Vícios de linguagem:** hesitações ("hã", "hum", "ahn", vogal alongada) contam sempre; "é", "tipo", "então", "assim", "sabe", "tá" e "aí" só quando isolados por pausas ou repetidos. A §9.1 punha "é", "sabe", "tá" e "aí" entre os que contam sempre; como verbo e advérbio eles são das palavras mais comuns do português, e a precisão pedida pelo S3-A4 não fecharia.
13. **Takes repetidos:** frases separadas por pausa, a anterior com pelo menos 60% das palavras repetidas no começo da seguinte, dentro de 20 s. A sugestão corta o take anterior até o começo do seguinte.
14. **Amostras reais sem WER:** não há texto de referência para os vídeos do usuário. O `accept` mede neles o que dá para medir sem gabarito (tempo, palavras por minuto, parcela de palavras com baixa confiança) e diz isso no relatório.

## Alternativas consideradas

- **Descartar a sugestão que contém uma região rejeitada, em vez de recortá-la:** rejeitada. O usuário perderia o corte do resto do silêncio por ter recusado um pedaço.
- **Rodar as cenas no original quando o proxy falha:** adiada até alguma coisa usar as cenas.

## Consequências

- **O histórico mostra o tipo de cada comando, não o que ele mudou.** Para ver o efeito é preciso desfazer.
- **A tarefa das cenas aparece na lista de tarefas como uma segunda "Análise" da mesma mídia.**
