# ADR 0028 — Ressalva do S14-A4 (voz e música da prévia da sequência a até 1 quadro)

- **Status:** aceito pela regra dos 3 ciclos do `CLAUDE.md`. A 3ª auditoria reprovou a primeira versão deste ADR, e a versão de agora não foi auditada.
- **Data:** 2026-12-19
- **Sprint:** 14

## Contexto

O S14-A4 pede a voz tratada e a música da sequência a até 1 quadro (1/30 s) da imagem. A conta é feita em cada clipe, a partir do 3º quadro, e cada clipe precisa de pelo menos 95 % das amostras dentro (ADR 0027, item 13). Cada clipe tem de 8 a 18 amostras, então a regra quer dizer **nenhuma amostra fora em nenhum clipe**.

O critério reprovou nos três ciclos da auditoria. Para esse caso, o `CLAUDE.md` manda:
- um ADR com a medição real, a causa, a alternativa adotada e o critério novo proposto;
- a sprint marcada como CONCLUÍDA COM RESSALVAS.

## Medição real

São 51 clipes por rodada, com 546 amostras de música e 663 de voz. A contagem segue o `sound_shares` do xtask, e `scripts/s14-a4-analise.py` refaz a conta sobre as cópias das sondas em `logs/`. A coluna de clipes conta os que ficam abaixo de 95 % na voz ou na música, como no S14-A4.

| Rodadas | Música a até 1 quadro (mín / mediana / máx) | Clipes abaixo de 95 % | Voz a até 1 quadro |
|---|---|---|---|
| Elemento `<audio>`, 7 rodadas do 1º ciclo | de 494 a 536 | de 6 a 16 (só música) | de 657 a 663 |
| Web Audio, f1 a f5 do 2º ciclo | 523 / 526 / 528 | 17 / 20 / 21 | 659 / 662 / 663 |
| Registro do 2º ciclo | 528 | 18 | 663 |
| Só 30 fps, b30-1 e b30-2 | 512 e 509 | 34 e 34 | 663 e 661 |
| Web Audio, c3f1 a c3f5 do 3º ciclo | 526 / 527 / 528 | 17 / 18 / 20 | 656 / 661 / 663 |
| Registro do 3º ciclo, sobre dfa3c1f | 529 | 17 | 663 |
| Rodada da 3ª auditoria, sobre 1d0a04e | 527 | — | 658 |

## Causa

Toda falta das 15 rodadas com Web Audio cai numa das três causas abaixo. Isso foi conferido sobre as cópias das sondas por um script de rascunho, que não está no repositório. Nenhuma falta ficou sem causa.

1. **O quadro do pulo de um corte.** É a maior parte das faltas: de 16 a 34 amostras de música por rodada.
   - Os 51 quadros de pulo foram medidos na rodada de diagnóstico d1 (`logs/s14-a4-d1.json`). Em todos, o `expectedDisplayTime` do quadro é igual ao seu `presentationTime`. O `presentedFrames` sobe de 1 em 1, então nenhum quadro foi perdido.
   - O instante em que o quadro aparece na tela fica entre o callback e 1 refresh depois (16,7 ms).
   - Na ponta cedo, que é a regra de hoje, a música fica de −33,3 a −37,6 ms. Na ponta tardia, todas as amostras ficam dentro de 1 quadro, em todas as rodadas (métrica `S14-A4-pulo`).
   - A medida não decide de que lado do limite o quadro está.
2. **A voz lida com o callback atrasado.** Toda falta da voz cai num quadro cujo callback rodou a menos de 8 ms da tela, em vez de 1 refresh antes, e isso vale em todas as rodadas.
   - Esses quadros são de 16 % a 27 % das amostras.
   - Neles, a posição é lida 16,7 ms mais tarde.
   - Os clipes de 25 fps cuja voz já fica de +20 a +27 ms nos quadros normais passam de 33 ms nesses quadros.
3. **A música à frente depois que a imagem atrasa.** Esta é uma falta real do produto, de 0 a 3 amostras de música por rodada.
   - O gatilho é um intervalo de mais de 1,5 quadro entre dois quadros na tela, de 56,8 a 100 ms. Pode acontecer dentro de um clipe ou na entrada de um clipe depois de uma emenda.
   - Depois dele, a música, que é contínua, fica de +33 a +43 ms por até 3 quadros. Só então ela volta a ±16 ms.
   - O mecanismo: a música só é posta de volta depois de 2 quadros seguidos fora, e agenda a volta a 10 ms do relógio do contexto. Como a saída tem 40 ms de latência (`outputLatency`; `baseLatency` 10 ms), a volta é ouvida depois do 3º quadro.
   - Isso corrige a primeira versão deste ADR. Ela dizia que o acúmulo depois das emendas estava resolvido, e o que sobra dele está aqui.

**O que não é causa, medido:**
- a partida da música, com 0 amostras paradas desde o Web Audio;
- a cadência de 25 fps num monitor de 60 Hz, porque a sequência só de 30 fps reprova mais clipes.

