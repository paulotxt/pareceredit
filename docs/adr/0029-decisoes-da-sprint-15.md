# ADR 0029 — Decisões da Sprint 15 (faixas da sequência)

- **Status:** aceito
- **Data:** 2026-12-19
- **Sprint:** 15
- **Contexto:**
  - A Sprint 15 fecha as pendências de faixas da sequência (relatório da Sprint 13 e ADR 0025, item 17). As entregas e os critérios S15-A1 a S15-A4 estão em `docs/SPRINTS.md`.
  - A entrega 2, o aviso de um vídeo não analisado, já foi feita na Sprint 14 (`SequenceMusic.tsx`, chave `tracks.sequence.notAnalysed`). Ela entra aqui só como teste.
  - Este ADR é escrito antes de qualquer código. Ele parte do mapa do código atual (`logs/s15-mapa.md`):
    - a timeline da sequência, que hoje tem só a fila de clipes (`SequenceTimeline.tsx`);
    - a faixa de música da timeline de um vídeo (`Timeline.tsx`, `lanes.ts`);
    - os comandos da música da sequência (`tracks.rs`);
    - o `clip_edits` e o `program` da exportação (`ae-batch/src/sequence.rs`);
    - o ducking (`ae-tracks/src/ducking.rs`).

## Decisões

### A faixa de música na timeline da sequência (entrega 1)

1. **Onde fica.** A faixa fica abaixo da fila de clipes e tem a mesma altura e o mesmo desenho da faixa de música de um vídeo:
   - 30 px de altura, com o envelope do ducking (10 px) em cima;
   - os trechos em verde, ou em cinza quando o arquivo sumiu, com o nome e as batidas;
   - as regiões do ducking em verde, ou em amarelo quando foram ajustadas.
   
   A fila de clipes ocupa a altura que sobra e cede 32 px para a faixa (30 px e uma folga de 2), mantendo as miniaturas de até 40 px. Os trechos estão no tempo da sequência, como guardados. As regiões chegam do Rust já no tempo da timeline da sequência (item 9).
2. **Uma fonte para os dois lugares.** Hoje a música da sequência fica no estado local de `SequenceMusic.tsx`. Ela passa a ficar no estado do app, lido pela faixa e pela seção da música. Os dois se atualizam juntos depois de cada comando e também depois de desfazer e refazer (`undoSequence`, `redoSequence`).
3. **Gestos**, com as mesmas regras e funções da faixa de um vídeo (`pieceAt`, `dragSpan`, `snapPointer`, o ímã):
   - **Arrastar o corpo** move o trecho.
   - **Arrastar uma borda** apara o trecho. A borda do começo também muda o ponto de entrada no arquivo.
   - Os dois gestos chamam o comando que já existe, `set_sequence_music_span`, uma vez, ao soltar.
   - Dois trechos não se sobrepõem. O limite vem de `musicLimits`, e o Rust recusa com `Overlap`.
4. **Fades na faixa.** Hoje os fades só podem ser mudados por campos, mesmo num vídeo. Na faixa da sequência:
   - cada trecho ganha duas alças, nos cantos de cima, no fim do fade de entrada e no começo do fade de saída;
   - arrastar uma alça na horizontal muda o fade, de 0 até o comprimento do trecho, e os dois juntos nunca passam do comprimento;
   - ao soltar, o app chama `set_sequence_music_fades` uma vez;
   - o fade é desenhado como uma rampa no canto do trecho.
5. **O ducking desenhado.**
   - Arrastar uma região na vertical muda a profundidade, de 6 a 30 dB, como na faixa de um vídeo (`DB_PER_PIXEL`).
   - O menu de contexto da região tem "Desligar nesta região" e "Voltar ao padrão".
   - Os três gestos guardam o ajuste da região (item 10).
6. **Apagar e desfazer.**
   - Delete ou Backspace, com um trecho selecionado, chama `delete_sequence_music`. O mesmo vale para o menu de contexto do trecho.
   - Ctrl+Z e Ctrl+Y, na sequência, desfazem e refazem o último comando, que já é um comando só por gesto.
7. **Soltar um arquivo de áudio na faixa.**
   - Um arquivo solto do Windows sobre a faixa de música da sequência é posto ali, no instante do ponteiro: `add_sequence_music(caminho, instante)`.
   - Vale para as mesmas extensões de áudio que a seção da música já aceita.
   - Um arquivo que não é áudio, ou que cai fora da faixa, segue para a importação de sempre (`importPaths`).
   - O evento de soltar do Tauri traz a posição, em pixels físicos da janela. A faixa diz se a posição cai nela (`hitTest`), convertendo pela escala da janela.
   - A timeline de um vídeo continua sem isso, porque está fora do escopo.

