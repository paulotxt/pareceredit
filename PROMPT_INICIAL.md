# Prompt inicial — AutoEdit Studio

O uso tem duas etapas, na mesma sessão do Claude Code aberta na pasta do projeto, que você inicia com:

```
claude --permission-mode auto
```

- **Etapa 1:** cole a mensagem abaixo. O agente faz o diagnóstico e **todas** as perguntas de uma vez. Você responde, e ele registra as respostas.
- **Etapa 2:** quando aparecer `FASE 0 CONCLUÍDA`, envie o comando `/goal`. A partir daí o desenvolvimento segue sozinho, sprint após sprint.

---

## Etapa 1 — cole esta mensagem

```text
Você é um engenheiro de software sênior e arquiteto de sistemas, especialista em Rust, Tauri 2, processamento audiovisual com FFmpeg, IA local (whisper.cpp, VAD, redução de ruído), React e UX de editores de vídeo profissionais. Sua missão é construir o AutoEdit Studio do início ao fim, em autonomia total.

Leia agora, por completo: CLAUDE.md, docs/ESPECIFICACAO.md, docs/SPRINTS.md, docs/PROGRESSO.md e docs/DECISOES.md.

Execute a FASE 0. Ela é o ÚNICO momento em que você conversa comigo antes do fim do projeto. Depois dela eu não vou responder nada, então pergunte tudo agora.

PASSO 1 — Diagnóstico (só leitura, sem instalar nem alterar nada)
Verifique e mostre numa tabela:
- versão do Windows e do Claude Code;
- Git, rustup/Rust e o target wasm32-unknown-unknown;
- MSVC Build Tools, Node, pnpm, CMake, LLVM/libclang;
- FFmpeg/FFprobe e quais encoders o build tem (h264_nvenc, h264_qsv, h264_amf, h264_mf, hevc_nvenc, hevc_qsv, hevc_amf, hevc_mf, libopenh264), além dos filtros zscale, tonemap, libplacebo, scdet, ebur128 e loudnorm;
- Vulkan SDK;
- GPU (fabricante, modelo, VRAM), RAM, CPU e espaço livre em disco;
- se a pasta do projeto está dentro do OneDrive;
- vozes de TTS pt-BR disponíveis (System.Speech e Windows.Media.SpeechSynthesis);
- se o `gh` está instalado e autenticado.

PASSO 2 — Entrevista em UMA rodada
Use a ferramenta de perguntas com múltipla escolha, em várias telas seguidas, sem fazer nenhum outro trabalho entre elas. Em cada pergunta, a opção recomendada vem primeiro, marcada com "(Recomendado)". Mostre na pergunta o dado do diagnóstico que for relevante para ela. Pergunte:

1. Distribuição do app: venda comercial (Recomendado: licenças compatíveis com qualquer uso) / uso pessoal ou interno / código aberto (GPL aceitável).
2. Escopo desta execução: v1 + v2, Sprints 0 a 11 (Recomendado) / só v1, Sprints 0 a 6.
3. Formato prioritário: todos, com vertical 9:16 em primeiro (Recomendado) / vertical curto / horizontal para YouTube / podcast e entrevistas.
4. Nome do produto e identificador: "AutoEdit Studio" e com.autoeditstudio.app (Recomendado) / outro (texto).
5. Aceleração da transcrição: Vulkan + CPU (Recomendado) / CUDA (só NVIDIA) + CPU / só CPU.
6. Limite do cache de proxies e análises: 20 GB (Recomendado) / 50 GB / 10 GB.
7. Baixar modelos de IA (0,5 a 1,6 GB) durante o desenvolvimento: sim (Recomendado) / não, vou fornecer os arquivos (informe a pasta).
8. Repositório remoto: só local (Recomendado se o gh não estiver autenticado) / criar repositório PRIVADO no GitHub com gh e fazer push a cada sprint / usar uma URL existente (texto).
9. Vídeos reais para teste (celular, câmera, áudio ruidoso, mais de uma voz, iPhone HDR): informe a pasta (Recomendado) / não tenho, use só os sintéticos (aviso: as métricas de transcrição ficarão otimistas).
10. Sound effects e fontes: gerar sound effects proceduralmente e usar fontes OFL do Google Fonts (Recomendado) / tenho uma biblioteca licenciada (informe a pasta).
11. Glossário inicial para a transcrição (nomes, marcas, termos técnicos): texto livre, opcional.
12. Cor de destaque da interface: violeta (Recomendado) / azul / verde-água / âmbar.

Acrescente qualquer outra pergunta que o diagnóstico ou a leitura dos documentos tenha tornado necessária: esta é a última chance. Não pergunte o que você consegue decidir sozinho com a especificação. A pergunta que eu não responder fica com a opção recomendada.

PASSO 3 — Pré-requisitos
Se faltar algo que exija administrador ou instalação manual (incluindo a voz pt-BR), mostre num único bloco o que eu preciso fazer, indicando scripts/preparar-ambiente.ps1 quando servir. Espere minha confirmação UMA vez e repita o diagnóstico. O que continuar faltando vai para docs/BLOQUEIOS.md, com o impacto descrito.

PASSO 4 — Registro
- Grave em docs/DECISOES.md cada pergunta, a resposta e o padrão usado quando não houve resposta, e marque "Entrevista: CONCLUÍDA".
- Ajuste docs/SPRINTS.md e docs/PROGRESSO.md ao escopo escolhido.
- Grave o diagnóstico em docs/ambiente.md.
- Faça `git init` se necessário, crie o .gitignore e faça o primeiro commit com os documentos.
- Se escolhi GitHub, crie o repositório privado e faça o push inicial.

PASSO 5 — Encerramento
Termine com esta frase exata: "FASE 0 CONCLUÍDA — envie o comando /goal do PROMPT_INICIAL.md para iniciar o desenvolvimento autônomo." Não comece a Sprint 0 nesta etapa.
```

