# ADR 0016 — Decisões da Sprint 6 (estabilidade e distribuição da v1)

- **Status:** aceito
- **Data:** 2026-12-10
- **Sprint:** 6

## Contexto

A Sprint 6 fecha a v1: memória em arquivos de 2 h (S6-A1), recuperação depois de travamento (S6-A2), instalador e atualizador (S6-A3), licenças (S6-A4) e nenhum bloqueio técnico aberto (S6-A5). Na Sprint 5, a auditoria criticou uma métrica desenhada depois de ver a falha. Por isso, as regras de medição desta sprint ficam escritas aqui antes da primeira medição.

## Decisão

### Regra de medição do S6-A1 (fixada antes de medir)

1. **O que entra na conta: a CLI e todos os processos que ela abre.** A CLI roda num Job Object do `xtask`, criada suspensa, entra no job e só então começa. Assim nenhum FFmpeg ou FFprobe escapa da conta. Os jobs que o `ae-media` cria para os filhos são aninhados e somam no job de fora.
2. **Contador: memória comprometida (bytes privados), pico do job inteiro** (`PeakJobMemoryUsed` de `JobObjectExtendedLimitInformation`). É o que o sistema precisa reservar, e não depende de quanto o Windows resolveu manter em RAM física. O relatório também traz o maior pico de um processo sozinho (`PeakProcessMemoryUsed`) e o pico de working set da CLI.
3. **"Sem contar o modelo":** desconta o tamanho do arquivo do modelo (`models/ggml-small-q5_1.bin`). No CPU, o whisper.cpp carrega os pesos em memória alocada, que é comprometida. O modelo é o mesmo da meta de tempo da Sprint 3.
4. **Arquivo de 2 h:** `fala-base.mp4` repetido pelo demuxer `concat` com `-c copy` até passar de 7200 s. O arquivo fica em `target/accept/sprint06/`, em cache entre rodadas. Fala sintética repetida: o conteúdo não importa para a memória, só a duração.
5. **Passos medidos, no mesmo job:**
   1. `ae import`;
   2. `ae process --cuts balanced --transcribe --model small-q5_1`, que roda as análises, a transcrição e as sugestões de cortes.
   Esse é o caminho da CLI no CPU, que roda o mesmo pipeline do app (`ae-batch`). O proxy de prévia, que o app gera na importação, é um FFmpeg à parte. A CLI tem o comando `ae proxy`, mas o `ae import` não o chama, então ele não entra nesta medida. (Correção: a primeira versão deste item dizia que a CLI não tinha comando para o proxy. A regra não mudou. A medida ponta a ponta, item 18, mede o proxy dos 2 h à parte.) O FFmpeg trabalha em fluxo, e a memória dele não cresce com a duração.
6. **Meta:** valor ≤ 1,5 GB, ou seja, 1536 MiB, com o pico do job menos o tamanho do modelo.

### Regra de medição do S6-A2 (fixada antes de medir)

7. **Comando confirmado:** um comando de edição cujo `invoke` devolveu sucesso para a interface. A partir desse momento, ele precisa estar no projeto depois de qualquer queda.
8. **Queda:** `TerminateProcess` no processo do app, sem fechamento gracioso, em instantes sorteados por um gerador com semente registrada. Uma falha se reproduz com a mesma semente. Os instantes caem no meio de rajadas de comandos, não só com o app parado.
9. **Íntegro:**
   - `PRAGMA integrity_check` devolve `ok`;
   - o projeto abre no app e na biblioteca;
   - todo comando confirmado antes da queda está no histórico;
   - desfazer e refazer continuam coerentes com o histórico.
   São 20 quedas, e a meta é 20 de 20.

### Instalador

10. **O NSIS do Tauri já está no cache** (`%LOCALAPPDATA%\tauri\NSIS-3.13` e `NSIS-plugins`), baixado pelo `tauri build` de sprints anteriores. Nada novo é baixado. Se o cache sumir, o `tauri build` busca o NSIS no GitHub do projeto Tauri, fonte fora da §15. Nesse caso, a decisão vai para um item novo deste ADR antes de baixar.

### Configurações (S6-T05)

