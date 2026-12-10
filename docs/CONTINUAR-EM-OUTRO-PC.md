# Continuar o ParecerEdit em outro computador

Guia para retomar o desenvolvimento do ParecerEdit (editor de vídeo desktop com IA local: Tauri 2, Rust e React) em outra máquina Windows, aproveitando tudo o que já foi feito.

- **Repositório:** https://github.com/paulotxt/pareceredit
- **Estado em:** 2026-12-10 12:06

---

## 1. O que já está no GitHub e o que ainda não está

| Item | No GitHub? |
|---|---|
| `main` com as Sprints 0, 1 e 2 (merge `8da84ba`) | sim |
| Tags `sprint-00`, `sprint-01`, `sprint-02` | sim |
| Branches `sprint/00-fundacao`, `sprint/01-importar-ver-exportar` | sim |
| Branch `sprint/02-analise-cortes-timeline` | sim, até `e27d73a` |
| **Branch `sprint/03-transcricao-edicao-texto` (Sprint 3 inteira, HEAD `f0ac46d`)** | **não** |
| Alterações locais não commitadas da Sprint 3 (ver seção 5) | não |
| Pasta `logs/` (scripts de apoio), `models/`, `tests/fixtures/`, `config-local/` | não; o `.gitignore` deixa essas pastas de fora |

> ⚠ **Antes de trocar de computador, no computador atual (`C:\dev\pareceredit`):**
> 1. Commite as alterações locais pendentes da Sprint 3. O arquivo `docs/sprints/sprint-03-metricas.json` ainda contém nomes de vídeos reais: gere-o de novo com `cargo xtask accept --sprint 3` antes de commitá-lo, ou deixe-o fora do commit.
> 2. Envie a branch: `git push -u origin sprint/03-transcricao-edicao-texto`
>
> Sem esses passos, o outro computador começa do fim da Sprint 2, e a Sprint 3 teria de ser refeita.

---

## 2. Preparar o computador novo

O ambiente de referência está em `docs/ambiente.md`, gerado por `cargo xtask doctor`.

1. **Pasta fora do OneDrive.** Exemplo: `C:\dev`.
2. **Ferramentas.** Abra o PowerShell como administrador e rode o script do próprio repositório depois de clonar (passo 3). Ele instala o seguinte:
   - Rust 1.100 com os targets `x86_64-pc-windows-msvc` e `wasm32-unknown-unknown`, e o `cargo-deny`;
   - Ferramentas de Build do Visual Studio 2022 (MSVC);
   - Node 26 e pnpm 12;
   - CMake e LLVM (o libclang é usado pelo `whisper-rs`);
   - FFmpeg 9.x full build (gyan.dev ou BtbN), com `ffmpeg` e `ffprobe` no PATH;
   - WebView2 Runtime;
   - Vulkan SDK (opcional: a GPU fica desligada por padrão);
   - GitHub CLI (`gh auth login`);
   - suporte a caminhos longos do Windows;
   - voz pt-BR do Windows (Maria ou Daniel), usada para gerar as fixtures de TTS.

   ```powershell
   Set-ExecutionPolicy -Scope Process -ExecutionPolicy RemoteSigned
   .\scripts\preparar-ambiente.ps1
   ```
3. **Clonar e buscar a branch da Sprint 3:**
   ```powershell
   cd C:\dev
   git clone https://github.com/paulotxt/pareceredit.git
   cd pareceredit
   git fetch --all --tags
   git switch sprint/03-transcricao-edicao-texto
   ```
4. **Conferir o ambiente:**
   ```powershell
   cargo xtask doctor
   ```
5. **Dependências do frontend:**
   ```powershell
   cd apps\desktop; pnpm install; cd ..\..
   ```

---

## 3. Recriar o que não vai para o Git

| O quê | Como |
|---|---|
| **Fixtures de teste** (`tests/fixtures/`) | `cargo xtask fixtures`. Gera os vídeos com TTS pt-BR e FFmpeg, e o `manifest.json`. |
| **Modelo Whisper** `models/ggml-small-q5_1.bin` | Baixe do Hugging Face `ggerganov/whisper.cpp`, a única fonte aceita (ver `docs/ESPECIFICACAO.md` §15). Confira o SHA-256 contra `crates/ae-transcribe/models.json` antes de usar. O app também importa o arquivo em Configurações → Modelos, ou pela CLI: `ae models import <arquivo>`. |
| **Silero VAD** | Já está no repositório: `crates/ae-analysis/models/silero_vad_16k_op15.onnx`. |
| **Amostras reais** (`config-local/amostras-reais.txt`) | Opcional. Um caminho de vídeo real por linha, até cerca de 35 s cada. Alimenta a métrica informativa `S3-INFO-reais`. Fica fora do Git por privacidade. |
| **Scripts de apoio** (`logs/report_s3.py`, `logs/run-checks-s3c.sh`, `logs/wait-idle.ps1`) | Ficam só no computador atual, porque `logs/` é ignorado pelo Git. Copie-os à mão se quiser; são atalhos, não fazem parte do produto. |

Os dados do app em execução ficam só em `%LOCALAPPDATA%\ParecerEdit` e `%APPDATA%\ParecerEdit`, e não precisam ser copiados.

---

## 4. Conferir que tudo funciona

Rode um comando por vez e não use o computador para nada pesado enquanto rodam. As medições de reprodução são sensíveis à carga da máquina; Lightroom, compilações e exportações em paralelo derrubam essas medições.

