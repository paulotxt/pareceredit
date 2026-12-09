# AutoEdit Studio — kit para desenvolvimento autônomo com o Claude Code

Este kit faz o Claude Code construir o AutoEdit Studio sozinho. Ele faz todas as perguntas uma única vez, no começo, e depois passa de sprint em sprint sem pedir autorização.

## O que tem aqui

| Arquivo | Para que serve |
|---|---|
| `PROMPT_INICIAL.md` | **O prompt.** Etapa 1 (diagnóstico e entrevista única) e Etapa 2 (comando `/goal` que mantém o agente trabalhando). |
| `CLAUDE.md` | Regras permanentes. O Claude Code relê esse arquivo em toda sessão, então elas sobrevivem à compactação de contexto. |
| `docs/ESPECIFICACAO.md` | Especificação técnica v2: o briefing original, a revisão e as melhorias, consolidados. |
| `docs/SPRINTS.md` | 12 sprints com critérios de aceite medíveis. |
| `docs/PROGRESSO.md`, `DECISOES.md`, `BLOQUEIOS.md` | Memória do projeto: estado atual, suas respostas e o que depende de você. |
| `.claude/settings.json` | Bloqueios fixos (force push, reset --hard etc.) que valem mesmo no modo automático. |
| `.claude/agents/auditor-de-sprint.md` | Subagente que confere cada sprint com evidência, para que o agente não aprove o próprio trabalho. |
| `scripts/preparar-ambiente.ps1` | Instala as ferramentas no Windows (rode uma vez, como administrador). |
| `config-usuario/autoMode-opcional.json` | Opcional: informa ao modo automático quais fontes de download são confiáveis. |

## Passo a passo

1. **Crie a pasta do projeto fora do OneDrive**, por exemplo `C:\dev\autoedit-studio`, e copie para ela todo o conteúdo deste kit.
2. **Prepare o Windows.** Abra o PowerShell como administrador e rode:
   ```powershell
   cd C:\dev\autoedit-studio
   Set-ExecutionPolicy -Scope Process -ExecutionPolicy RemoteSigned
   .\scripts\preparar-ambiente.ps1
   ```
   Depois faça o que o script pedir no final: instalar a voz pt-BR, rodar `gh auth login` se quiser GitHub e desativar a suspensão do computador.
3. **Atualize o Claude Code** (`claude update`).
4. **(Opcional) Configure as fontes confiáveis do modo automático.** Junte o conteúdo de `config-usuario/autoMode-opcional.json` ao arquivo `%USERPROFILE%\.claude\settings.json` (crie o arquivo se ele não existir). O modo automático só lê essa configuração no arquivo do usuário, não no do projeto. Sem esse passo, alguns downloads de modelos ou do FFmpeg podem ser bloqueados e ir para `docs/BLOQUEIOS.md`.
5. **Abra um terminal novo na pasta do projeto** e inicie:
   ```
   claude --permission-mode auto
   ```
6. **Cole a Etapa 1** de `PROMPT_INICIAL.md`. Responda às perguntas (a opção recomendada vem primeiro). Se o diagnóstico apontar algo faltando, instale e confirme.
7. **Quando aparecer `FASE 0 CONCLUÍDA`, envie o `/goal`** da Etapa 2. A partir daí não precisa fazer mais nada.

## Como a autonomia funciona

- **Modo automático (`--permission-mode auto`):** um classificador revisa cada ação no seu lugar, então não aparecem pedidos de permissão. Ações arriscadas continuam bloqueadas, e quando isso acontece o agente registra em `docs/BLOQUEIOS.md` e segue com outra coisa.
- **`/goal`:** depois de cada turno, um modelo separado confere se o objetivo (todas as sprints concluídas e auditadas) já foi atingido. Se não foi, o agente continua sozinho.
- **`CLAUDE.md` + `docs/PROGRESSO.md`:** é assim que o agente sabe onde parou depois de uma compactação de contexto, de um reinício ou de um limite de uso.
- **Auditor:** cada sprint só é fechada depois que um subagente independente reexecuta os testes e as métricas.

## Acompanhar e retomar

- **Ver o andamento:** abra `docs/PROGRESSO.md`, ou envie `/goal` sem argumentos na sessão.
- **Ver o que depende de você:** `docs/BLOQUEIOS.md`. Resolva e envie uma mensagem curta na sessão ("resolvi os bloqueios B3 e B4") para o agente retomar.
- **O terminal fechou ou o computador reiniciou:** abra o terminal na pasta e rode `claude --continue --permission-mode auto`.
- **O objetivo foi encerrado por um erro que exigia sua ação** (login, créditos): resolva e envie o mesmo `/goal` de novo.
- **Limite de uso do plano:** o objetivo pausa e retoma quando o limite renova.

## O que ainda vai depender de você

- Instalar as ferramentas (passo 2): pedem administrador.
- Assinatura de código do instalador: exige comprar um certificado. Sem ela, o Windows mostra um aviso do SmartScreen ao instalar.
- Testar com vídeos reais e dar o veredito de qualidade. As métricas automáticas não substituem assistir ao resultado.
- Qualquer item que aparecer em `docs/BLOQUEIOS.md`.

## Sobre "pular todas as permissões"

Existe o modo `--dangerously-skip-permissions` (`bypassPermissions`), mas ele remove todas as proteções e a documentação recomenda usá-lo só em ambiente isolado (máquina virtual ou container sem acesso à internet). Não use no seu computador principal. O modo automático já elimina os pedidos de permissão do dia a dia mantendo as proteções.

## Expectativas

É um projeto grande: conte com vários dias de execução contínua e um consumo alto do seu plano. Também é normal que algumas sprints fechem "com ressalvas" (metas de desempenho ajustadas ao seu hardware, registradas em ADR). O agente nunca afrouxa um critério em silêncio.