11. **FFmpeg em três lugares, nesta ordem:** a pasta escolhida nas configurações ("usar meu FFmpeg"), a pasta `ffmpeg` ao lado do executável (a que o instalador leva) e o `PATH`.
    - A CLI segue a mesma ordem, sem a escolha do usuário.
    - A pasta escolhida é conferida ao salvar: precisa ter `ffmpeg.exe` e `ffprobe.exe` que rodem.
    - Ela vale a partir do próximo início. Trocar as ferramentas no meio da sessão mudaria os encoders detectados e as tarefas em andamento.
    - Se a pasta deixar de funcionar, o app abre com a próxima da ordem, e a tela diz por quê.
12. **Cache com limite e LRU** (padrão 20 GB, de 5 a 200 GB na tela).
    - A limpeza roda ao abrir o app, antes de qualquer tarefa, e tira os arquivos usados há mais tempo.
    - "Usado" é a maior entre a data de modificação e a de acesso. O app marca a modificação ao reaproveitar proxy, miniaturas e análises, porque o Windows muitas vezes não atualiza o acesso.
    - "Limpar cache" é recusado com projeto aberto ou tarefa rodando, porque o player e as tarefas leem esses arquivos.
13. **Encoder preferido:** escolhido entre os que funcionam aqui e tentado primeiro na prévia e na exportação. Se ele sumir (troca de placa ou de driver), volta a ordem automática.

### Sondas fora do build distribuído

14. **As sondas só leem o ambiente num build com a feature `probes` do Cargo.** É o que o ADR 0004 pediu antes do primeiro instalador.
    - O `cargo xtask accept` compila o app com `--features probes`.
    - O build do instalador usa as features padrão. Nele, os comandos das sondas continuam nos bindings, mas não fazem nada, porque o alvo da sonda fica vazio mesmo com as variáveis de ambiente definidas.
    - Conferido com `cargo xtask accept --sprint 0` depois da mudança: as sondas de layout e de prévia continuam respondendo (exit 0).

### Instalador e smoke test (S6-A3)

15. **Como o instalador é gerado e conferido.**
    - `cargo xtask installer` gera o instalador do jeito que ele é distribuído: release, features padrão (sem sondas), NSIS por usuário (`installMode: currentUser`, sem UAC), em português do Brasil.
    - A CLI vai ao lado do app como recurso. A configuração fica em `tauri.installer.conf.json`, passada só a esse build, porque o `tauri-build` exige que todo recurso exista em qualquer build do app, inclusive nos de teste.
    - O WebView2 fica no modo padrão (bootstrapper baixado na hora da instalação, se faltar). Os modos embutido e offline baixariam o instalador da Microsoft no build, e essa fonte não está na §15.
    - `cargo xtask installer --check` (e o `accept --sprint 6`):
      1. recusa rodar se o ParecerEdit já estiver instalado na máquina, para não substituir a instalação de verdade;
      2. instala em silêncio, sem atalhos, numa pasta dentro de `target/` (`/S /NS /D=`);
      3. abre o app instalado com dados de teste e espera as primeiras linhas do log;
      4. importa e exporta uma cópia de `fala-base.mp4` com a CLI instalada;
      5. desinstala pelo próprio desinstalador e confere que a chave de desinstalação, os arquivos e a chave do produto sumiram.
    - O desinstalador do Tauri só apaga a chave `HKCU\Software\pareceredit\ParecerEdit` junto com os dados do app (`/DELETEAPPDATA`). Um hook do NSIS (`installer-hooks.nsh`) passa a apagá-la em toda desinstalação que não seja atualização. O `/DELETEAPPDATA` não é usado no teste, porque apagaria pastas reais fora do projeto.
    - Enquanto o B5 estiver aberto, o instalador não leva FFmpeg, e o app e a CLI instalados usam o do `PATH`. O `ae version` informa de onde vem o FFmpeg, e a métrica registra isso.

### Atualizador

