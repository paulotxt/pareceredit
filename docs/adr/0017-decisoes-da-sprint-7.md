# ADR 0017 — Decisões da Sprint 7 (sound effects)

- **Status:** aceito
- **Data:** 2026-12-11
- **Sprint:** 7

## Contexto

A Sprint 7 traz os sound effects (§10): biblioteca procedural, importação do usuário, sugestões a partir de cenas, legendas e palavras destacadas, modos de uso, faixa na timeline e mistura na exportação. A §10 pede que cada sprint da v2 comece com um ADR que detalha o módulo. As regras de medição dos critérios S7-A1 a S7-A4 ficam escritas aqui antes da primeira medição, como na Sprint 6.

## Decisão

### Biblioteca procedural

1. **Dez categorias, quatro variantes cada (40 sons).**
   - Categorias: whoosh, impact, pop, click, glitch, riser, bass hit, transition, cinematic e ambient.
   - Síntese própria em `crates/ae-effects/src/generate.rs`: ruído rosa, filtros biquad com varredura, senos com glissando, saturação e um reverberador de Schroeder. Nenhuma amostra de terceiros, então a biblioteca padrão não tem questão de licença.
   - Cada variante nasce de uma semente fixa. A mesma semente dá as mesmas amostras em qualquer máquina, o que um teste confere.
   - Os sons têm um id estável (`whoosh-2`), e o projeto guarda o som pelo id.
2. **Arquivos.**
   - WAV estéreo, 32 bits float, 48 kHz.
   - Gerados no primeiro uso em `%LOCALAPPDATA%\ParecerEdit\effects\builtin-v<versão>` (invariante 7). Cada arquivo é gravado com nome temporário e renomeado. Os 40 levam cerca de 1,3 s.
   - `GENERATOR_VERSION` muda sempre que um gerador muda. Os arquivos vão então para outra pasta, e os projetos continuam achando os sons pelo id.
   - Duração mínima de 0,6 s. Um som curto, como pop ou click, termina em silêncio. Abaixo de 400 ms (um bloco do BS.1770), o loudness integrado não existe.

### Loudness (S7-A3)

3. **Alvo: −18 LUFS integrado, com true peak de no máximo −1 dBTP.**
   - A normalização roda em Rust (`loudness.rs`): BS.1770-4 com o filtro K a 48 kHz, blocos de 400 ms a cada 100 ms, gates de −70 LUFS e −10 LU, e true peak por interpolação 4×.
   - Quando o ganho sozinho passaria do teto de pico, um limitador com 1,5 ms de antecipação e 50 ms de retorno baixa os picos, e a medição se repete até o som ficar a 0,1 LU do alvo. Se o pico ainda passar do teto entre amostras, o limitador mira mais baixo.
   - Um som que não assenta é erro do gerador, e um teste cobre os 40.
4. **Regra do S7-A3, fixada antes da medição:**
   - Cada arquivo da biblioteca padrão é medido pelo `ebur128` do FFmpeg, independente do normalizador. O critério passa quando todos ficam a ±1 LU de −18 LUFS.
   - As cópias normalizadas de efeitos importados também entram no critério. O teste de aceite importa um som de fixture (item 6).
   - O true peak, de no máximo −1 dBTP pela mesma medição, é registrado na nota, sem entrar no critério.
5. **Sondagem (2026-12-11, `generator v1`), feita para escolher o alvo:**
   - O `ebur128` deu −18,0 LUFS nos 40 arquivos, com true peak máximo de −2,3 dBTP (ambient-3 em −3,2).
   - Os sons de pico mais alto em relação ao loudness (click e pop) chegam ao alvo com o limitador, sem passar do teto.

### Importação de efeitos do usuário

