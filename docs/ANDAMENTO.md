# ParecerEdit — andamento do projeto

Atualizado em 2026-12-19. A fonte da verdade continua sendo `docs/PROGRESSO.md`; este arquivo é o resumo para ler de uma vez.

## O resultado, em poucas linhas

- **O que é:** um editor de vídeo para Windows que corta, legenda, trata o áudio e aplica efeitos sozinho, com IA que roda no próprio computador. Nada é enviado para a internet, e o vídeo original nunca é alterado.
- **Versão atual:** 2.1.0, com tag no GitHub. A página de release (o instalador para download) **não foi publicada**: ficou parada por decisão do Paulo.
- **Construção:** as 16 sprints do escopo estão concluídas (0 a 15). A Sprint 15 (faixas da sequência) passou em todos os critérios e foi aprovada no 1º ciclo de auditoria. A Sprint 14 (prévia completa da sequência) fechou com ressalva depois de 3 ciclos de auditoria, e 4 dos seus 5 critérios passam.
  - O quinto é a sincronia do som na prévia. Pela regra original, ele reprova: em cada rodada, de 17 a 34 dos 51 clipes têm pelo menos uma amostra a mais de 1 quadro da imagem.
  - Pela guarda do ADR 0028, ele passa. A guarda julga cada clipe pela mediana, que fica a até 1 quadro, com toda amostra a até 2 quadros.
  - Na Sprint 15, a guarda continuou passando. Uma tentativa de corrigir a causa que resta piorou a medida e foi revertida.
- **Instalador:** gerado neste computador a partir do `main` com a Sprint 15, que inclui as faixas da sequência e duas correções que a 2.1.0 não tem (seção "Instalador deste computador").
- **O que depende do Paulo:** o certificado de assinatura (sem ele o Windows avisa ao instalar), a chave do atualizador, o FFmpeg embutido no instalador, os modelos de rosto e de locutor, e a decisão de publicar a release.

## O que o programa já faz

| Área | O que faz |
|---|---|
| Importar | Vídeos com acento e espaço no caminho, aviso de arquivo do OneDrive que só existe na nuvem, proxies para editar leve |
| Cortes | Acha silêncios e trechos sem fala e sugere cortes. O que você ajusta à mão nunca é desfeito ao reprocessar |
| Transcrição | Transcreve em português no próprio computador (whisper.cpp), palavra por palavra. Apagar uma palavra no texto corta o vídeo |
| Legendas | Templates, animação, área segura. A prévia e a exportação usam o mesmo motor, então o que se vê é o que sai |
| Áudio | Redução de ruído da voz (DeepFilterNet), volume padronizado (loudness), receitas prontas, processamento em lote |
| Efeitos e música | Sound effects, música com ducking (abaixa sob a fala), timeline com várias faixas |
| Imagem | Reenquadramento para vertical e quadrado, zoom, cor por LUT |
| Marca | Kit de marca com vinhetas de abertura e fechamento |
| Integração | Exporta FCPXML, EDL e XML do Premiere apontando para os vídeos originais; linha de comando `ae` |
| Timeline | Edição no tempo já editado, com ímã, aparar e dividir |
| Sequência | Vários vídeos numa sequência só, de taxas de quadros diferentes, com música da sequência e exportação por segmentos |
| Prévia da sequência (Sprint 14, com ressalva) | Legendas, cor, enquadramento, voz tratada, efeitos e música da sequência tocando na prévia, clipe a clipe |

## Andamento por sprint