16. **O atualizador oficial do Tauri (`tauri-plugin-updater`), com TLS nativo do Windows.**
    - TLS nativo é o mesmo do download de modelos (`native-tls`), sem um segundo conjunto de TLS e certificados raiz no programa.
    - A verificação roda só quando o usuário pede, em Configurações. Nenhuma chamada de rede é obrigatória.
    - O download é uma tarefa com progresso e cancelamento. No fim, o instalador novo roda e fecha o app. É recusado enquanto outra tarefa roda, para não cortar nenhuma no meio. Os projetos não perdem nada, porque cada comando já está gravado (S6-A2).
    - O plugin só é registrado quando a configuração tem a chave pública, porque sem ela ele impede o app de abrir. Sem a chave, a seção de atualizações não aparece (invariante 8).
    - A chave pública, o endereço (`releases/latest/download/latest.json` do repositório no GitHub) e a geração das assinaturas ficam em `tauri.release.conf.json`. Assim, o build do `accept` e o de desenvolvimento não precisam da chave privada.
    - A chave não foi gerada pelo agente: ela é a identidade que assina as versões, e a chave privada e a senha ficam com o usuário. O procedimento está em `docs/distribuicao.md`, e o bloqueio é o B6.

### Revisão dos estados de erro (S6-T04)

17. **Nenhum erro some em silêncio.** Uma varredura do código de produção procurou erros descartados (`.ok()`, `let _ =`, `unwrap_or_default` em resultados, `catch` vazio, promessas sem tratamento). Correções:
    - **Glossário ilegível:** é erro (projeto danificado) no app e no lote, não lista vazia. Uma lista vazia seria gravada por cima dele.
    - **Modelo das configurações que esta versão não conhece:** continua caindo no modelo recomendado, agora com linha no log.
    - **Pastas no import e no lote:** uma pasta que não pode ser lida, ou que passa de 16 níveis, vira aviso do import, falha do lote ou aviso da CLI. Antes, era deixada de fora.
    - **Tarefa que entra em pânico:** a mensagem do pânico vai para o estado da tarefa e para o log. O app também registra todo pânico no log, porque o build distribuído não tem console.
    - **Falha ao iniciar o app:** vai para o log, além da caixa de diálogo.
    - **Arquivos do player:** quem os serve registra a falha de leitura. O vídeo e a voz da prévia mostram aviso quando não tocam. Um `play()` recusado vira aviso; um interrompido por pausa ou troca de fonte, não.
    - **Lista de projetos recentes danificada:** fica guardada ao lado (`.damaged`) e é registrada antes de ser substituída.
    - **Relatório de diagnóstico:** diz quando um arquivo de log não pôde ser lido.
    - **Legendas de mídia só de áudio:** são detectadas pelo plano de transcodificação. Uma falha real da taxa de quadros não é mais confundida com "só som", e cada abertura da aba não gera mais uma linha falsa de "comando falhou".
    - **Erros que nascem na interface** (diálogos, motor de legendas, worker que não carrega, erro ao desenhar, promessa rejeitada sem tratamento) são mostrados e gravados no log do app pelo comando `log_webview_error`. Erros de comando já eram gravados pelo Rust. Um `ErrorBoundary` evita a janela em branco.
    - **Falhas do lote têm tipo:** incompleto, ilegível, modelo, glossário, exportação, disco, pasta ou outro. A tela mostra a frase em português e o detalhe técnico abaixo. O relatório JSON leva o tipo no campo `failure`.
    - **Ficam só no log, de propósito:** gravar no projeto as análises e o proxy que já estavam no cache, ao abrir o projeto. O arquivo continua no cache, o registro é refeito na próxima abertura, e uma falha do banco do projeto aparece no próximo comando do usuário. Também ficam só no log as limpezas de arquivos temporários e a marcação de uso do cache.

### Ponta a ponta com 4K e 2 h (S6-T02)

18. **Regra, fixada antes de medir.** Cada arquivo passa pela CLI:
    1. `ae proxy` (altura de até 720 linhas e a mesma duração da fonte, com tolerância de 1 s);
    2. `ae process` com cortes `balanced`, transcrição (`small-q5_1`), legendas `minimalista`, cadeia de voz `podcast` e exportação.

    A exportação precisa:
    - sair validada;
    - ter a duração da timeline editada, com tolerância de 0,5 s, tanto no relatório quanto no arquivo;
    - ter blocos de legenda;
    - vir com os três arquivos de legenda (SRT, VTT e ASS);
    - ter a cadeia de voz ligada.

    Arquivos medidos:
    - o 4K é a fixture `fala-4k.mp4`;
    - o de 2 h é o arquivo da S6-A1, no projeto e no cache que ela deixou, sem transcrever de novo.

    Picos de memória e tempos entram na nota, como informação, sem meta.
