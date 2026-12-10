# ADR 0013 — Decisões da Sprint 3 (transcrição, edição pelo texto, vícios e takes)

- **Status:** em elaboração (fecha com a sprint)
- **Data:** 2026-12-10
- **Sprint:** 3

## Contexto

A Sprint 3 traz a transcrição e tudo o que depende das palavras: edição pelo texto, vícios de linguagem, takes repetidos e fila de revisão. Ela começa pelos apontamentos da auditoria da Sprint 2, que mexem em decisões do ADR 0012. Várias escolhas não estavam fechadas na especificação, e três são **desvios** dela (itens 9, 15 e 22).

## Decisão

### Correções vindas da auditoria da Sprint 2

1. **Nada sugerido entra numa região rejeitada para o mesmo módulo.** A regra do ADR 0012 (item 7) descartava só a sugestão com mais da metade dentro da região rejeitada, e uma sugestão maior que a contivesse passava inteira. Agora as regiões rejeitadas são recortadas de toda sugestão: ela volta como os pedaços em volta delas (pedaço com menos de 40 ms é descartado). Conferido reintroduzindo o defeito: os testes do motor e o teste pelo arquivo de projeto (`crates/ae-cuts/tests/project.rs`) falham.
2. **O projeto registra as análises também quando elas vêm do cache.** O `accept` da Sprint 2 passa a exigir 5 registros nos dois projetos da sonda.
3. **As análises que só ouvem o áudio não esperam o proxy.** Waveform, loudness, fala e respirações entram na fila na importação, junto com o proxy; só as cenas esperam por ele. Se o proxy falhar ou for cancelado, os cortes funcionam assim mesmo.
4. **A chave de cache das cenas diz de qual imagem elas vieram** (`picture=original` ou `picture=proxy;h=720`). Corrige o item 16 do ADR 0012.
5. **Um proxy ou uma análise é feito por uma tarefa só.** O shell guarda as chaves de cache que alguma tarefa na fila ou em andamento vai produzir; pedir de novo o que já está a caminho não cria outra tarefa.
6. **Análise ou proxy que falha ou é cancelado tem saída na interface:** o botão [CORTES] vira "Analisar o áudio" (ou "Analisar de novo", com o motivo da falha), e a área do player ganha "Gerar o proxy".
7. **A tela Histórico lista os comandos do projeto** (os 200 mais recentes, com o que foi desfeito marcado).
8. **O ganho de uma operação é escrito com o sinal à parte** na exportação. Um ganho entre −0,99 e −0,01 dB saía positivo.

### Transcrição

9. **DESVIO da §9.2: a transcrição usa o VAD Silero do `ae-analysis` (ADR 0011) para separar os trechos de fala, e não o VAD embutido do whisper.cpp.** O do whisper.cpp só aceita o modelo por caminho de arquivo (regra de nunca passar caminho a biblioteca C) e pediria mais um download. Os trechos de fala, com 200 ms de folga de cada lado, vão para o modelo em janelas de até 28 s; uma pausa de 2 s ou mais abre outra janela. O áudio é lido uma vez, enquanto o FFmpeg decodifica, e a memória fica em uma janela, qualquer que seja a duração da mídia (resolve a consequência do ADR 0006 sobre mídias de várias horas).
10. **O tempo de cada palavra vem do alinhamento do modelo (DTW), lido de outro jeito.** Medido na fixture: o tempo que o DTW dá a um token cai no fim do som dele, não no começo. O primeiro token de uma palavra ficava de 100 a 600 ms depois do começo dela (mediana de 272 ms); o token anterior, a menos de 50 ms na maioria das palavras. Então uma palavra começa onde o token anterior foi alinhado, vírgulas e pontos incluídos, e termina onde o seu último token foi. Os tempos dos tokens sem alinhamento (`t0`, `t1`) foram medidos também: mediana de 95 ms, mas com erros de até 968 ms.
11. **As bordas das palavras se ajustam à fala detectada** (o "refinamento por energia" da §9.2): nenhuma palavra começa ou termina numa pausa; a primeira palavra de um trecho começa com ele se estiver a até 150 ms; a última termina com ele. Resultado na fixture: erro mediano de início de 35 ms, 90% a até 149 ms.
12. **No prompt de cada janela vão hesitações escritas e o glossário do projeto** (§9.1 e §9.2). O glossário fica no arquivo de projeto, numa tabela de configurações fora da pilha de desfazer.
13. **A confiança de uma palavra é a média da probabilidade dos seus tokens**, sem a pontuação. Abaixo de 60% ela vai para a fila de revisão.
14. **A transcrição fica no cache** (chave: mídia, faixa de voz, modelo, idioma e prompt) e entra no projeto como um comando, com os vícios e takes encontrados nela, como pede a regra da §4 para resultados de tarefas. Desfazer leva a transcrição inteira. Cada palavra guarda o texto ouvido (`heard`) além do texto corrigido.
15. **DESVIO: o `whisper-rs` 0.16 tem um defeito no callback de interrupção** (`set_abort_callback_safe` guarda a closure dentro de uma caixa e a lê de volta como se fosse a closure, comportamento indefinido; na prática interrompia toda chamada). O callback é próprio: uma função `extern "C"` que lê a flag do `CancelToken`, exposta pelo `ae-tasks`. Cancelar uma transcrição para no meio da janela.
16. **Uma transcrição por vez:** a tarefa usa a classe `GpuHeavy` (limite 1), com ou sem placa de vídeo, para nunca haver dois modelos na memória (§2.2). Usa metade dos núcleos.

