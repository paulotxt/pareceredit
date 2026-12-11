# ADR 0018 — Encerramento da auditoria da Sprint 7 no limite de ciclos

- **Status:** aceito
- **Data:** 2026-12-11
- **Sprint:** 7

## Contexto

O protocolo (`CLAUDE.md`, "Ciclo de cada sprint") permite no máximo 3 ciclos de auditoria. Se um critério não fecha, pede um ADR com a medição real, a causa e a alternativa, e o status `CONCLUÍDA COM RESSALVAS`.

A Sprint 7 passou por três ciclos:

| Ciclo | Veredito | Motivo |
|---|---|---|
| 1 | REPROVADA | Invariante 9: a prévia e o botão de ouvir engoliam erros. Correção em 8dd6a76. |
| 2 | REPROVADA | Regressão da correção do ciclo 1: tudo que o modo Automático aceitava ficava permanente, contra a `ESPECIFICACAO.md` §5. Correção em 2cf713e. |
| 3 | REPROVADA | Só o C4: `docs/PROGRESSO.md` desatualizado. O cabeçalho de verificação ainda era o da Sprint 6, o status estava `EM ANDAMENTO` e o diário não tinha entradas da Sprint 7. |

No ciclo 3, todos os critérios técnicos estavam OK, com evidência medida:

- **S7-A1 a S7-A4, C1, C2, C3 e C5:** OK.
- **`verify` completo:** exit code 0, 11 de 11 passos.
- **`accept --sprint 7`:** exit code 0, 7 de 7 métricas.
  - S7-A3: pior arquivo a 0,010 LU do alvo.
  - S7-A1: 25 testes.
  - S7-A2: 4 testes.

O ciclo 3 também trouxe três achados não bloqueantes:

- uma sugestão alterada pelo usuário fica fixada, e o botão do modo Manual a contava como pendente sem poder tirá-la;
- a redação do item 11 do ADR 0017 sobre o modo Manual estava desatualizada;
- uma contagem de testes do relatório estava desatualizada.

## Decisão

- Os quatro pontos do ciclo 3 foram corrigidos depois dele: o `PROGRESSO.md`, o botão do modo Manual (com teste), o item 11 do ADR 0017 e a contagem do relatório.
- Não há um quarto ciclo de auditoria, porque o protocolo limita a três.
- A sprint fica `CONCLUÍDA COM RESSALVAS`. A ressalva é que a última auditoria terminou reprovada só por documentação de processo, corrigida depois e não auditada de novo.
- Nenhum critério de aceite foi afrouxado. O teste de 60 fps da Sprint 2 (S2-A7) continua com o mínimo de 58.
  - Uma rodada falhou com o teto do ambiente em 55 fps, medido numa página vazia no mesmo Edge.
  - O relatório registra o episódio, e a rodada seguinte passou com o mesmo código.

## Consequências

- **Próxima auditoria:** confere primeiro o `PROGRESSO.md`, que é o que retoma o trabalho depois de uma interrupção, e só depois o código.
- **Processo:** o `PROGRESSO.md` passa a ganhar uma entrada no diário a cada ciclo de auditoria, não só no fim da sprint.
