# ADR 0024 — Decisões da Sprint 12 (timeline de edição no tempo editado)

- **Status:** aceito
- **Data:** 2026-12-16
- **Sprint:** 12

## Contexto

Depois da v2.0.0, o usuário testou o app à mão e pediu uma timeline "mais próxima de uma timeline de edição, bem mais dinâmica e mais fácil de usar". Entre três opções, escolheu vários vídeos em sequência. O plano aprovado divide o trabalho em duas sprints (`DECISOES.md`, item 15):

- **Sprint 12:** a timeline de um vídeo passa a trabalhar no tempo editado, como num editor;
- **Sprint 13:** a sequência de vários vídeos (ADR próprio).

Até aqui, a timeline (`apps/desktop/src/features/timeline/Timeline.tsx`) desenha um vídeo no **tempo da fonte**:

- os cortes aceitos aparecem como faixas vermelhas sobre o vídeo bruto;
- música, sobreposições, ducking e legendas, que vivem no tempo editado, são convertidos para a fonte para serem desenhados;
- a roda aproxima e Shift + roda rola.

Os critérios são S12-A1, S12-A2 e S12-A3 (`docs/SPRINTS.md`). Este ADR fixa as decisões e as regras de medição antes de qualquer medição.

## Decisão

### Modelo

1. **Dois modos de tempo.** A timeline ganha o modo **Editado**, o padrão, e mantém o modo **Fonte**, igual ao das Sprints 2 a 11, com todas as interações de antes. Um botão alterna os dois. A escolha vale para a sessão do app. Ao alternar, uma vista que mostrava o vídeo inteiro continua mostrando o vídeo inteiro; uma vista aproximada mantém o zoom e o ponto do meio na mídia. Uma edição, ou o desfazer dela, que muda o comprimento do vídeo editado também mantém inteira uma vista inteira (acréscimo do 1º ciclo de auditoria: sem isso, depois de um desfazer a vista ficava aproximada e, ao seguir o playhead, rolava para outro clipe, a causa da falha isolada do teste do menu).
2. **Nada muda no núcleo.** O projeto, as operações, o player e a exportação não mudam. O player continua no tempo da fonte, pulando os cortes. A timeline converte nos dois sentidos pelo mapa de tempo dos cortes aceitos (`features/tracks/timemap.ts`, o mesmo do `TimeMap` do Rust).
3. **Clipe.** No modo Editado, um clipe é um trecho mantido entre dois cortes aceitos, ou entre um corte e a ponta do vídeo. Os clipes são desenhados encostados, com uma emenda visível no lugar de cada corte.
4. **Divisões.** Uma divisão (Ctrl+B ou S no playhead) parte um clipe em dois sem tirar nada do vídeo.
   - Nesta sprint, as divisões ficam só na memória da timeline, por vídeo, e somem ao fechar o projeto.
   - Elas não mudam a exportação: dois clipes encostados de um mesmo trecho dão o mesmo vídeo que um clipe só.
   - Na Sprint 13 elas passam a ser gravadas como clipes de sequência (ADR da Sprint 13).
   - Uma divisão a menos de 40 ms de uma emenda ou de outra divisão é recusada sem efeito.
   - Desfazer (acréscimo do 1º ciclo de auditoria): as divisões e as junções têm um histórico próprio, em `features/timeline/splits.ts`, porque não passam pela pilha de desfazer do projeto. Ctrl+Z, Ctrl+Shift+Z, os botões da barra e a paleta pegam primeiro esse histórico, enquanto o projeto continua na revisão em que a divisão foi feita, isto é, enquanto ela é a última coisa feita. Depois de qualquer mudança no projeto (edição, desfazer ou refazer), Ctrl+Z vai para o projeto e as divisões anteriores ficam onde estão; "Juntar com o clipe seguinte" tira uma delas. Assim um desfazer nunca pula uma edição feita depois. Outro projeto começa sem divisões.