```powershell
cargo xtask verify --quick
```
```powershell
cargo xtask verify
```
```powershell
cargo xtask accept --sprint 0
```
```powershell
cargo xtask accept --sprint 1
```
```powershell
cargo xtask accept --sprint 2
```
```powershell
cargo xtask accept --sprint 3
```

Cada comando deve terminar com exit code 0.

As metas de desempenho foram calibradas num i7-1165G7 com 16 GB e Iris Xe. Em outro hardware, se uma meta de tempo falhar, registre a diferença num ADR; nunca afrouxe o critério em silêncio (regra do `CLAUDE.md`).

---

## 5. Onde o trabalho parou: Sprint 3, transcrição e edição pelo texto

**Pronto e commitado** (`8676011`, `ac92465`, `0f8b536`, `da90d96`, `f0ac46d`):
- os apontamentos da auditoria da Sprint 2;
- gerenciador de modelos: download que continua de onde parou, conferência de SHA-256, importação e escolha pelo hardware;
- transcrição: VAD Silero, janelas de até 28 s, alinhamento DTW ajustado à fala detectada, cache, comando que pode ser desfeito;
- painel de transcrição sincronizado com o player;
- edição pelo texto: apagar, restaurar e corrigir palavras;
- vícios de linguagem e takes repetidos;
- fila de revisão e buscar/substituir;
- CLI: `ae process --transcribe`, `ae models`, `ae transcript`;
- faixa de voz: a faixa com mais fala é escolhida sozinha, e o usuário pode trocar.

**Últimos resultados:**
- `accept --sprint 3`: passou, 10 de 10. Erro de palavras (WER) 0; erro mediano de início de palavra 34 ms; vícios e takes 1,0; 10 min de fala transcritos em cerca de 370 s; fluxo no app 6 de 6.
- `accept --sprint 1`: passou.
- `accept --sprint 0` falhou só em `S0-A4` (0,86; meta 0,95).
- `accept --sprint 2` falhou só em `S2-previa-pulos` (47 de 50; meta 48).
- `verify` completo falhou só no teste Playwright `e2e/timeline-edit.spec.ts:211`.
- Esses três medem tempo e falharam com o Lightroom usando a CPU. A causa provável é a carga da máquina: a sonda de prévia não usa nenhum código alterado desde a última aprovação. **Ainda não foi confirmado.** Repita com a máquina ociosa. Se continuarem falhando, compare com `c0b22b7`, a última rodada com 14 de 14 e 50 de 50.

**Pendente no computador atual, sem commit:**
- `xtask/src/sprint03.rs`: o relatório passou a usar "sample N" no lugar dos nomes dos vídeos reais, e uma observação foi corrigida;
- `docs/sprints/sprint-03.md`: rascunho do relatório; faltam as seções Resultados, Critérios de aceite, Problemas e Pendências;
- `docs/sprints/sprint-0{0,1,2,3}-metricas.json`: regravados por rodadas com falha; gere de novo numa rodada limpa antes de commitar.

**Próximos passos:**
1. Rodar `verify` e `accept` 0, 2 e 3 com a máquina ociosa, todos com exit 0.
2. Completar `docs/sprints/sprint-03.md`. As tabelas saem de `sprint-03-metricas.json`.
3. Fazer a auditoria independente com o subagente `.claude/agents/auditor-de-sprint.md`, no máximo 3 ciclos.
4. Fazer o merge `--no-ff` em `main`, criar a tag `sprint-03` e enviar tudo (`git push origin main sprint/03-transcricao-edicao-texto sprint-03`).
5. Começar a Sprint 4, conforme `docs/SPRINTS.md`.

---

## 6. Retomar com o Claude Code

Na pasta do projeto:

```powershell
claude --permission-mode auto
```

Primeira mensagem sugerida:

> Leia `CLAUDE.md`, `docs/PROGRESSO.md`, `docs/adr/0013-decisoes-da-sprint-3.md` e `docs/CONTINUAR-EM-OUTRO-PC.md`. Estamos na branch `sprint/03-transcricao-edicao-texto`. Siga as "Próximos passos" da seção 5 e, depois, continue pelas sprints seguintes conforme o protocolo do `CLAUDE.md`.

Documentos que guiam o agente, todos no repositório:
- `CLAUDE.md`: regras e protocolo;
- `docs/ESPECIFICACAO.md`: especificação do produto;
- `docs/SPRINTS.md`: as Sprints 0 a 11 e seus critérios;
- `docs/PROGRESSO.md`: o estado e o diário do trabalho;
- `docs/adr/`: as decisões;
- `docs/sprints/`: os relatórios e as métricas de cada sprint;
- `docs/BLOQUEIOS.md`: o que depende de você.

---

## 7. Regras que continuam valendo

- **Git e sistema:** nunca `git push --force`, `git reset --hard` nem `git clean`; não reescrever o histórico; não mexer em `.claude/settings.json`.
- **Mídias:** os vídeos do usuário são somente leitura, e os originais nunca são alterados.
- **Downloads:** só das fontes do §15 da especificação, sempre conferindo o SHA-256. Nada de APIs pagas nem de serviços remotos obrigatórios.
- **Conclusão:** só declarar algo concluído com a saída do comando que prova. Dúvida de projeto vira um ADR.
- **Commits:** em inglês, no padrão Conventional Commits.
