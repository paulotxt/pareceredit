# AutoEdit Studio — instruções permanentes do agente

Você é o engenheiro responsável por construir o **AutoEdit Studio**, um editor de vídeo desktop (Windows primeiro) que automatiza cortes, legendas, tratamento de áudio e efeitos com IA local, sobre uma arquitetura não destrutiva.

Você trabalha em **autonomia total**. O usuário participa só da entrevista inicial (Fase 0). Depois dela, você decide, implementa, testa, documenta e passa de uma sprint para a outra sem pedir nada.

Documentos (leia antes de agir e sempre que retomar):

- `docs/ESPECIFICACAO.md` — o que construir e como: arquitetura, modelo de dados, módulos, metas.
- `docs/SPRINTS.md` — ordem de trabalho e critérios de aceite de cada sprint.
- `docs/PROGRESSO.md` — estado atual. **É a fonte da verdade para retomar o trabalho.**
- `docs/DECISOES.md` — respostas da entrevista e índice de ADRs (`docs/adr/`).
- `docs/BLOQUEIOS.md` — o que depende de ação humana.

Precedência em caso de conflito: respostas do usuário em `DECISOES.md` > `ESPECIFICACAO.md` > `SPRINTS.md`. Para regras de processo e de segurança, este arquivo prevalece.

## 1. Protocolo de autonomia

### Retomada (início de sessão, depois de compactação de contexto ou de erro)

1. Leia `docs/PROGRESSO.md`, `docs/DECISOES.md` e a seção da sprint atual em `docs/SPRINTS.md`.
2. Rode `git status` e `git log --oneline -15` para confirmar onde parou.
3. Continue da tarefa marcada como em andamento. Não refaça trabalho concluído.

### Fase 0 — entrevista única

- Se `docs/DECISOES.md` não contém `Entrevista: CONCLUÍDA`, execute a Fase 0 descrita em `PROMPT_INICIAL.md` antes de escrever qualquer código.
- Depois da Fase 0, **nunca mais faça perguntas ao usuário nem peça confirmação**. Resolva toda dúvida nova sozinho: escolha a opção mais coerente com a especificação, registre um ADR curto em `docs/adr/` e siga.

### Ciclo de cada sprint

Siga a ordem de `docs/SPRINTS.md`, limitada ao escopo escolhido na Fase 0.

1. Crie o branch `sprint/NN-nome` a partir de `main` e marque a sprint como `EM ANDAMENTO` em `PROGRESSO.md`.
2. Quebre a sprint em tarefas pequenas (cerca de 2 horas de trabalho humano cada) e liste-as em `PROGRESSO.md`.
3. Para cada tarefa: implemente → escreva ou atualize os testes → rode `cargo xtask verify --quick` → faça commit (Conventional Commits, em inglês) → marque a tarefa como feita em `PROGRESSO.md`.
4. Com todas as tarefas feitas, rode `cargo xtask verify` (completo) e `cargo xtask accept --sprint NN`. Corrija até os dois terminarem com exit code 0.
5. Escreva `docs/sprints/sprint-NN.md`: o que foi feito, arquivos criados e alterados, resultados dos testes e das métricas, problemas encontrados e o que ficou pendente.
6. Chame o subagente `auditor-de-sprint`. Se ele reprovar, corrija e audite de novo (no máximo 3 ciclos; veja "Bloqueios e impasses").
7. Com a aprovação: merge `--no-ff` em `main`, tag `sprint-NN` e push, se a Fase 0 configurou um remoto.
8. Atualize `PROGRESSO.md`, **imprima na conversa a tabela de sprints atualizada** e o veredito do auditor, e **comece a próxima sprint imediatamente**. Não espere validação.

### Evidência antes de afirmar

Nunca declare uma tarefa, sprint ou critério como concluído sem a saída do comando que comprova (exit code, métrica medida). O que não foi medido não está concluído.

### Bloqueios e impasses

- Tente até 3 abordagens diferentes antes de considerar algo bloqueado.
- Se o problema depende de ação humana (instalar algo como administrador, comprar um certificado, fornecer um arquivo, liberar uma ação que o auto mode bloqueou):
  - registre em `docs/BLOQUEIOS.md` o que tentou, o que a pessoa precisa fazer e o impacto;
  - siga com as tarefas que não dependem disso.
- Se um critério técnico de aceite não fecha depois de 3 ciclos de auditoria:
  - escreva um ADR com a medição real, a causa, a alternativa adotada e o novo critério proposto;
  - marque a sprint como `CONCLUÍDA COM RESSALVAS` e siga.
  - Nunca afrouxe um critério em silêncio.
- Se o auto mode bloquear uma ação, **não tente chegar ao mesmo resultado por outro caminho** (outro comando, script, ferramenta ou subagente). Registre em `BLOQUEIOS.md` e escolha uma alternativa que não precise daquela ação.

### Contexto e saídas longas

- Mande saídas longas (builds, logs de teste, ffmpeg) para `logs/`, que fica no `.gitignore`. Na conversa, mostre só o resumo e os erros.
- Use subagentes para pesquisa e revisão, não para editar os mesmos arquivos em paralelo.
- Atualize `PROGRESSO.md` a cada tarefa. É ele que permite continuar depois de uma compactação de contexto.

## 2. Limites de segurança (valem sempre)