19. **Cache da voz tratada continua em float de 32 bits.** O valor medido foi 11,0 MiB por minuto de fonte, cerca de 1,3 GB para 2 h.
    - A voz guardada é a saída do passa-alta e do DeepFilterNet, antes do ganho de loudness, do compressor e do limitador.
    - Em 16 bits, ela cortaria os picos acima da escala cheia, que o ganho depois traria de volta.
    - O tamanho cabe no limite padrão de 20 GB, e o arquivo sai do cache pela regra de LRU (item 12).

### Voz tratada atravessando cortes (S6-T09)

20. **Playwright `voice-cuts.spec.ts`:** fonte de 8 s, três cortes aceitos e a voz tratada ligada (o mesmo backend simulado do S5-A4, agora em `e2e/treated-voice.ts`).
    - **Critério:**
      - a imagem pula os três cortes, sem amostra dentro deles;
      - a voz nunca fica parada com a imagem tocando;
      - 0,3 s depois de cada pulo, a deriva entre voz e imagem fica abaixo de 0,1 s até o próximo pulo, a mesma meta do S5-A4.
    - **Resultado:** 3 de 3 execuções passaram, com deriva assentada entre 0,065 e 0,088 s.
    - **Decidido depois de ver a primeira execução:**
      - O evento `waiting` da voz é aceito no começo e até 0,3 s depois de cada pulo. O pulo já é um seek da voz junto com a imagem, então essa espera cai num ponto que o corte já interrompe. Fora dessas janelas, ele conta como parada.
      - A contagem de "voz pausada" passou a começar quando a imagem começa a andar, porque antes do play as duas estão paradas.
      - Os dois ajustes estão aqui porque vieram depois da medida.

### Monitor de recursos por tarefa (§6)

21. **Log e memória por tarefa.**
    - Cada tarefa roda num span `task{id=N}` do `tracing`, então toda linha de log escrita por ela leva o id. O log de uma tarefa são as linhas com esse id, mais a linha final com rótulo, estado, tempo e pico de memória.
    - O pico é a memória privada do processo do app, amostrada duas vezes por segundo enquanto a tarefa roda.
    - Tarefas simultâneas dividem o processo: cada uma registra o pico do processo durante a sua execução.
    - O FFmpeg roda em processos próprios e não entra. A medida da v1 que conta o FFmpeg é a do S6-A1, pelo Job Object.
    - **VRAM não é registrada.** O Windows dá a memória de vídeo por adaptador (DXGI), não por processo, e com isso não dá para dizer qual tarefa a usou. A §6 pede VRAM "quando disponível", e por processo ela não está.

### Pendências da v1 (S6-A5)

22. **Regra do S6-A5.** `docs/v1-pendencias.md` classifica toda pendência dos relatórios das Sprints 0 a 5 e todo bloqueio de `BLOQUEIOS.md`:
    - **Tipo:** `humano` ou `técnico`.
    - **Situação:** `resolvido`, `limite aceito` ou `aberto`.

    O critério passa quando nenhuma linha técnica está aberta e todo bloqueio aberto de `BLOQUEIOS.md` está na tabela como humano e aberto. O `accept` lê a tabela.

    Um limite aceito precisa:
    - estar documentado;
    - não ferir nenhum invariante do `CLAUDE.md`;
    - não ferir nenhum critério de aceite da v1.

    Os limites que não tinham um ADR próprio ficam aceitos aqui, pelos motivos abaixo:
    - **RAM ociosa medida no debug (P05):** o critério da Sprint 1 foi aceito assim. A memória da v1 é medida pelo S6-A1, num arquivo de 2 h.
    - **`%TEMP%` fora da métrica de dados (P11):** o invariante 7 trata de cache, proxies, modelos e logs. Os temporários do app são renomeados ou apagados ao fim de cada escrita.
    - **Retomada de análise fora da sonda do app (P17):** o app usa o mesmo caminho do `ae-analysis`, onde a retomada é testada.
    - **Prévia sem a atenuação das respirações (P19):** a atenuação vale na exportação e aparece na lista de operações. Na prévia, a diferença é de até 12 dB em trechos de respiração.
    - **Cenas guardadas sem uso (P21):** o motor de cortes decide pelo som (ADR 0012, consequências). As cenas custam uma análise e ficam para as funções que as usam.
    - **Desfazer global (P22):** o projeto tem um histórico só (ADR 0012, itens 1 e 2), e a tela de Histórico diz qual ação cada passo desfaz.
    - **Fixture de vícios pequena (P27)** e **queda isolada do S4-A4 (P34):** os critérios dessas sprints passaram com elas. A observação fica registrada.