6. **Cópia normalizada, original intocado.**
   - O FFmpeg decodifica o arquivo escolhido para PCM estéreo de 48 kHz, sem passar o caminho a biblioteca C.
   - A cópia normalizada vai para `%APPDATA%\ParecerEdit\effects\user-<hash>.wav`, onde já ficam as fontes importadas. O arquivo do usuário nunca é escrito (invariante 1).
     - **Por que não `%LOCALAPPDATA%`:** tudo lá pode ser apagado e refeito, como o cache. Uma cópia importada não pode ser refeita se o original tiver sido movido, e os projetos citam o som pelo id. É conteúdo do usuário, como as fontes, e não cache.
     - O id é `user-` mais os 16 primeiros caracteres do hash rápido do arquivo escolhido. Importar o mesmo arquivo de novo mantém o id e atualiza nome, categoria e licença.
   - A licença é obrigatória na importação: um texto livre, como "CC0", "comprado em …" ou "gravação própria". Ela fica com nome, categoria e origem em `effects\index.json`.
   - Um som curto ganha silêncio até 0,6 s. Um som sem nada a medir (silêncio) é recusado com erro, e um som com mais de 30 s também.

### Operações e âncoras (S7-A2, S7-A4)

7. **`OpKind::Sfx`**, com estes parâmetros: id do som, volume em dB (0 = nível da biblioteca), deslocamento em relação à âncora, entrada e saída dentro do som (aparar), e `enabled`.
   - **Âncora:**
     - `Word` para efeitos ligados a palavras (destaque, impacto, entrada de bloco);
     - `Source` para efeitos ligados à mídia (mudança de cena, efeito posto à mão no player).
   - **Posição na saída:** o tempo da âncora na mídia, levado à timeline pelo mapa de cortes. Se a palavra ou o ponto da âncora estiver num trecho cortado, o efeito some da saída. A operação continua no projeto e volta quando o corte é desfeito.
   - **Duração:** um efeito toca inteiro na saída, mesmo que passe por uma junção de cortes. O bus de efeitos está em tempo de saída.
   - **Desativar, substituir, excluir:** `enabled = false`, troca do id do som e remoção da operação, cada um como comando com desfazer.
8. **`OpKind::Emphasis`: palavra destacada.**
   - A especificação usa "palavras destacadas" como gatilho (§10) e para o zoom de ênfase (Sprint 9), mas o modelo não tinha esse conceito. O destaque dos templates é a palavra sendo falada, que muda a cada palavra.
   - Uma marca manual por palavra, ancorada em `Word`, com dois níveis: `destaque` e `impacto`. O usuário marca as palavras no painel de transcrição.
   - É um gatilho confiável, como pede a §10, porque quem decide é o usuário. Não há detector automático de ênfase.

### Sugestões (S7-A1)

9. **Gatilhos e categorias:**
   - **mudança de cena:** transition;
   - **entrada de bloco de legenda:**
     - whoosh quando a entrada do template é fade, slide ou nenhuma;
     - click quando é uma animação (pop, typewriter, palavra a palavra);
     - é a integração "whoosh na entrada, click na animação";
   - **palavra com destaque:** pop ("pop no destaque");
   - **palavra com impacto:** bass hit ("bass hit no impacto").

   Glitch, riser, impact, cinematic e ambient ficam para uso manual: nenhum gatilho confiável pede esses sons.