### A música e as sobreposições de cada vídeo na sequência (entrega 3)

8. **Presas ao clipe.** O `clip_edits` deixa de limpar a música, o ducking e as sobreposições do vídeo, e passa a deslocá-los e cortá-los para o clipe, como já faz com os efeitos:
   - **Deslocar:** subtrai o tempo de saída do vídeo onde o clipe começa.
   - **Cortar:** guarda só o que cai em `[0, comprimento do clipe)`.
     - Um trecho cortado no começo avança o `trim_us` pelo mesmo tanto. Isso vale para uma sobreposição de vídeo; numa imagem parada o `trim_us` fica zero.
     - Os fades do trecho ficam como estão: o fade de entrada de um trecho cortado começa no ponto do corte.
   - **Ducking:** as regiões do vídeo (as configurações e os ajustes dele) são deslocadas do mesmo jeito. Ficam só as que tocam o clipe.
   
   Assim, a exportação mistura a música do clipe no barramento de efeitos do segmento (`effects_bus`), e as sobreposições entram no segmento (`export_segment_of`), pelo mesmo código da exportação de um vídeo.
   - **Continua de fora:** a marca de cada vídeo. A sequência só usa a abertura e o encerramento do primeiro clipe (ADR 0025, item 13).
   - **Continua de fora:** o que atravessa clipes, que exigiria uma segunda codificação (`SPRINTS.md`).
   - **Invariante 1:** `SequenceEdits::inputs()` passa a incluir os arquivos da música e das sobreposições de cada clipe, e a exportação os confere antes de gravar.
   - **Na prévia:**
     - a música de cada clipe toca por uma segunda `BufferMusic`, agendada no mesmo relógio da exportação, como a música da sequência. Os trechos vão para o tempo da exportação: o começo de cada clipe na exportação mais o instante dentro do clipe. Junto vão as regiões do vídeo;
     - as sobreposições usam a mesma `OverlayLayer` do player de um vídeo, uma por palco, no tempo de saída do clipe.
   - **Um vídeo não analisado:** o `for_asset` recusa a música ducked de um vídeo cuja fala não foi analisada (`NotAnalysed`). Na exportação, isso vira o mesmo erro com o nome do vídeo que a música da sequência já dá. Na prévia, a música desse clipe toca sem baixar, e o vídeo é citado no aviso da Sprint 14.

### O ducking da música da sequência (entrega 4)

9. **As regiões na faixa.** O `SequenceTracksView` ganha as regiões, já no tempo da timeline da sequência.
   - Cada região leva o clipe onde a fala dela começa e o instante dessa fala no vídeo.
   - Elas são calculadas como na exportação, pelo `program`.
   - O Rust converte cada região do tempo da exportação para o tempo da timeline, pelo começo do clipe nos dois relógios, porque os dois diferem pelo arredondamento dos quadros de cada clipe.
   - O cálculo lê a fala de cada clipe no cache da análise, e só quando alguma música é ducked. Um vídeo não analisado não dá erro aqui: o aviso já existe.
10. **O ajuste de uma região.** O ajuste é guardado na própria sequência:
    - **Tipo:** `OpKind::Ducking` com `Anchor::Sequence`. Assim, `ae_sequence::clear` o apaga junto com a sequência.
    - **Parâmetros:** `{ "region": { "clip": id do clipe, "source_at": µs, "choice": … } }`, com o mesmo `RegionChoice` de um vídeo.
    - **Por que não `Anchor::Source`:** o `adjust_region` de um vídeo grava esse anchor, e reusá-lo faria o ajuste vazar para a música do próprio vídeo, além de não sair no `clear`.
    - **Como segue a fala:** pelo clipe e pelo instante da fonte. Ele vale mesmo quando o clipe muda de lugar ou é aparado, enquanto aquela fala estiver dentro dele.
    - **Clipe apagado:** o ajuste fica sem efeito e é ignorado. Se o clipe voltar por desfazer, o ajuste volta junto.
    - **Comando novo:** `adjust_sequence_duck_region(clip_id, source_at_us, choice | null)`.
    - **As configurações e os ajustes, separados:** as configurações do ducking da sequência são a operação `Ducking` com `Anchor::Sequence` **sem** a chave `region`. As duas leituras (`settings` e os ajustes da sequência) filtram por essa chave, porque hoje `settings` pegaria a primeira operação `Ducking` da sequência, que pode ser um ajuste.
    - **Exportação e prévia:** os ajustes entram no `program` como os de um vídeo entram no `regions`. Cada ajuste vai para o tempo da exportação, pelo clipe e pelo mapa de cortes dele. A região que contém esse instante usa a escolha.

