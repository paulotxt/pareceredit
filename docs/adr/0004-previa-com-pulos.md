# ADR 0004 — Prévia com pulos (prova P1)

- **Status:** aceito; a escolha dos dois `<video>` foi revista no ADR 0012 (item 15), com nova medição. O restante vale.
- **Data:** 2026-12-09
- **Sprint:** 0

## Contexto

A prévia precisa tocar o vídeo já sem os trechos cortados, sem renderizar nada antes (`ESPECIFICACAO` §3, item 7). A prova P1 precisava mostrar que isso funciona dentro do WebView2, com o proxy servido pelo app, e medir o atraso em cada pulo.

## Resultado medido

App real (`pnpm tauri build --debug`), WebView2 158, monitor de 60 Hz, fixture `ação e vídeos/fala base.mp4` (H.264 720p, 30 fps) servida por `stream://`. Lista de 51 trechos de 10, 15 ou 20 quadros, separados por cortes de 3, 7, 11 ou 15 quadros (`cargo xtask accept --sprint 0`).

| Medição | Resultado | Meta |
|---|---|---|
| Pulos retomados com atraso de até 1 quadro | 50 de 50 | pelo menos 95% |
| Pior atraso, para mais ou para menos | menos de 0,01 quadro | até 1 quadro |
| Pulos que retomaram no quadro errado | 0 | — |

O plano B (prévia pré-renderizada em baixa resolução) não foi necessário.

## Decisão

- **Protocolo `stream://`** (`apps/desktop/src-tauri/src/stream.rs`):
  - só serve arquivos registrados no `MediaRegistry`, cada um sob um identificador escolhido pelo Rust. O WebView nunca informa um caminho;
  - atende `Range` com resposta 206, em blocos de até 4 MiB, lendo o arquivo fora da thread da interface;
  - envia `Access-Control-Allow-Origin`, exigido para o Web Audio receber as amostras.
- **Dois `<video>` com a mesma fonte** (`apps/desktop/src/player/cutPlayer.ts`). Enquanto um toca um trecho, o outro fica pausado no primeiro quadro do trecho seguinte, já decodificado.
- **O pulo:**
  1. `requestVideoFrameCallback` avisa quando o último quadro do trecho é apresentado, e o elemento é pausado na hora. Nenhum quadro cortado chega à tela.
  2. Um quadro depois, num `requestAnimationFrame`, o outro elemento fica visível e começa a tocar.
- **Áudio:** cada elemento passa por um `GainNode` do Web Audio, com fade de 5 ms na saída e na entrada, e um ganho mestre para o volume.
- **Medição:** tempo entre o último quadro de um trecho e o segundo quadro do seguinte, menos os dois quadros ideais, usando `expectedDisplayTime` do `requestVideoFrameCallback`. O `mediaTime` do quadro retomado confirma que nenhum quadro foi pulado ou repetido.
- **Sondas no app:** com a variável `PARECEREDIT_PROBE_REPORT` definida, o app grava um relatório nesse arquivo e fecha. Com `PARECEREDIT_PROBE_MEDIA` também definida, toca a lista de teste com o player real e relata cada pulo; sem ela, abre normalmente e relata os textos do layout base que encontrou na página (critério S0-A2). Sem a primeira variável, os comandos das sondas não fazem nada.
- **Pulo adiantado também reprova:** a medição exige atraso entre −1 e +1 quadro, e confere pelo `mediaTime` que a retomada foi no quadro certo.
- **Autoplay:** a janela usa `--autoplay-policy=no-user-gesture-required`. Num editor, a reprodução começa por atalhos e por comandos vindos do Rust, que o navegador não conta como gesto do usuário.

## Alternativas consideradas

- **Um único `<video>` com `currentTime` a cada corte:** rejeitada. Cada seek congela a imagem por vários quadros enquanto decodifica a partir do keyframe anterior.
- **Protocolo `asset://` do Tauri:** rejeitada. Dá ao WebView acesso por caminho, dentro de um escopo; o `stream://` só expõe identificadores.
- **Servidor HTTP local:** rejeitada. Abre uma porta que outros processos da máquina podem acessar.
- **Media Source Extensions ou WebCodecs com Canvas:** rejeitada nesta etapa. Daria controle por quadro, ao custo de reimplementar demux, sincronismo e buffer. Fica como opção se a abordagem atual falhar com proxies longos.

## Consequências

- A medição foi feita a 60 Hz com vídeo de 30 fps, e com trechos de 0,5 s, que dão tempo ao elemento em espera para fazer o seek. Trechos de 1 ou 2 quadros, monitores de outras taxas e proxies de 2 h precisam ser medidos na Sprint 2, que entrega a prévia de cortes.
- O proxy precisa ter keyframes frequentes, para o seek do elemento em espera terminar antes do pulo. O intervalo é definido junto com o proxy, na Sprint 1.
- A sonda abre a janela do app por cerca de 30 s durante o `accept`, sem som. A janela precisa estar visível: o Chromium suspende os callbacks de quadro em janelas minimizadas.
- As sondas aumentam a superfície do app em três comandos, inertes sem a variável de ambiente. Antes do primeiro instalador (Sprint 6), devem ficar atrás de uma feature do Cargo que o build de distribuição não liga.
- A janela principal passou a ser criada em código (`open_main_window`), e não no `tauri.conf.json`, para que os dados do WebView2 fiquem em `%LOCALAPPDATA%\ParecerEdit\webview`. O `accept` confere que nada é gravado na pasta do identificador (`com.pareceredit.app`).