10. **Intensidades e regras.** As regras valem em tempo de saída e ficam numa função pura, que recebe gatilhos e fala já mapeados para a saída.

    | Intensidade | Orçamento | Intervalo mínimo |
    |---|---|---|
    | Baixa | 2 por minuto | 6 s |
    | Média (padrão) | 4 por minuto | 3 s |
    | Alta | 8 por minuto | 1,5 s |

    - **Orçamento:** em nenhuma janela de 60 s da saída há mais efeitos do que o orçamento.
    - **Intervalo mínimo:** entre o início de dois efeitos.
    - **Sem repetição:** dois efeitos consecutivos, na ordem da saída, nunca usam o mesmo arquivo. Por isso a biblioteca tem quatro variantes por categoria.
    - **Prioridade, quando o orçamento não cabe:** impacto, depois destaque, cena e entrada de bloco. Os gatilhos são escolhidos em ordem de prioridade e, dentro de cada uma, em ordem de tempo.
    - **Fala:**
      - fala é o trecho que o VAD marca como voz, com os parâmetros do motor de cortes;
      - um gatilho de cena ou de entrada de bloco que cairia sobre fala vai para a pausa mais próxima a até 400 ms, onde o efeito inteiro caiba sem tocar fala;
      - se não houver pausa assim, o efeito fica no lugar, sob ducking;
      - efeitos de palavra (destaque e impacto) caem sobre fala por definição e ficam sempre sob ducking;
      - **ducking:** todo efeito cujo trecho toca fala tem volume de no máximo −14 dB em relação à biblioteca (−32 LUFS, cerca de 16 LU abaixo de uma voz a −16 LUFS);
      - fora da fala, o volume padrão é −6 dB.
    - **S7-A1:** o proptest gera gatilhos, fala e intensidade ao acaso, roda a própria função de posicionamento do motor e confere na saída dela:
      - o orçamento em toda janela de 60 s;
      - o intervalo mínimo;
      - nenhum arquivo repetido em seguida;
      - nenhum efeito sobre fala acima de −14 dB.
11. **Modos:**
    - **Automático:** as sugestões entram como `Accepted`;
    - **Sugestões (padrão):** entram como `Suggested`, para aceitar ou recusar;
    - **Manual:** o motor não roda, e os efeitos são postos à mão. Passar para Manual tira só as sugestões pendentes que o usuário não alterou. Ficam:
      - os efeitos aceitos pelo usuário, que estão fixados (invariante 3);
      - os efeitos aceitos pelo modo Automático, porque o modo Manual existe para parar o motor, não para desfazer o que ele fez: uma nova rodada em outro modo os substitui;
      - uma sugestão que o usuário alterou (som ou volume), que fica fixada e espera a resposta dele. O painel só oferece "tirar as sugestões pendentes" quando há alguma que ele possa tirar.

    Reprocessar segue a `ESPECIFICACAO.md` §5: substitui as operações `Auto` com `pinned = false`, tanto `Suggested` quanto `Accepted`. Assim, rodar o modo Automático de novo com outra intensidade muda de fato o resultado.
    - **Aceitar é uma decisão do usuário e fixa o efeito** (`pinned = true`). O efeito aceito fica como está nas rodadas seguintes e conta como espaço fixo no orçamento, no intervalo e na repetição. O que o modo Automático aceitou não é fixo e é substituído. O botão **Manter** do painel fixa um desses efeitos. Voltar um efeito a pendente desfaz a fixação.
    - Uma recusada é lembrada pelo gatilho (a mesma palavra, ou o mesmo instante de cena), e o motor não a sugere de novo.
    - Uma rodada no modo Sugestões depois de uma no Automático troca os efeitos automáticos por sugestões, para revisão.
    - Um efeito que fica, uma recusa ou uma marca que não podem ser lidos (parâmetros corrompidos) interrompem a rodada com erro antes de gravar qualquer coisa.
    - **Histórico (auditoria da sprint):** no ciclo 1, uma rodada com intensidade menor podia apagar efeitos que o usuário aceitara. A primeira correção manteve todo efeito aceito, mas isso tornou permanente o que o modo Automático aceitara e contrariou a §5 (ciclo 2). A regra acima separa as duas coisas pela fixação.

    - **Âncoras:**
      - o efeito de palavra e o de entrada de bloco ficam ancorados na palavra (a primeira do bloco);
      - o de cena fica ancorado no instante da fonte;
      - o deslocamento até a pausa, ou até o início do bloco quando ele aparece antes da palavra, fica guardado como `offset_us`, e o efeito segue os cortes feitos depois.
    - **Modo e intensidade** são preferências do app (`settings.json`), a última escolha do usuário, enviadas a cada rodada. O que fica no projeto são os efeitos, com os estados deles. Por isso um projeto aberto em outra máquina não muda.
    - **Lote e CLI** exportam os efeitos que o projeto já tem. A receita do lote não roda o motor nesta sprint.
    - **Som ausente:** um efeito cujo som não está na biblioteca (cópia importada apagada, projeto aberto em outra máquina) continua no projeto, marcado como ausente. Exportá-lo ativo e aceito é um erro que nomeia o som (invariante 9), nunca um silêncio.