### CI (P01)

23. **O CI do GitHub Actions falhava desde a Sprint 2 e ninguém tinha visto.**
    - **Por que ninguém viu:** o `gh` só foi autenticado nesta sprint.
    - **Por que a falha não tinha causa visível:** a saída dos testes ia só para `logs/verify.log`, que o runner não mostra. Um passo novo no workflow para mostrar o log foi recusado no push (o token não tem o escopo `workflow`) e foi revertido.
    - **Correção na ferramenta:** o `verify` passou a:
      - imprimir as seções `failures:`;
      - rodar o `cargo test` com `--no-fail-fast`, porque um binário que falhava escondia os seguintes.
    - **Falha 1, teste da legenda gravada no vídeo.** O runner só tem o encoder de software do Media Foundation.
      - Com ele, 0,9496 dos pixels opacos batiam (meta > 0,95); com o NVENC, 0,9549.
      - O que errava eram as bordas entre texto e caixa, onde o 4:2:0 mistura o croma dos vizinhos.
      - O teste passou a comparar só pixels com vizinhança 5×5 de uma cor só, e roda com cada encoder disponível.
      - Resultado: 1,0 com o bloco na tela e 0,083 depois do fim dele (limite 0,2). A medida continua separando os dois casos.
    - **Falha 2, cancelamento.** O `ffmpeg.exe` do Chocolatey (o do runner) é um *shim*: um lançador que roda o FFmpeg real como processo filho.
      - O cancelamento matava só o processo direto (o shim). O FFmpeg real continuava gravando, e o arquivo seguia ocupado.
      - A remoção do `.part` falhava, e o `let _ =` escondia a falha. O proxy cancelado deixava o `.part` para trás, ferindo os invariantes de "nenhum arquivo parcial" e de "nenhum erro engolido".
      - O mesmo acontece no produto se o FFmpeg do PATH, ou da pasta escolhida, for um lançador desses.
    - **Correção da falha 2:**
      - **Um Job Object por processo filho**, no lugar de um job único para o app (`ProcessTree`). O cancelamento termina o job, ou seja, a árvore inteira, e espera até 2 s que nenhum processo dele reste, para os arquivos estarem fechados quando o cancelamento retorna.
      - O job mata ao ser fechado. O Windows fecha o handle quando o app termina de qualquer jeito, então a árvore continua morrendo com o app (conferido matando o `xtask __ffmpeg-host` à força: o FFmpeg dele morreu).
      - Limite: um processo que o filho abra antes de entrar no job fica fora dele. A entrada acontece logo depois da criação, antes de um lançador ter tempo de abrir alguma coisa.
      - **Teste:** `cancel_stops_ffmpeg_behind_a_launcher` roda o FFmpeg por um `.cmd`, que fica como pai. Sem a correção, ele falha aqui com o mesmo erro 32 do CI; com ela, passa. No runner, o arquivo ainda pode ficar ocupado por um instante (antivírus), então a remoção usa `retry_while_busy`. Um FFmpeg sobrevivente seguraria o arquivo pelos 600 s e o gravaria de novo.
      - **Mais uma defesa:** `retry_while_busy` tenta de novo por até 2 s quando o Windows recusa um arquivo ocupado (erros 5, 32 e 33), para o `rename` final e para remoções. Um antivírus ou o indexador podem abrir por um instante um arquivo recém-escrito.
      - `remove_leftover` usa essa nova tentativa e registra no log a remoção que falha mesmo assim. Ele substitui todo `let _ = remove_file` do código de produção (saídas parciais, grafos de filtro, downloads de modelo).