| Sprint | Nome | Situação |
|---|---|---|
| 0 | Fundação e provas técnicas | Concluída |
| 1 | Esqueleto ponta a ponta | Concluída |
| 2 | Análise, cortes e timeline básica | Concluída com ressalvas |
| 3 | Transcrição e edição pelo texto | Concluída |
| 4 | Legendas | Concluída |
| 5 | Áudio essencial, receitas e lote | Concluída com ressalvas |
| 6 | Estabilidade e distribuição da v1 | Concluída, versão 1.0.0 |
| 7 | Sound effects | Concluída com ressalvas |
| 8 | Música, ducking e timeline multipista | Concluída |
| 9 | Reenquadramento, zoom e cor | Concluída com ressalvas |
| 10 | Kit de marca e interoperabilidade | Concluída |
| 11 | Estabilidade da v2 | Concluída, versão 2.0.0 |
| 12 | Timeline de edição de um vídeo | Concluída |
| 13 | Sequência de vários vídeos | Concluída, versão 2.1.0 |
| 14 | Prévia completa da sequência | Concluída com ressalvas (ADR 0028) |
| 15 | Faixas da sequência | Concluída |

Cada sprint tem relatório em `docs/sprints/sprint-NN.md` e só fecha depois que um auditor independente refaz os testes e as medições. "Com ressalvas" quer dizer que um critério técnico não fechou depois de 3 ciclos de auditoria; a medição real e o critério proposto estão num ADR em `docs/adr/`.

## A Sprint 14 em detalhe

Medição de registro de 2026-12-18 (`docs/sprints/sprint-14.md`, branch `sprint/14-sequence-preview`):

| Critério | Resultado |
|---|---|
| Legendas da prévia iguais às da exportação | 0,346 % de diferença, limite 0,5 % — passa |
| Passagens entre vídeos e pulos de corte no quadro certo | 50 de 50 e 51 de 51 — passa |
| Cor e enquadramento da prévia iguais aos da exportação | 0,672 %, limite 1 % — passa |
| Voz e música a até 1 quadro da imagem | Voz 663 de 663; música 528 de 546 — **não passa** |
| Legenda animada a 30 quadros por segundo | 100 % — passa |

O que reprova é, quase sempre, o quadro logo depois do pulo de um corte. Nele, o WebView2 (o navegador embutido do Windows) só diz que o quadro apareceu entre o callback e 1 refresh (16,7 ms) depois. No começo dessa faixa a música fica a mais de 1 quadro da imagem; no fim, a menos. A medida não decide qual vale. Além disso, há poucas faltas reais: a voz fica de 34 a 42 ms adiantada em alguns quadros, quase sempre no clipe 22, e a música fica 1 quadro à frente por uns 3 quadros depois de a imagem segurar um quadro. Uma proposta de critério novo está no ADR 0027, item 13, e não foi aplicada: decide a auditoria do 3º ciclo.

A Sprint 14 também achou e corrigiu dois defeitos que estão na 2.1.0:

1. A prévia de cor podia não desenhar no app instalado (o quadro do vídeo vinha de outra origem e o navegador embutido bloqueava a leitura).
2. Uma sequência com cor em alguns clipes e não em outros não exportava.

## A Sprint 15 em detalhe

Medição de registro de 2026-12-19 (`docs/sprints/sprint-15.md`):

| Critério | Resultado |
|---|---|
| Timeline da sequência com a faixa de música: 20 clipes, 2 h, 50 trechos e 300 regiões | 60 fps, nenhum quadro lento, 50 trechos desenhados — passa |
| Música e sobreposição de cada vídeo no quadro certo da exportação | 6 de 6 no quadro exato — passa |
| Música da sequência abaixando sob a fala, sem cliques | queda de 14,8 dB (mínimo 10); cliques a −69,5 dB (limite −50) — passa |
| Gestos da faixa de música (arrastar, aparar, fades, regiões, apagar, desfazer, soltar um arquivo) | 5 de 5 testes — passa |
| A versão 2.0 continua lendo projetos sem sequência, agora com as faixas novas | 7 de 7 — passa |