### A pendência da Sprint 14 (ADR 0028, causa 3)

11. **A música volta no primeiro quadro fora.** Hoje a `BufferMusic` põe a música de volta só depois de 2 quadros seguidos a mais de 16 ms.
    - Ela passa a pôr de volta já no primeiro quadro em que estiver a mais de 1 quadro inteiro (1/30 s) da imagem.
    - A espera de 2 quadros fica só para o desvio pequeno, entre 16 ms e 1 quadro.
    - É uma mudança da prévia da sequência só. A regressão é o S14-A4 com a guarda do ADR 0028, medido de novo no accept desta sprint (item 15), como diagnóstico que não reprova a Sprint 15.

### Regras de medição

12. **S15-A1.**
    - **Como mede:** `e2e/sequence-fps.spec.ts` ganha a faixa de música, com o `sequence_tracks_view` simulado devolvendo 50 trechos e as suas regiões. A sequência é a do S13-A4: 20 clipes e 2 h.
    - **Regra do S13-A4:** pelo menos 58 quadros por segundo, com no máximo 5 % dos quadros acima de 25 ms, durante o mesmo gesto de rolar e aproximar.
    - **Controle:** o mesmo teste com o comando sem simulação precisa reprovar.
    - **Sem trapaça:** a medição conta os trechos desenhados, que precisam ser 50 na rolagem completa. Assim a faixa não pode passar por não desenhar nada.
13. **S15-A2.** Um teste de `ae-batch` exporta de verdade uma sequência de 3 clipes de vídeos sintéticos e imprime linhas `METRIC`, como o S8-A1.
    - **A sequência:**
      - 3 clipes sem cortes, cada um com um comprimento inteiro em quadros na taxa da sequência;
      - cada vídeo com um trecho de música, um tom de frequência própria, e uma sobreposição, uma imagem de cor sólida própria, os dois começando num instante conhecido dentro do clipe;
      - a música da sequência, um tom de 9 kHz ducked, sobre a fala de uma fixture com voz.
    - **Começo esperado:** a soma dos comprimentos dos clipes anteriores mais o instante dentro do clipe. Essa conta é feita no teste, sem chamar o `program`.
    - **Começo medido:**
      - música: o primeiro bloco de 1 quadro em que o tom do vídeo passa 20 dB acima do seu nível antes;
      - sobreposição: o primeiro quadro em que a cor da caixa vira a cor dela.
    - **Aprova:** todos os 6 começos ficam no quadro esperado ± 1 quadro.
    - **Ducking:** a música da sequência fica pelo menos 10 dB abaixo sob a fala, contra o nível sem fala, medido pelo tom, como no `tone_db`.
    - **Controles:**
      - com o começo esperado deslocado 3 quadros, a conta precisa reprovar;
      - com o ducking desligado, a queda precisa ficar abaixo de 10 dB.
14. **S15-A3.** Um e2e com IPC simulado (`e2e/sequence-music-lane.spec.ts`) faz cada gesto na faixa e confere a chamada que ele produz, com os argumentos esperados:
    - arrastar o corpo e as duas bordas;
    - as duas alças de fade;
    - a profundidade, o desligar e o voltar ao padrão de uma região;
    - apagar com a tecla e pelo menu;
    - desfazer e refazer;
    - soltar um arquivo de áudio, e um arquivo de vídeo, que vai para a importação.
    
    Depois de desfazer, a faixa mostra de novo o que o comando simulado devolve.
15. **S15-A4.** O `compat_metric` do S13-A5 passa a montar também o projeto com as faixas novas: a música da sequência com fades, um ajuste de região da sequência e a música e uma sobreposição num vídeo que está num clipe. As regras são as mesmas do S13-A5:
    - a CLI da v2.0, compilada da tag `v2.0.0`, lê um projeto sem sequência igual;
    - ela recusa com mensagem só o projeto com sequência;
    - depois de `ae_sequence::clear`, a v2.0 volta a ler o projeto, porque os ajustes novos também saem.
16. **Regressões no accept.**
    - **Medidas de novo, sem mudar nenhum limite:** o S14-A4 e a guarda do ADR 0028 (item 11), o S13-A4, o teto de quadros e o S13-A5.
    - **O S14-A4 entra só como diagnóstico.** A ressalva do ADR 0028 continua valendo, e ele não reprova a Sprint 15.
