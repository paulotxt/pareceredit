# ADR 0010 — Decisões da Sprint 1 (tarefas, eventos, importação, proxy, CLI)

- **Status:** aceito
- **Data:** 2026-12-09
- **Sprint:** 1

## Contexto

A Sprint 1 ligou o núcleo à interface pela primeira vez. Várias escolhas pequenas apareceram no caminho e nenhuma estava fechada na especificação. Elas ficam registradas juntas aqui porque cada uma, sozinha, não justifica um ADR.

## Decisão

1. **`ae-tasks` usa threads da biblioteca padrão, sem Tokio.** Uma thread por tarefa em execução, com limites por classe de recurso (`Limits::for_cores`). As tarefas são trabalho bloqueante (FFmpeg, depois whisper), e o `ae-media` já é síncrono (ADR 0007). O shell Tauri envolve as chamadas em `spawn_blocking`.
2. **Um único `Channel<AppEvent>` leva tudo do Rust ao webview.** O webview chama `subscribe` uma vez e recebe `task` e `asset` na ordem em que aconteceram. O estado inicial vem de `current_project` e `tasks_snapshot`.
3. **Os DTOs enviados ao webview usam `u32`** (milissegundos, KiB). O tauri-specta gera `number | null` para `f64` e `bigint` para `u64`/`i64`; com `u32` o TypeScript recebe `number`. O núcleo continua em `i64` de microssegundos (ADR 0002); a conversão acontece só em `dto.rs`. Limites: 49 dias de duração e 4 TiB de tamanho.
4. **A importação aceita só contêineres de vídeo** (`mp4, mov, m4v, mkv, webm, avi, mts, m2ts, mxf`). Áudio puro entra quando houver trilha de música (Sprint 8).
5. **O proxy tem sempre 720 de altura** (ou a altura da fonte, se menor), H.264 sem B-frames e GOP de 0,5 s. A opção de 540 para fontes 4K em máquinas fracas fica para quando uma medição pedir.
6. **O relatório de diagnóstico é texto simples e em inglês.** Quem lê é o suporte, e o conteúdo são nomes de campos, versões e linhas de log, que já são em inglês. A interface em volta (botão, descrição, aviso de privacidade) é em português pelo i18n.
7. **A CLI `ae` imprime JSON, um objeto por linha,** e os erros vão para o stderr com código de saída 1. Comandos da Sprint 1: `probe`, `import`, `proxy`, `export`, `encoders`. O `accept --sprint 1` mede os critérios por ela, de ponta a ponta.
8. **Long tasks (S1-A5) são medidas no Edge pelo Playwright, com o IPC simulado,** a cerca de 20 eventos de progresso por segundo (o teste pede 30, mas os temporizadores do navegador atrasam). O FFmpeg informa progresso cerca de 2 vezes por segundo, então o teste é mais exigente que o uso real. O mesmo teste bloqueia a thread por 120 ms de propósito e exige que o observador registre esse bloqueio; sem esse controle, "nenhuma long task" não provaria nada. A RAM ociosa é medida no app real: working set privado do processo e dos processos do WebView2 que ele criou.

9. **O caminho do projeto é passado ao SQLite, uma biblioteca C.** É a exceção à regra de `CLAUDE.md` §6 ("nunca passe caminho de arquivo para bibliotecas C"). A regra existe por causa de bibliotecas que abrem arquivos com as funções ANSI do Windows e falham com acentos (whisper.cpp, por exemplo). O SQLite recebe o caminho em UTF-8 e usa as funções largas do Windows; os testes de `ae-store` e a sonda do app usam pastas com acento e espaço. Não há alternativa: o SQLite precisa do caminho para criar os arquivos `-wal` e `-shm` ao lado do projeto.
10. **A espinha dorsal é provada no app real por uma terceira sonda** (`PARECEREDIT_PROBE_FLOW`): o webview cria um projeto, importa a fixture da pasta com acento, espera o proxy, toca pelo `stream://`, exporta, exporta o diagnóstico e reabre o projeto, pelos mesmos comandos da interface. O `accept` confere depois, de fora, o arquivo exportado e o projeto. Como as outras duas sondas, ela fica no binário até a Sprint 6 (ressalva dos ADRs 0004 e 0005).
11. **A validação da exportação compara também a duração do stream de vídeo** com a do vídeo da fonte (tolerância de 1 quadro), além da duração do arquivo. A duração do arquivo é a do stream mais longo, quase sempre o áudio.
12. **Falha ao iniciar aparece numa caixa de diálogo nativa** (`rfd`, que já vinha com o `tauri-plugin-dialog`), com o texto do catálogo pt-BR. O build de release não tem console.
13. **O `accept` roda o app com `LOCALAPPDATA` e `APPDATA` apontando para pastas vazias em `target/accept/sprint-NN/appdata`.** Assim cada execução parte do zero (sem cache nem projetos recentes), os dados reais do usuário não são tocados e tudo o que aparece nessas pastas foi escrito pelo app. A segunda auditoria da Sprint 1 mostrou o custo de não fazer isso: a sonda passava com o cache vazio e reprovava com o cache cheio, o que escondia um defeito (proxy do cache não era gravado no projeto).

## Alternativas consideradas

- **Tokio no `ae-tasks`:** rejeitada. Não há E/S assíncrona no núcleo, e o runtime entraria só para esperar processos.
- **Um evento Tauri por tipo (`task-changed`, `asset-changed`):** rejeitada. Eventos globais não garantem ordem entre tipos diferentes, e o Channel é o mecanismo indicado para fluxo contínuo.
- **`f64` de segundos nos DTOs:** rejeitada pelo `null` nos tipos gerados e pelo arredondamento.
- **Medir long tasks dentro do WebView2 do app real:** adiada. O critério pede o Playwright, e o motor é o mesmo do Edge. A sonda de fluxo (item 10) poderia medi-las no futuro.
- **`clap` na CLI:** rejeitada por enquanto. São cinco comandos posicionais; a dependência entra quando houver opções (`ae process --cuts`, Sprint 2).

## Consequências

- Um arquivo de áudio arrastado para a janela aparece no aviso de importação como "nenhum arquivo de vídeo encontrado".
- Mudar a altura do proxy muda a chave de cache (`h=720` faz parte dela), então os proxies antigos são refeitos sem migração.
- A medição de long tasks não cobre o custo de decodificar vídeo no player ao mesmo tempo. Isso entra na Sprint 2, com a timeline.
- A medição de RAM usa o build de debug, que gasta um pouco mais que o de release; passar nela é conservador.