### Modelos

17. **Download pelo TLS do Windows** (`ureq` com `native-tls`, que usa o schannel e os certificados do sistema): nada de pilha TLS própria para compilar. Só endereços `https`. O download continua de onde parou (cabeçalho `Range`), retoma sozinho uma conexão que cai, recusa um servidor cujo arquivo tem outro tamanho e só dá o nome final ao arquivo depois de conferir tamanho e SHA-256. Importar um arquivo identifica o modelo pelo tamanho e confere tudo do mesmo jeito.
18. **Perfil de hardware:** a memória e a placa de vídeo dedicada vêm do sistema (DXGI). O modelo recomendado segue a §9.2 e o ADR 0006: placa dedicada de 6 GB ou mais, `large-v3-turbo`; de 4 GB, `small` na placa; sem ela, `small` no processador (`base` com menos de 4 GB de memória). A escolha do usuário fica em `%APPDATA%\ParecerEdit\settings.json`; os modelos, em `%LOCALAPPDATA%\ParecerEdit\models`.
19. **O build com Vulkan continua desligado por padrão**, pelas razões do ADR 0006 (CI e máquinas sem o SDK; a pasta de build precisa de caminho curto). O app só usa a placa de vídeo num build com a feature `vulkan`, que o instalador (Sprint 6) decide. Nesta máquina a placa integrada foi mais lenta que o processador, então nada muda aqui. A CLI roda sempre no processador.

### Edição pelo texto, vícios e takes

20. **Apagar palavras cria um corte manual**, aceito e fixado, ancorado na primeira palavra apagada, com a lista das palavras. Quando as palavras apagadas são uma frase inteira (há pausa antes delas), o corte vai até o próximo som, para não sobrarem duas pausas. Restaurar diminui, divide ou desfaz esse corte; restaurar uma palavra que está sob o corte de uma sugestão aceita rejeita a sugestão. A âncora `Word` leva também a mídia.
21. **Corrigir e substituir mudam só o texto**, nunca um corte: o texto é o que a tela mostra e o que as legendas vão dizer. Substituir troca a palavra inteira, sem diferenciar maiúsculas e mantendo a pontuação em volta, num comando só.
22. **DESVIO da §9.1 nos vícios:** "é", "sabe", "tá" e "aí" contam só isolados por pausas ou repetidos, como "então", "assim" e "tipo". A §9.1 os punha entre os que contam sempre, mas como verbo e advérbio estão entre as palavras mais comuns do português. "Hã", "hum", "ahn", "né" e vogais esticadas contam sempre. Fala que o detector ouviu e o modelo não escreveu, de 100 ms a 1 s, entra como candidata. O corte leva o vício e até 400 ms da pausa depois dele.
23. **Take repetido:** frases separadas por pausas de 300 ms ou mais; uma frase de duas palavras ou mais cujas palavras, em pelo menos 60%, abrem a frase seguinte, que é mais longa (a primeira foi interrompida), a até 20 s dela. O corte vai do começo do take abandonado ao começo do que fica.
24. **Uma região rejeitada bloqueia só o módulo para o qual foi rejeitada** (a regra da §4 fala do "mesmo módulo"): recusar o corte de um take não diz nada sobre o silêncio dentro dele. As sugestões de outros módulos não bloqueiam uma sugestão (cortes que se sobrepõem viram um só no resultado); um corte feito ou ajustado pelo usuário bloqueia.
25. **Fila de revisão:** cortes de silêncio com confiança abaixo de 75%, vícios, takes e palavras abaixo de 60%. `A` aceita o corte ou confirma a palavra; `R` rejeita o corte ou abre a correção da palavra.

