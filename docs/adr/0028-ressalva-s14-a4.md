# ADR 0028 — Ressalva do S14-A4 (voz e música da prévia da sequência a até 1 quadro)

- **Status:** proposto, depende do 3º ciclo da auditoria da Sprint 14
- **Data:** 2026-12-19
- **Sprint:** 14

## Contexto

O S14-A4 pede a voz tratada e a música da sequência a até 1 quadro (1/30 s) da imagem, em pelo menos 95 % das amostras de cada clipe, a partir do 3º quadro (ADR 0027, item 13). Cada clipe tem de 8 a 18 amostras, então a regra quer dizer **nenhuma amostra fora em nenhum clipe**. Ele reprovou nos três ciclos da auditoria. O `CLAUDE.md` manda, nesse caso, um ADR com a medição real, a causa, a alternativa adotada e o novo critério proposto.

## Medição real

Contagem do xtask (`sound_shares`), 51 clipes, 546 amostras de música e 663 de voz por rodada. As cópias das sondas e os logs estão em `logs/`.

| Rodadas | Música a até 1 quadro | Clipes abaixo de 95 % | Voz a até 1 quadro |
|---|---|---|---|
| Elemento `<audio>`, 7 rodadas do 1º ciclo | 494 a 536 | 6 a 16 | 657 a 663 |
| Web Audio, f1 a f5 do 2º ciclo | 523 / 526 / 528 (mín / mediana / máx) | 17 / 20 / 20 | 659 / 662 / 663 |
| Web Audio, c3f1 a c3f5 do 3º ciclo | 526 / 527 / 528 | 17 / 18 / 18 | 656 / 661 / 663 |
| Registro do 3º ciclo (`logs/accept-s14-c3.log`, sobre dfa3c1f) | 529 | 17 | 663 |
| Só 30 fps, b30-1 e b30-2 | 512 e 509 | 34 e 34 | 663 e 661 |

## Causa

1. **O quadro do pulo de um corte, a maior parte.** De 16 a 34 amostras de música por rodada. Nos 51 quadros de pulo medidos (`logs/s14-a4-d1.json`):
   - o `expectedDisplayTime` do quadro é igual ao seu `presentationTime`;
   - o `presentedFrames` sobe de 1 em 1, então nenhum quadro foi perdido.
   
   O instante na tela fica entre o callback e 1 refresh depois (16,7 ms). Na ponta cedo, que é a regra de hoje, a música fica de −33,3 a −37,6 ms. Na ponta tardia, todas as amostras ficam dentro de 1 quadro, em todas as rodadas (métrica `S14-A4-pulo`). A medida não decide de que lado do limite o quadro está.
2. **A voz lida com o callback atrasado.** Em todas as rodadas, toda falta da voz cai num quadro cujo callback rodou a menos de 8 ms do quadro aparecer, em vez de 1 refresh antes. Isso acontece em 22 % das amostras. A posição é lida 16,7 ms mais tarde no mesmo quadro. Os clipes que já ficam de +20 a +27 ms nos quadros normais (o 22, o 49 e o 4, de 25 fps) passam de 33 ms nesses quadros.
3. **A imagem segurada, uma falta real.** É rara: de 0 a 3 amostras de música por rodada. Depois de um intervalo de 56,8 a 100 ms entre dois quadros, a música, que é contínua, fica de +33 a +43 ms por uns 3 quadros, até ser posta de volta. A saída do contexto tem `baseLatency` de 10 ms e `outputLatency` de 40 ms.
4. **O que não é causa, medido:**
   - a partida da música (0 amostras paradas desde o Web Audio);
   - o acúmulo depois das emendas (de −18 a +14 ms no quadro seguinte a um pulo);
   - a cadência de 25 fps num monitor de 60 Hz (a sequência só de 30 fps reprova mais clipes).

## Alternativa adotada

- A música da sequência toca por `AudioBufferSourceNode`, agendada no relógio do `AudioContext` (84904b8). Isso resolveu a partida e o acúmulo.
- A medida grava `presentationTime`, `presentedFrames`, o callback e a latência da saída (defbd40). O quadro do pulo é relatado nas duas pontas.
- O player de um vídeo não muda.

## Novo critério proposto

Para o S14-A4, e só depois do veredito do 3º ciclo:

1. **O quadro do pulo de um corte** conta como falta só se a música ficar fora de 1 quadro nas duas pontas do instante possível na tela. Ele é relatado à parte (métrica `S14-A4-pulo`).
2. **Pelo menos 99 % de todas as amostras**, voz e música juntas, ficam a até 1 quadro da imagem.
3. **Por clipe**, as faltas são relatadas (clipe, taxa, quanto e por quê), mas não reprovam.

O controle de sempre continua: com o esperado deslocado de 100 ms, a conta precisa reprovar.

**Medido com esse critério, sobre os dados salvos:** as 14 rodadas com Web Audio ficam entre 99,17 % e 100 % (f1 a f5, registro do 2º ciclo, b30-1 e b30-2, c3f1 a c3f5 e o registro do 3º ciclo). O pior clipe tem 5 faltas (b30-2, clipe 47: imagem segurada e voz no callback atrasado).

**O que fica de fora e por quê:**
- A regra por clipe com zero faltas cai porque, com 8 a 18 amostras, uma única leitura no callback atrasado reprova o clipe. Esse tremor é da leitura, não do som.
- Uma medida acústica (o som que sai de fato da placa) fica **não medida**. A métrica confere o agendamento contra o relógio de saída como o navegador o informa.

## Consequências

- O S14-A4 continua reprovado no `accept --sprint 14`, pela regra do ADR 0027. Este ADR não muda o código da medição.
- Se a auditoria aceitar a ressalva, a Sprint 14 fecha como CONCLUÍDA COM RESSALVAS, com este critério valendo para as regressões das próximas sprints.
- Pendências que este ADR deixa:
  - tratar a imagem segurada (pôr a música de volta no primeiro quadro fora, e não no segundo);
  - estudar se a voz do clipe 22 deve mirar mais cedo nos clipes de 25 fps.