5. **Sugestões e recusas.** Um corte sugerido e ainda não aceito não tira nada do vídeo. No modo Editado, ele aparece em âmbar dentro do clipe, onde está. Um corte rejeitado não aparece no modo Editado.
6. **Mapa rápido.** A conversão usa a lista de trechos mantidos com o início editado acumulado, com busca binária: O(log n) por ponto. A miniatura e a waveform de cada coluna são lidas varrendo as colunas em ordem, com um ponteiro que só avança: O(colunas + trechos) por quadro. As funções lineares de `timemap.ts` continuam como referência dos testes.

### Edição no modo Editado

7. **Escolher.** Um clique no corpo de um clipe escolhe o clipe e leva o playhead até o ponto clicado.
8. **Aparar.** Arrastar a borda de um clipe ajusta o corte vizinho, com prévia ao vivo: os clipes seguintes andam junto (ripple).
   - Arrastar o fim de um clipe muda o início do corte depois dele; arrastar o começo muda o fim do corte antes dele.
   - Quando vários cortes formam o mesmo trecho removido, muda o de início menor (fim do clipe) ou o de fim maior (começo do clipe).
   - Um corte nunca fica menor que 40 ms (`MIN_REGION_MS`), e um clipe nunca fica menor que 40 ms.
   - Na ponta do vídeo, aparar cria um corte, como o "aparar a mídia" de antes.
   - O comando é o de ajustar a borda do corte (`adjust_operation`) ou o de cortar um trecho (`cut_range`), os mesmos de antes, desfazíveis.
   - Limite conhecido: quando dois cortes aceitos se sobrepõem (por exemplo 10–15 s e 11–12 s), aparar ajusta só um deles; o desenho ao vivo funde os cortes como a exportação funde, e o resultado pode não acompanhar o ponteiro até o outro corte. O caso não entra no S12-A2.
9. **Apagar com ripple.** Delete apaga o clipe escolhido: o trecho dele na fonte vira um corte (`cut_range`), e o resto encosta.
10. **Marcar um trecho.** Shift + arrastar marca um trecho no tempo editado. Delete corta o trecho da fonte que vai do início ao fim marcado. Os cortes que já estão dentro dele se fundem com o novo.

### Navegação

11. **Roda.** A roda e Shift + roda rolam a timeline. Ctrl + roda, e a pinça do touchpad (que o Chromium entrega como Ctrl + roda), aproximam em torno do ponteiro. As teclas + e − e os botões continuam. É a convenção do CapCut, que o usuário usa. Os testes de 60 fps passam a aproximar com Ctrl + roda; a medição não muda.
12. **Percorrer.** Arrastar no ruler, ou na cabeça do playhead, leva o playhead junto com o ponteiro, com no máximo um pedido de posição por quadro de animação.
13. **Ímã.** Ao mover ou aparar, a borda arrastada gruda no ponto mais próximo a até 8 px.
    - Os pontos são as bordas dos clipes, o playhead, as bordas das peças de todas as faixas e as batidas da música. A peça arrastada não é ímã de si mesma, e uma música não gruda nas próprias batidas.
    - N liga e desliga o ímã, e um botão mostra o estado. Alt solta o ímã enquanto é apertado, como já fazia com as batidas.
    - O ponto em que a borda grudou aparece como uma linha.
14. **Seguir o playhead.** Continua como antes: a timeline acompanha o playhead quando ele anda, e nunca quando é a pessoa que rola.

### Interface

15. **Cabeçalho das faixas.** Uma coluna à esquerda do canvas, em HTML (o texto passa pelo i18n e o canvas não muda de coordenadas), dá o nome de cada faixa: Vídeo, Sobreposição N, Música, Efeitos, Legendas. A coluna dos botões tem largura fixa, para o rótulo do modo não mudar a largura do canvas.
16. **Menu do botão direito.** O menu mostra só o que vale no ponto clicado:
    - dividir no playhead;
    - apagar o clipe;
    - juntar com o clipe seguinte, quando uma divisão separa os dois;
    - cortar o trecho marcado;
    - excluir a peça escolhida;
    - alternar entre Editado e Fonte.
    É um componente próprio, sem dependência nova, fechado por Esc ou por um clique fora.