O que a Sprint 15 trouxe para quem usa:
- **Faixa de música na timeline da sequência:** arrastar, aparar, fades, a profundidade de cada abaixamento, desligar o abaixamento numa fala, apagar, desfazer, e soltar um arquivo de áudio do Windows.
- **Faixas de cada vídeo na sequência:** a música e as sobreposições que você pôs num vídeo entram na prévia e na exportação da sequência, presas ao clipe dele.

## Instalador deste computador

- **Arquivo:** `dist\ParecerEdit_2.1.0-sprint15-f182141_x64-setup.exe`, na pasta do projeto, com 41,3 MB e SHA-256 `cd275fdde43c3817e185015e67d200c32162c17cc7d3704eaad0b2577dfbb37f`. A pasta `dist` fica fora do Git.
- Gerado com `cargo xtask installer` sobre o commit f182141 de `main`, com as Sprints 14 e 15. O `verify` completo desse código passou com os 11 passos (`logs/verify-s15-final.log`). Ele inclui as duas correções acima e as faixas da sequência.
- Conferido com `cargo xtask installer --check`, com exit code 0 (`logs/installer-check-s15.log`): instalou numa pasta de teste, abriu o app, importou e exportou um vídeo com a CLI instalada e desinstalou.
- O instalador anterior, da Sprint 14 (`dist\ParecerEdit_2.1.0-sprint14-4634019_x64-setup.exe`), continua na pasta.
- O número de versão dentro dele ainda é 2.1.0: a versão nova (proposta: 2.2.0) espera a decisão sobre a release.
- Ele não leva o FFmpeg embutido (bloqueio B5). O app usa o FFmpeg do `PATH` ou a pasta escolhida em Configurações.
- Ele não é assinado (bloqueio B3). O Windows mostra o aviso do SmartScreen ao abrir.
- Instalar o ParecerEdit neste computador faz o teste automático do instalador (`installer --check`) se recusar a rodar, para não substituir a instalação de verdade. Para voltar a medir, desinstale antes da próxima medição.

## Próximos passos

1. **Escopo concluído:** as Sprints 0 a 15 estão fechadas. A 14 tem ressalva (ADR 0028). A 15 foi aprovada no 1º ciclo de auditoria.
2. **Ainda aberto, da Sprint 14:** a música da prévia da sequência sai mais de 1 quadro do lugar logo depois de um pulo de corte. A tentativa da Sprint 15 piorou a medida e foi revertida (ADR 0029, "Resultado do A/B").
3. **Versão nova:** o Paulo decidiu em 2026-12-19 que fica só o código no GitHub, sem release pública e sem versão nova por enquanto (`DECISOES.md`, item 17).
4. **Antes fora do escopo, agora nas Sprints 16 e 17:** transições entre clipes (só a janela da transição é codificada de novo) e sobreposições que atravessam clipes (fatiadas por clipe, sem segunda codificação).
5. **Próximas sprints (`DECISOES.md`, item 18):** Sprint 16, transições entre clipes; Sprint 17, sobreposições que atravessam clipes e a música depois do pulo de corte na prévia.

## O que depende do Paulo

| Bloqueio | O que fazer | Impacto sem isso |
|---|---|---|
| B3 | Comprar um certificado de assinatura de código | O Windows mostra um aviso ao instalar |
| B6 | Gerar a chave do atualizador (comando em `docs/distribuicao.md`) | Cada versão nova é baixada e instalada à mão |
| B5 | Autorizar o download do FFmpeg LGPL (BtbN) para o instalador | O instalador depende do FFmpeg já instalado no computador |
| B8 | Autorizar o modelo de rosto YuNet | O reenquadramento não acha rostos sozinho |
| B10 | Autorizar uma fonte para os modelos de diarização | Sem uma cor por locutor nas legendas |
| B1, B2 | Exportar o arquivo do Figma e conferir a licença do SnowUI | A interface usa só o SnowUI; risco jurídico na venda |
| Release | Decidido em 2026-12-19: só o código no GitHub por enquanto, sem release pública (`DECISOES.md`, item 17) | O instalador continua só neste computador |