### Exportação e prévia (S7-A4)

12. **Um bus de efeitos em tempo de saída, renderizado em Rust e passado ao FFmpeg como FLAC.**
    - O Rust mistura os efeitos ativos (posição, volume, entrada e saída) num bus estéreo de 48 kHz e o envia por stdin a um encode FLAC de 24 bits, num arquivo temporário ao lado da saída, removido no fim.
    - Na exportação, o bus é uma entrada a mais.
    - **Alternativas descartadas:**
      - uma entrada por efeito com `adelay` e `amix` custa a duração inteira por efeito e passa do limite da linha de comando;
      - um WAV do bus de 2 h teria de 0,7 a 1,4 GB;
      - um segundo pipe nomeado ao lado do pipe das legendas pode travar.
    - **Sondagem (2026-12-11):** bus de 2 h com 720 efeitos da biblioteca, um a cada 10 s, em 5,4 s e 171 MiB. O silêncio custa quase nada em FLAC, então o tamanho acompanha os efeitos, não a duração.
13. **Lugar na cadeia (ordem fixa da §4):**
    - a voz cortada passa pela modelagem (EQ e compressor) e é somada ao bus com `amix=inputs=2:duration=first:normalize=0`;
    - só depois vêm o ganho final e o limitador (passos 7 e 8);
    - as duas passadas de medição do loudness incluem o bus, para que o ganho e a validação meçam o que é codificado;
    - sem a cadeia da voz, a soma passa por um limitador em −1 dBTP e não tem alvo de loudness, como a exportação sem cadeia de hoje.

    A modelagem e o acabamento ficam separados no grafo, para a música (passo 6) entrar entre eles na Sprint 8.
14. **Posições calculadas uma vez, em Rust.**
    - Um comando devolve as posições na saída, já pelo mapa de cortes. A prévia agenda os sons por Web Audio a partir delas e nunca as recalcula em TypeScript.
    - Prévia e exportação usam as mesmas posições, pelo mesmo princípio do invariante 5.
    - Cada efeito vem com a posição na saída e com o mesmo instante na mídia original, calculado pelo Rust com o mapa de cortes. O player segue a mídia original, então a prévia usa esse segundo valor.
    - A prévia toca só o que a exportação toca: efeitos ativos, aceitos e com o som presente na biblioteca. Uma sugestão pendente é ouvida pelo botão de ouvir do painel, não na reprodução.
    - O disparo segue o relógio da legenda: o tempo de mídia de cada quadro apresentado. Um efeito começa no quadro que cruza o seu início. Depois de uma busca ou de um pulo sobre um corte, só toca o efeito que começou há menos de 100 ms, já adiantado pelo atraso.
    - O som é lido pelo protocolo `stream` em faixas (`Range`), porque ele só responde sem faixa a arquivos de até 4 MiB, e um som importado de 30 s em float tem cerca de 11 MiB.
15. **Regra do S7-A4, fixada antes da medição:**
    - **Teste no PCM do bus:** com três efeitos, desativar um, substituir outro e excluir o terceiro. Confere energia presente ou ausente na janela de cada posição. O som substituído é reconhecido por correlação com o novo arquivo.
    - **Uma exportação real conferida com `astats` em janelas:** o efeito ativo aparece na janela dele, e o desativado e o excluído não aparecem.

## Consequências

- A biblioteca padrão não depende de download nem de licença de terceiros.
- Um gerador novo exige uma versão nova e regrava a pasta da biblioteca. Os projetos não mudam.
- A exportação ganha uma passada curta (o bus) e uma entrada a mais só quando há efeitos ativos.