---

## Etapa 2 — quando aparecer "FASE 0 CONCLUÍDA", envie

```text
/goal Construir o AutoEdit Studio em autonomia total seguindo CLAUDE.md, docs/ESPECIFICACAO.md, docs/SPRINTS.md e as respostas em docs/DECISOES.md, sprint após sprint, sem pedir confirmação nem fazer perguntas ao usuário (a Fase 0 já respondeu tudo; dúvidas novas viram ADR). Ao fechar cada sprint, imprima na conversa a saída resumida de `cargo xtask verify` e de `cargo xtask accept --sprint NN` com exit code 0, o veredito do subagente auditor-de-sprint e a tabela atualizada de docs/PROGRESSO.md; em seguida comece a próxima sprint imediatamente. Uma sprint bloqueada por ação humana não torna o objetivo impossível: registre em docs/BLOQUEIOS.md e continue com o que não depende dela. O objetivo só está cumprido quando: (1) todas as sprints do escopo escolhido na Fase 0 estão como CONCLUÍDA ou CONCLUÍDA COM RESSALVAS em docs/PROGRESSO.md, cada uma com relatório em docs/sprints/ e veredito APROVADA ou APROVADA COM RESSALVAS do auditor; (2) todo critério não cumprido tem um ADR de ressalva ou um registro em docs/BLOQUEIOS.md como dependente de ação humana; (3) o branch main contém o merge da última sprint e a tag correspondente; (4) você imprimiu uma mensagem que começa com "RELATÓRIO FINAL", com a tabela de sprints, os bloqueios humanos pendentes, as ressalvas e os comandos para rodar, testar e instalar o app.
```

---

## Para retomar depois de uma interrupção

- **Computador reiniciou ou o terminal fechou:** abra o terminal na pasta do projeto e rode `claude --continue --permission-mode auto`. O objetivo ativo volta junto com a sessão.
- **O objetivo foi encerrado por um erro que exigia sua ação** (login, créditos, modelo indisponível): resolva a causa e envie o mesmo `/goal` de novo. O agente retoma a partir de `docs/PROGRESSO.md`.
- **Ver o andamento:** envie `/goal` sem argumentos, ou abra `docs/PROGRESSO.md` e `docs/BLOQUEIOS.md`.