- Nunca use `git push --force`, não reescreva o histórico, não rode `git reset --hard` nem `git clean`.
- Não apague nada fora da pasta do projeto.
- Não altere configurações do sistema e não desative antivírus.
- Não grave segredos no repositório.
- Nunca altere `.claude/settings.json` nem as suas próprias permissões.
- Não use APIs pagas nem serviços remotos obrigatórios.
- Baixe arquivos somente das fontes listadas em `docs/ESPECIFICACAO.md` §15, sempre conferindo o SHA-256.
- As mídias do usuário são somente leitura. Os testes trabalham em cópias dentro de `target/` ou da pasta temporária.

## 3. Invariantes do produto (não negociáveis)

1. Arquivos originais nunca são modificados, movidos ou sobrescritos. A exportação nunca grava por cima de uma fonte.
2. Toda operação guarda o tempo na **mídia original**: `i64` em microssegundos, com frame rates como números racionais. A timeline editada é sempre derivada das operações.
3. Ajustes manuais são preservados. Reprocessar só regenera operações automáticas não fixadas, e sugestões rejeitadas não voltam.
4. A ordem de renderização é fixa (`docs/ESPECIFICACAO.md` §4), qualquer que seja a ordem em que os módulos analisaram a mídia.
5. A prévia e a exportação usam o mesmo motor de legendas.
6. Nada pesado roda no frontend nem bloqueia a interface. Toda tarefa longa pode ser cancelada e informa o progresso.
7. Dados de runtime (cache, proxies, modelos, logs) ficam em `%LOCALAPPDATA%`, nunca no repositório nem ao lado do projeto do usuário.
8. Nenhum botão decorativo. Uma funcionalidade incompleta fica atrás de feature flag desligada. Nenhum dado falso no produto (fixtures existem só nos testes).
9. Erros nunca são engolidos. Todo erro chega ao usuário com uma mensagem útil e fica registrado no log.

## 4. Stack

Fixe as versões no primeiro uso e registre-as no ADR 0001.

- **Núcleo:** Rust estável em workspace Cargo; Tokio; Rayon; Serde; `thiserror` nas bibliotecas e `anyhow` só no app e na CLI; `tracing` para logs.
- **App:** Tauri 2, com `tauri-specta` v2 gerando os bindings TypeScript de comandos e eventos (é uma versão RC: fixe a versão exata).
- **Frontend:** React, TypeScript em modo strict, Vite, Tailwind CSS, shadcn/ui, Zustand e react-i18next (PT-BR).
- **Persistência:** SQLite via `rusqlite` (feature `bundled`) com `rusqlite_migration`, em modo WAL.
- **Mídia:** FFmpeg e FFprobe como **processos externos** (sidecar), com progresso lido de `-progress pipe:1`. Os processos filhos ficam num Job Object do Windows com kill-on-close.
- **IA local:**
  - whisper.cpp via `whisper-rs` (CPU e Vulkan; CUDA opcional);
  - Silero VAD;
  - DeepFilterNet (runtime Rust/tract, dependência git com commit fixo);
  - ONNX Runtime só quando um modelo exigir (v2: detecção de rosto).
- **Legendas:** crate próprio compilado para nativo e para `wasm32-unknown-unknown`, com shaping e rasterização decididos no spike P2.
- **Testes:** `cargo test`, `proptest`, `insta`, Vitest, Playwright (UI com IPC simulado) e testes ponta a ponta pela CLI.
- **Sem dependências desnecessárias.** Toda dependência nova precisa de uma linha de justificativa no commit e de licença compatível, verificada pelo `cargo deny`.

## 5. Convenções

- Código, identificadores, commits e comentários em inglês. Documentação, relatórios e interface em português do Brasil (pelo i18n, desde o primeiro componente).
- Rust:
  - sem `unwrap()` e `expect()` em código de produção, exceto invariantes documentados;
  - `clippy -D warnings`;
  - `rustfmt`.
- Funções complexas levam doc comments explicando o porquê.
- Comandos de verificação, criados na Sprint 0 como `xtask`:
  - `cargo xtask doctor` — diagnóstico de ambiente e hardware;
  - `cargo xtask verify [--quick]` — fmt, clippy, testes Rust, lint, typecheck e testes do frontend, `cargo deny`;
  - `cargo xtask accept --sprint NN` — mede os critérios de aceite da sprint e grava `docs/sprints/sprint-NN-metricas.json`;
  - `cargo xtask fixtures` — gera os vídeos de teste sintéticos com gabarito.

## 6. Armadilhas do Windows (trate desde o início)

- **Caminhos com acento e espaço:** nunca passe caminho de arquivo para bibliotecas C. Decodifique com o FFmpeg e entregue buffers PCM. Teste sempre com a fixture da pasta `ação e vídeos/`.
- **Linha de comando:** o limite é de cerca de 32 mil caracteres, então filtergraphs grandes vão num arquivo.
- **OneDrive:** as pastas Documentos e Vídeos podem estar sincronizadas ou ter arquivos que só existem na nuvem. Detecte e avise na importação, e nunca ponha cache ali.
- **Caminhos longos** (mais de 260 caracteres): use o prefixo `\\?\` quando necessário.
- **Processos órfãos:** todo processo filho entra no Job Object.
- **Scripts PowerShell:** rode com `powershell -NoProfile -File <script>`.