17. **Atalhos novos:** Ctrl+B e S (dividir), N (ímã). Entram no guia `docs/usuario/atalhos.md`, no diálogo de atalhos e nos testes de UX da Sprint 11.

### Medição (fixada antes de medir)

18. **S12-A1 (teste).** Num gerador de números com semente fixa (sem dependência nova), 500 conjuntos aleatórios de 0 a 200 cortes, sobrepostos ou não, sobre vídeos de 1 s a 3 h.
    - A conversão rápida dá o mesmo resultado que `toOutput` e `toSource` (as funções de referência, já iguais ao Rust) em 200 pontos sorteados por conjunto, e em todas as bordas de corte.
    - A ida e volta é exata em toda borda de clipe: o início de cada clipe no tempo editado volta ao primeiro instante mantido na fonte.
    - Controle: uma conversão com um erro de 1 ms num único trecho precisa ser apontada pelo mesmo teste. No 1º ciclo de auditoria o controle ficou mais estrito: o erro fica só no trecho mantido que segue um corte do meio, e o teste precisa apontá-lo em todos os conjuntos elegíveis (pelo menos 25), não em um só.
19. **S12-A2 (e2e, IPC simulado).** Num vídeo de 60 s com dois cortes aceitos:
    - dividir no playhead e apagar o clipe da direita manda um `cut_range` com o trecho certo na fonte;
    - aparar o fim e o começo de um clipe manda `adjust_operation` com as bordas novas do corte certo;
    - Delete num clipe escolhido manda o `cut_range` do clipe;
    - Ctrl+Z depois de cada um manda o desfazer.
    Cada caso confere os argumentos enviados ao backend simulado e o desenho de depois.
    Acréscimo do 1º ciclo de auditoria, que achou o desenho conferido só no primeiro caso e a divisão sem desfazer: o desenho (a cor das emendas no lugar novo e a ausência delas no lugar velho) é conferido depois de cada edição e de cada desfazer; um quinto caso desfaz e refaz uma divisão e uma junção sem mandar nada ao backend, e confere que um corte feito depois da divisão é desfeito antes dela. O número de clipes entra no rótulo acessível da timeline no modo Editado, o que torna a divisão visível ao leitor de tela e ao teste.
20. **S12-A3 [M].** A mesma regra do S2-A7 (ADR 0012, item 23), no modo Editado:
    - 2 h, 3000 cortes aceitos, janela de 1920 × 1080 com escala de 150 %;
    - 5 s aproximando e rolando a cada quadro;
    - passa com ≥ 58 quadros por segundo e no máximo 5 % dos quadros acima de 25 ms.
    O teto da máquina segue o ADR 0023, item 7: se a página vazia ficar abaixo de 58 fps na mesma rodada, é bloqueio de ambiente (registrado em `BLOQUEIOS.md`), nunca um limite mais frouxo. O S2-A7 e o S8-A3 continuam medidos como antes, no modo Fonte.
21. **Métricas auxiliares do `accept --sprint 12`:** contagem dos testes do mapa rápido e das peças novas da timeline, o e2e do S12-A2 e o INV-dados.

## Consequências

- O modo padrão muda: um usuário da v2.0 abre a timeline no modo Editado. O modo Fonte continua a um clique, com tudo o que fazia.
- As divisões não sobrevivem ao fechamento do projeto até a Sprint 13. A interface diz isso na dica do atalho.
- Os testes e2e que clicam em posições da timeline passam a escolher o modo Fonte antes, ou a calcular as posições no modo Editado.
- O canvas fica cerca de 130 px mais estreito por causa da coluna de nomes. Três testes antigos de faixas tinham alvos a frações de pixel de outro ponto do ímã ou do limite de 100 ms de uma peça; eles passam a usar alvos com folga ou Alt (sem ímã), sem mudar o que verificam.