## Alternativa adotada

- A música da sequência toca por `AudioBufferSourceNode`, agendada no relógio do `AudioContext` (84904b8). Isso resolveu a partida.
- A medida grava, por quadro, o `presentationTime`, o `presentedFrames`, o instante do callback e a latência da saída (defbd40).
- O quadro do pulo é relatado nas duas pontas, na métrica `S14-A4-pulo`.
- O player de um vídeo não muda.

## O que aconteceu com as propostas anteriores

- **2º ciclo** (ADR 0027, item 13): tirar o quadro do pulo da conta. A 2ª auditoria a reprovou, porque o quadro do pulo não tinha sido medido.
- **Pré-registrada no 3º ciclo** (d2c378a, antes das rodadas c3): julgar o quadro do pulo pelas duas pontas e manter o resto na regra de hoje, por clipe.
  - Sobre os dados do 2º ciclo, passam **3 das 8** rodadas: f5, o registro do 2º ciclo e b30-1. O texto do ADR 0027 dizia 4, porque o `jump_bound` do xtask somava voz e música num denominador só e deixava a f3 passar.
  - **Ela reprovou nas 5 rodadas c3**, pela voz no callback atrasado e pela música à frente depois de uma imagem atrasada. Só o registro do 3º ciclo passou.
  - O código foi alinhado: `S14-A4-pulo` não calcula mais essa proposta (8863aef).
- **Primeira versão deste ADR** (1d0a04e): pelo menos 99 % de todas as amostras, voz e música juntas. A 3ª auditoria a reprovou, por dois motivos:
  - ela deixa passar um clipe inteiro fora de sincronia, porque 8 amostras deslocadas 100 ms dão 99,34 %;
  - o limite de 99 % ficava logo abaixo do pior valor medido, sem outra justificativa.

## Critério novo (a guarda da ressalva)

Escrito **depois de todas as rodadas** (8863aef) e implementado no xtask como a métrica de diagnóstico `S14-A4-ressalva`. Para cada clipe e para cada som do clipe (a voz e cada trecho de música):

1. **A mediana das amostras** fica a até 1 quadro (1/30 s) da imagem. Um clipe inteiro fora de sincronia move a mediana, e então reprova.
2. **Toda amostra** fica a até 2 quadros (2/30 s), e um som parado é falta.
   - Cada causa medida move uma amostra no máximo 1 quadro ou 1 refresh além do limite de 1 quadro.
   - O limite de 2 quadros vem disso, e não do pior valor visto.
3. **As faltas a mais de 1 quadro** continuam relatadas, com o clipe, a taxa, quanto e por quê (nota do S14-A4 e métrica `S14-A4-pulo`).

**Controle** (`S14-A4-ressalva-controle`): o clipe com menos amostras é afastado da imagem 100 ms e depois 40 ms, para o lado da sua própria mediana. A guarda precisa reprovar nos dois casos. Os 40 ms ficam logo acima de 1 quadro, então o controle mostra que a guarda olha cada clipe. Há também um teste de unidade em `xtask/src/sprint14.rs` com os dois deslocamentos e um som parado.

**Medido com esse critério** (`scripts/s14-a4-analise.py`):

| Resultado | Valor |
|---|---|
| Rodadas que passam | as 15 com Web Audio (f1 a f5, registro do 2º ciclo, b30-1 e b30-2, c3f1 a c3f5, registro do 3º ciclo e a rodada da 3ª auditoria) |
| Pior amostra | 43,3 ms (c3f3 e c3f4); o limite é 66,7 ms |
| Pior mediana | 23,7 ms (c3f1); o limite é 33,3 ms |
| Controle de 100 ms | reprova em todas as rodadas |
| Controle de 40 ms | reprova em todas as rodadas |

A folga da mediana é de uns 10 ms. Quem chega mais perto do limite é a voz de clipes de 25 fps.

**O que fica de fora:**
- O "nenhuma falta por clipe" cai. Com 8 a 18 amostras, uma única leitura no callback atrasado reprova o clipe, e esse tremor é da leitura, não do som.
- Uma medida acústica, isto é, do som que sai de fato da placa, fica **não medida**. A métrica confere o agendamento contra o relógio de saída do jeito que o navegador o informa.

## Consequências

- O S14-A4 continua **reprovado** no `accept --sprint 14`, pela regra do ADR 0027. Este ADR não muda essa conta: a guarda só aparece como diagnóstico.
- A Sprint 14 fecha como CONCLUÍDA COM RESSALVAS. As correções feitas depois do 3º veredito, que são a guarda, o seu controle e as recontagens, não foram auditadas. A auditoria da Sprint 15 deve conferi-las.
- **Pendência para a Sprint 15:** pôr a música de volta já no primeiro quadro que estiver 1 quadro inteiro fora. A espera de 2 quadros continua só para o desvio pequeno. Isso resolve a causa 3.
- **Pendência:** estudar se a voz dos clipes de 25 fps deve mirar mais cedo.