### Medições

26. **Amostras reais sem taxa de erro:** não há texto de referência para os vídeos do usuário. O `accept` mede neles o que dá para medir sem gabarito (velocidade, palavras por minuto e parcela de palavras com baixa confiança). A lista fica em `config-local/amostras-reais.txt`, fora do git.
27. **Cache do driver da GPU dentro de `ParecerEdit`:** no segundo computador de desenvolvimento (i5-12400F, RTX 4060), o NVENC fez o driver da NVIDIA criar `%APPDATA%\NVIDIA\ComputeCache` na primeira codificação, e os quatro `accept` reprovaram o `INV-dados`. Todo processo do FFmpeg e do FFprobe agora recebe `CUDA_CACHE_PATH` apontando para `%LOCALAPPDATA%\ParecerEdit\cache\gpu-driver`, no app e na CLI. Conferido à mão: com a variável, nada aparece em `%APPDATA%`, e o driver cria a pasta se ela não existir. No primeiro computador (Iris Xe, QSV) a pasta nunca apareceu.
28. **Teste "miniaturas quebradas" clica num tempo, não num pixel fixo:** o painel lateral da Sprint 3 deixou a linha do tempo com 608 pixels no Playwright, e o clique em x = 300 caía na borda do corte de 30 s, que pega a borda em vez de mover o cursor. O teste falhava sempre, também com a máquina ociosa; não era carga do Lightroom, como o primeiro diagnóstico supôs. O clique agora vai em 20 s, calculado pelo modelo da linha do tempo, longe das bordas.
29. **Download de modelo por http só na própria máquina:** `check_url` aceita `https://` e, sem TLS, apenas `http://127.0.0.1:` e `http://localhost:`, que é onde os testes de integração de `crates/ae-transcribe/tests/models.rs` servem os arquivos. Os testes de integração compilam o crate sem `cfg(test)`, então a exceção fica no código de produção. O manifesto é embutido no binário e só traz URLs `https://` do Hugging Face, e todo arquivo baixado ainda passa pela conferência de tamanho e SHA-256; um servidor local não consegue entregar um modelo diferente do manifesto.

## Alternativas consideradas

- **Descartar a sugestão que contém uma região rejeitada, em vez de recortá-la:** rejeitada. O usuário perderia o corte do resto do silêncio por ter recusado um pedaço.
- **Rodar as cenas no original quando o proxy falha:** adiada até alguma coisa usar as cenas.
- **O VAD do whisper.cpp na transcrição:** ver item 9.
- **`t0` dos tokens como início da palavra:** ver item 10.
- **`reqwest`:** já está na árvore pelo Tauri, mas é assíncrono e traria um runtime para a CLI e o núcleo; o `ureq` é síncrono, como as tarefas.
- **`rustls`:** o provedor padrão (aws-lc) precisa de cmake e NASM para compilar no Windows.

## Consequências

- **O histórico mostra o tipo de cada comando, não o que ele mudou.**
- **A tarefa das cenas aparece na lista de tarefas como uma segunda "Análise" da mesma mídia.**
- **Um comando de transcrição guarda as palavras inteiras:** cerca de 3 MB num vídeo de 2 h.
- **Os tempos das palavras foram calibrados numa voz sintética.** Em fala real, o erro de início deve ser maior; as amostras reais não têm gabarito de tempo.