### Primeira auditoria: lacunas da especificação v1

24. **A tabela do S6-A5 só cobria o que os relatórios tinham registrado.** A primeira auditoria achou itens da especificação v1 (§5 e §11) que nenhum relatório citava e que não estavam feitos. Uma varredura da §5 e da §11 inteiras, item por item contra o código, achou mais alguns. Todos foram implementados nesta sprint, e não adiados, e entraram na tabela (P40 a P55):
    - **Reencontrar mídia ausente (§5):**
      - pelo arquivo escolhido, ou por uma pasta onde todo arquivo ausente do projeto é procurado;
      - a busca usa o nome e o `fast_hash`, e depois o tamanho e o `fast_hash`, para achar um arquivo renomeado;
      - o store recusa um arquivo com outro `fast_hash`, então uma mídia nunca passa a apontar para outro conteúdo;
      - a mídia mantém o id, as operações, o proxy e o cache.
    - **Atalhos (§11):**
      - I e O marcam um trecho, e Delete o corta como corte manual, fixado e aceito, que o motor não toca e o Ctrl+Z desfaz;
      - J, K e L funcionam como em editores: L e J tocam para a frente e para trás, cada toque dobra a velocidade até 4×, e K para;
      - Ctrl+K abre a paleta de comandos;
      - A, R e as setas funcionam na fila de revisão sem foco;
      - Ctrl+Z num campo de texto é do campo.
    - **Barra superior (§11):** "configurações do projeto" (nome, termos da transcrição e arquivo) e o status de salvamento real ("Salvando…" enquanto uma escrita espera a resposta).
    - **Botões de módulo (§11):** as abas de cortes, legendas e áudio mostram o estado. O áudio não faz sugestões, então os estados dele são desligado, processando e aplicado.
    - **Erros da auditoria (invariante 9):**
      - o ffprobe e as checagens de versão entraram no Job Object;
      - a falha do `TerminateJobObject` vai para o log;
      - um `settings.json` danificado é guardado como `.damaged` e a tela de configurações avisa;
      - um caminho dado à importação que não existe é informado;
      - a galeria de templates diz quando não consegue lê-los, em vez de carregar para sempre.

25. **O que da §11 é interpretação, e não falta:**
    - **Informações do material** ficam no painel direito, com a mídia selecionada, e não na área central. A área central fica com o player e a timeline, que precisam do espaço. A especificação lista o que cada área contém, não o tamanho delas, e a informação está a um olhar do player.
    - **"Referências visuais" do painel direito** são as prévias da galeria de templates de legenda, desenhadas pelo mesmo motor da exportação. Nenhum outro módulo da v1 tem uma escolha visual a ilustrar.
    - **Miniaturas da timeline** vêm de uma folha única por mídia (sprite), lida uma vez e recortada por quadro visível, e não de arquivos por tile. A folha é pequena (12 quadros por minuto em 160×90) e o S4-A4 mediu a timeline sem queda de quadros com ela.

### Segunda auditoria: duas exceções registradas

26. **Exceções apontadas no ciclo 2 da auditoria (não bloqueantes):**
    - **"Abrir pasta" sem Job Object.** O `explorer` aberto por `open_app_folder` fica fora de um Job Object. O `explorer.exe` repassa a pasta à instância do shell que já roda e termina em seguida. Matá-lo junto com o app fecharia a janela que a pessoa pediu para abrir. A regra do Job Object existe para FFmpeg e ffprobe, que gravam arquivos e não podem sobreviver ao app.
    - **Busca de mídia movida numa pasta sem cancelamento.** `relink_from_folder` roda numa thread de bloqueio, sem progresso nem cancelamento. Ela só lê o conteúdo (`fast_hash`) dos arquivos com o mesmo nome ou o mesmo tamanho de uma mídia ausente, e o `fast_hash` lê poucos blocos de cada arquivo. Por isso, a busca termina em segundos mesmo numa pasta grande. Um arquivo que só existe no OneDrive e coincide no nome ou no tamanho é baixado para ser comparado. É a única forma de saber se é o mesmo vídeo.

## Consequências

- O S6-A1 mede um caminho que inclui os processos filhos, mais exigente que só o processo principal.
