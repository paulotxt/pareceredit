# ADR 0015 — Decisões da Sprint 5 (áudio essencial, receitas e lote)

- **Status:** aceito
- **Data:** 2026-12-10
- **Sprint:** 5

## Contexto

A Sprint 5 traz a cadeia de áudio da voz (§9.5), com redução de ruído pelo DeepFilterNet, presets, receitas, lote e presets de exportação. O usuário autorizou em 2026-12-10 o download do modelo DeepFilterNet3 do repositório oficial `Rikorose/DeepFilterNet` (fonte da §15), o que fechou o bloqueio B4.

## Decisão

### Redução de ruído

1. **Modelo DeepFilterNet3, embutido no binário.** Os quatro arquivos de `models/DeepFilterNet3_onnx.tar.gz` do commit `978576aa8400552a4ce9730838c635aa30db5e61` (tag v0.5.6) ficam em `crates/ae-audio/models/deepfilternet3/`, versionados como o Silero (ADR 0011): `enc.onnx`, `erb_dec.onnx`, `df_dec.onnx` e `config.ini`, 8,6 MB ao todo. SHA-256 do arquivo de origem: `c94d91f70911001c946e0fabb4aa9adc37045f45a03b56008cb0c8244cb63616`; os dos arquivos extraídos estão em `SHA256SUMS`. Licença: MIT ou Apache-2.0, que o README do repositório declara para todo o conteúdo dele. Extraídos, os arquivos dispensam `flate2`, `tar` e `rust-ini`; um teste confere que as constantes do código são as do `config.ini`.
2. **Inferência portada para o tract 0.23.** O `deep_filter` 0.5.6 fixa o tract 0.19, que tem a vulnerabilidade RUSTSEC-2026-0217 (leitura fora dos limites no leitor de tensores NNEF; corrigida a partir da 0.21.16). O `ae-analysis` já usa o tract 0.23.11, corrigido. `crates/ae-audio/src/denoise.rs` porta `libDF/src/tract.rs` para o tract 0.23, para um canal e sem o pós-filtro; o `deep_filter` continua como dependência git com commit fixo, sem features, só pela parte de processamento de sinal (STFT, atributos ERB, máscaras). Resultado: uma versão de cada crate do tract, `cargo deny` limpo com `allow-git` restrito a `https://github.com/Rikorose/DeepFilterNet`.
3. **Conferência do porte contra o original:** mesma entrada (`fala-ruido-snr10.mp4`, 48 kHz mono, com passa-altas de 80 Hz), limite de 20 dB e limiares padrão. Diferença máxima entre as amostras: 1,2 × 10⁻⁷ (tolerância fixada antes: 10⁻⁴). Velocidade no perfil de desenvolvimento: 9,4 vezes o tempo real (44 s em 4,7 s, uma thread, i5-12400F); no perfil release, o original fez 14,5 vezes.
4. **Sem o atalho de silêncio do original.** Para um bloco de silêncio digital, o `libDF` devolve zeros sem avançar a STFT nem os buffers. O que vinha logo antes do silêncio saía depois dele, e o fim de um arquivo, completado com zeros, se perdia. Aqui todo bloco passa pelo modelo (os atributos usam log com piso, sem NaN). Teste: `silence_in_the_middle_keeps_the_timing`.
5. **Limite de atenuação de 0 dB devolve a entrada com o mesmo atraso** dos outros limites (o original a devolvia sem atraso), sintetizando o espectro sem processar.
6. **Limiares de SNR local padrão do modelo** (−10, 30 e 20 dB). Numa varredura de limiares com limite de 25 dB, nenhum conjunto reduziu a perda de nível da fala (abaixo).

### Medição do S5-A2

7. **Regra, fixada antes de escolher parâmetros:**
   - **onde:** logo depois do passa-altas de 80 Hz e do DeepFilterNet, antes de EQ, compressor e normalização (que mudam o nível de propósito);
   - **fixture:** `fala-ruido-snr10.mp4`, com o gabarito de palavras do `manifest.json`;
   - **piso de ruído:** RMS dos trechos sem fala, entre as palavras, com 150 ms de margem de cada lado, pausas de pelo menos 400 ms;
   - **loudness da fala:** loudness K-weighted (BS.1770, sem gating) só dos trechos das palavras;
   - **referência:** a entrada do estágio (o sinal só com o passa-altas). A fonte limpa daria uma perda maior, porque a referência com ruído também carrega o ruído que o modelo tira (frase invertida: corrigida no item 37);
   - **intensidade:** a padrão do produto.
8. **Medições do DeepFilterNet3 com essa regra:**

   | Limite de atenuação | Piso de ruído | Loudness da fala |
   |---|---|---|
   | 15 dB | −14,9 dB | −0,99 LU |
   | 20 dB | −19,8 dB | −1,03 LU |
   | 25 dB | −24,4 dB | −1,05 LU |
   | 30 dB | −28,5 dB | −1,06 LU |
   | sem limite | −34,5 dB | −1,06 LU |

   Nenhum limite cumpre as duas metades do critério (piso ≥ 15 dB e fala ≤ 1 dB).
9. **Causa (retirada; ver item 37):** a frase a seguir não vale como perda de energia da fala. Fica só como estatística por banda e por quadro. O texto original era: o modelo abaixa a fala de forma uniforme, mesmo sem ruído. Na fixture limpa (`fala-base.mp4`), a saída perde de 1,0 a 1,7 dB em todas as bandas de 80 Hz a 8 kHz; por quadro de fala, a mediana é −0,98 dB e o percentil 25 é −1,35 dB. A máscara de ganhos ERB do modelo não chega a 1 nessa voz sintética, e os limiares de SNR local não mudam isso. É uma característica do modelo, não do porte (o original dá os mesmos números).
10. **Sem compensação de ganho no estágio.** Um ganho de reposição medido logo depois da redução de ruído faria a metade da fala passar sempre, até com fala destruída. A normalização em duas passagens da cadeia já devolve o nível ao alvo do preset (S5-A1).

### Cadeia da voz

11. **Passa-altas e DeepFilterNet na linha do tempo da fonte, com cache; o resto depois dos cortes.** A §4 põe a cadeia da voz depois dos cortes. EQ, compressor, normalização e limitador seguem essa ordem: entram no grafo da exportação depois do `concat` dos trechos. O passa-altas (80 Hz, 2 polos, do FFmpeg) e o DeepFilterNet rodam uma vez por fonte, sobre o áudio inteiro, e o resultado fica em `%LOCALAPPDATA%\ParecerEdit\cache\voice\` como WAV mono de 48 kHz em float de 32 bits. A chave é o hash da fonte, a faixa, o filtro, o limite, o modelo e a versão do preparo. Um corte novo não roda o modelo de novo, e a prévia vai usar o mesmo arquivo. Diferença para a §4: perto de uma junção, o modelo ouviu também o trecho cortado (o contexto dele é de dezenas de ms), e o fade de 10 ms da junção cobre isso.
12. **Voz mono, copiada para os dois canais com `pan=stereo|c0=c0|c1=c0`.** É explícito, para que a medição e a exportação vejam o mesmo som. Um som mono medido como mono fica 3 LU abaixo do mesmo som em dois canais (medido: −23,4 contra −20,4 LUFS na fixture com ruído).
13. **O limiar do compressor acompanha a voz:** fica alguns dB acima do loudness integrado da voz preparada, conforme o preset. Uma gravação baixa e uma alta são comprimidas do mesmo jeito.
14. **Normalização em duas passagens, com até três correções.** O grafo só de áudio (os mesmos cortes, fades, ganhos de respiração, EQ e compressor, sem a imagem) é medido com `ebur128`; o ganho linear vai ao alvo. Depois, o mesmo grafo com o ganho e o limitador é medido de novo, e o ganho é corrigido enquanto faltar mais de 0,1 LU (até três vezes): o limitador tira loudness de um som com muitos picos. Sem nada mensurável (silêncio), não há ganho nem conferência de loudness. O ganho fica entre −30 e +30 dB.
15. **Limitador de true peak:** `alimiter` sobre o som em 192 kHz (quatro vezes), teto de −1,5 dBFS, `level=false` (sem o nivelamento automático, que é ligado por padrão e desfaria a normalização) e `latency=true` (sem o atraso do look-ahead). A margem de 0,5 dB para o critério cobre o codificador AAC. Medido depois do AAC, nas três fixtures de fala com o preset Podcast: −16,0 LUFS e −1,5 dBTP.
16. **Presets, todos leves** (EQ de no máximo 2 dB por banda; compressor de 1,5:1 a 3:1, só nas sílabas mais fortes):

    | Preset | EQ | Compressor | Alvo |
    |---|---|---|---|
    | Voz natural (padrão) | −1 dB em 250 Hz, +1 dB em 4 kHz | 1,5:1, 6 dB acima da voz | −16 LUFS |
    | Podcast | −2 dB em 300 Hz, +2 dB em 3,5 kHz, +1 dB acima de 10 kHz | 3:1, 2 dB acima | −16 LUFS |
    | Entrevista | −1,5 dB em 300 Hz, +2 dB em 3 kHz | 2:1, 4 dB acima | −16 LUFS |
    | Institucional | −1 dB em 250 Hz, +1,5 dB em 3 kHz, +1 dB acima de 10 kHz | 2:1, 4 dB acima | −16 LUFS |
    | Cinematográfico | +2 dB abaixo de 120 Hz, −1 dB em 400 Hz, +1 dB em 5 kHz | 1,5:1, 8 dB acima | −18 LUFS |

    O alvo de redes sociais (−14 LUFS, §9.5) substitui o do preset: é um campo da cadeia, que os presets de exportação e as receitas preenchem. O Cinematográfico mira −18 LUFS para guardar mais dinâmica, ainda dentro do que as plataformas normalizam.
17. **Redução de ruído padrão: limite de 20 dB.** O original não tem limite (remove tudo o que consegue). Com 20 dB fica um pouco do ambiente, e a voz não soa recortada dele. É o "leve por padrão" da §9.5 aplicado ao ruído. A perda de nível da fala é a mesma em qualquer limite (item 8), então o limite não muda a metade da fala do S5-A2.
18. **A cadeia é uma operação `AudioChain` manual e fixada**, uma por mídia, gravada e desfeita como comando (`audio.chain`, `audio.off`). O reprocessamento não a substitui.
19. **Alinhamento conferido por teste:** uma fonte cujo áudio começa 0,2 s depois da imagem é exportada com e sem a cadeia. A correlação cruzada dá até 2 amostras (42 µs), o atraso de grupo dos filtros de fase mínima. O look-ahead do limitador sem compensação daria 48 amostras; o início atrasado do áudio, 9600. A voz preparada com e sem o DeepFilterNet tem o mesmo comprimento e atraso 0.
20. **Tamanho do cache:** 11,5 MB por minuto de voz (float de 32 bits); 1,4 GB para 2 horas. A Sprint 6 revê isso com o perfil de memória e disco.

### Presets de exportação

21. **Tamanho pelo lado menor:** 1080p, 4K e Teste rápido limitam o lado menor (1080, 2160, 540 pixels), para fontes horizontais e verticais, sem nunca ampliar. Original mantém o tamanho da fonte, já em pé. Teste rápido usa qualidade constante 28 (os outros, 20).
22. **Vertical 1080×1920 com o centro da imagem:** a imagem é escalada até cobrir o quadro e o meio é mantido (`force_original_aspect_ratio=increase` e `crop`). Uma fonte menor é ampliada, porque as plataformas pedem esse tamanho exato. O enquadramento que segue o rosto é o reenquadramento da v2 e vai substituir o centro fixo.
23. **FPS escolhido** substitui o da fonte (até 120 quadros por segundo); fora da faixa, a exportação recusa com uma mensagem. **Bitrate** é uma alternativa à qualidade constante: média escolhida, picos até 1,5 vez a média e buffer de 2 vezes a média, em todos os codificadores. A pasta de destino é de quem chama, a CLI ou o app.
24. **O alvo de −14 LUFS não pertence ao preset de exportação:** fica na cadeia da voz (item 16). Assim, um vídeo vertical que não é para redes sociais não muda de volume, e uma receita junta os dois.

### Receitas e lote

25. **O pipeline sem interação fica num crate próprio, `ae-batch`**, que a CLI (`process`, `batch`) e o app chamam. O pipeline: faixa de voz, análises, transcrição, cortes com todas as sugestões aceitas, legendas, cadeia da voz e exportação. Antes ele estava no `main.rs` da CLI, com `anyhow`. Agora usa erros tipados, e a saída JSON do `ae process` ficou igual, com as mesmas chaves.
26. **Receita = passos + ajustes de exportação, num arquivo JSON por receita** em `%APPDATA%\ParecerEdit\recipes\`, ao lado das fontes importadas: é configuração do usuário, não cache. O arquivo tem versão de formato. Uma versão mais nova é recusada com mensagem, e um arquivo ilegível é listado como erro sem esconder as outras receitas. O nome tem de 1 a 60 caracteres, e os caracteres proibidos em nomes de arquivo do Windows viram `_`. Salvar por cima de uma receita existente exige confirmação (`--replace` na CLI), e uma receita sem nenhum passo é recusada. O template de legendas vai inteiro na receita, então um template editado também serve.
27. **O lote guarda as edições num projeto** `<receita> - lote.autoedit` dentro da pasta de destino. Ele pode ser aberto para ajustar um arquivo e exportar de novo, e uma nova execução o reaproveita: o que está no cache não roda de novo. Cada exportação se chama `<arquivo> - <receita>.mp4`. Os arquivos que já estão na pasta de destino ficam fora, para que a segunda execução não edite as exportações da primeira. O relatório vai para `<receita> - relatório.json`, com situação, saída, erro, duração, codificador e tempo de cada arquivo. Destino padrão na CLI: `editados\` ao lado da primeira entrada.
28. **A falha de um arquivo não para os outros:** o erro dele, com a cadeia de causas, vai para o relatório, e o lote segue. Um lote cancelado marca o que não terminou como cancelado. A CLI sai com código diferente de zero quando algum arquivo falha, depois de imprimir o relatório inteiro.
29. **Arquivo truncado é detectado na entrada do lote:** a primeira faixa de áudio é decodificada até o fim (só áudio, segundos) e comparada com a duração declarada, com tolerância de 1 s. Um MP4 com o índice no começo e os dados cortados passa no ffprobe com a duração cheia. Sem essa conferência, ele seria editado como se fosse silêncio depois do corte, e falharia com "os cortes removem tudo". Agora a mensagem é "only 0.6 s of its 44.3 s can be read".
30. **Medido** (CLI, receita com cortes equilibrados, Podcast e 1080p; pasta com as 3 fixtures de fala copiadas e uma cópia truncada da `fala-base`): 3 exportações validadas, e a truncada falhou sozinha com a mensagem acima. 16,5 s no total, com análises e DeepFilterNet. Na segunda execução, cerca de 3 s por arquivo.

### Prévia, medidor e app

31. **A prévia da voz tratada é renderizada uma vez, na timeline da fonte, e não depende dos cortes.** O arquivo vai para o cache `voice-preview`, com a chave formada pelo caminho da voz preparada e pelo JSON da cadeia. Entram as etapas que não dependem dos cortes (HPF, DeepFilterNet, EQ, compressor) e o ganho e o limitador da exportação. O ganho é medido na fonte inteira, não no resultado cortado, então um corte novo não renderiza nada de novo. A exportação continua sendo a autoridade: mede o resultado cortado e confere ±0,5 LU. A prévia sai em AAC 128k mono com **um canal da exportação estéreo, não um downmix**: o downmix do FFmpeg de dois canais iguais fica 3 dB mais alto. Medido no teste `the_preview_reaches_the_target_and_keeps_the_length`: Podcast a −16 ±1 LUFS, mesma duração da fonte (±50 ms). Com downmix, a mesma prévia dava −13,0.
32. **O medidor lê curvas de loudness momentânea a cada 100 ms**, uma antes e uma depois. As curvas vêm do `ebur128` com `dualmono` sobre blocos de 4800 amostras, gravadas com a prévia. O painel mostra o valor no playhead num `requestAnimationFrame`, sem render do React. Os integrados de antes e depois saem das próprias curvas, com o gating da BS.1770 (blocos sem sobreposição). Esses números servem só para exibição.
33. **O bypass não interrompe a reprodução:** o player toca a picture do proxy e um `<audio>` com a voz tratada, que segue o vídeo. O `<audio>` acompanha play, pause e seeking, inclusive os pulos de corte. A deriva é corrigida pela velocidade, não por seek: o seek era ouvido como uma falha e, com a máquina carregada, gerava eventos `waiting` (2 de 3 execuções do `verify` completo). A cada quadro, o player calcula a média da deriva dos últimos 10 quadros. Se ela passa de 15 ms, a voz toca até 5% mais rápida ou mais lenta. Só uma deriva acima de 250 ms usa seek. A voz começa cerca de 50 ms atrasada, por causa da partida do elemento de áudio, e alcança o vídeo em cerca de 1 s. Os dois elementos tocam sempre, e o bypass só troca qual deles está mudo. Medido no Playwright `audio-bypass.spec.ts` (S5-A4): duas trocas durante a reprodução, 118 amostras em 1,95 s, 0 pausas, 0 eventos `pause`/`waiting`/`seeking`/`stalled`, mídia avançou 1,95 s, maior passo 17 ms, deriva máxima 67 ms. Com a correção pela velocidade, em 4 execuções seguidas: 0 seeks da voz e 0 eventos, deriva média de −10 a −31 ms e máxima de 54 a 72 ms.
34. **Uma tarefa de prévia por mídia:** uma cadeia nova cancela a renderização da anterior. O DeepFilterNet ocupa 70% da barra, e o resultado fica no cache para a exportação e para outras cadeias com a mesma redução. O evento `AudioPreview` avisa o painel quando a prévia está pronta.
35. **A exportação do app usa `ae_batch::export_edits`**, a mesma função da CLI e do lote, e por isso agora aplica a cadeia de voz. As edições são lidas no momento do pedido. Exportar abre um diálogo com formato, taxa de quadros e qualidade constante ou bitrate. A última escolha fica no `localStorage` da interface, porque é preferência de interface e não do projeto.
36. **As receitas do app ficam na mesma pasta da CLI.** O lote roda como uma tarefa, com um evento por arquivo terminado. A transcrição usa o modelo escolhido nas configurações, como no editor. Excluir uma receita pede um segundo clique.

### Correção da medição do S5-A2

37. **Os −1,03 LU do S5-A2 são quase todos o ruído removido, não perda de fala; critério proposto.** A medição do aceite (`cargo xtask accept --sprint 5`) aplicou a mesma regra do item 7 às duas fixtures. A ruidosa é a `fala-base.mp4` mais ruído branco, amostra a amostra (`with_noise` em `xtask/src/fixtures.rs`). Loudness K-weighted das 75 palavras:

    | Sinal | Loudness das palavras |
    |---|---|
    | Fala limpa depois do passa-altas | −22,544 dB |
    | Fala ruidosa depois do passa-altas (entrada do estágio) | −21,742 dB |
    | Fala ruidosa depois do DeepFilterNet (saída do estágio) | −22,772 dB |

    - **Decomposição:** os −1,03 LU da regra do item 7 somam dois efeitos. O primeiro, +0,80 LU, é o ruído que estava dentro das palavras e que o modelo tira. O segundo, −0,23 LU, é a mudança da própria fala. Na fixture limpa, o estágio muda as palavras em −0,25 LU.
    - **O que estava errado:** a frase do item 7 sobre a fonte limpa está invertida. O item 9 também está errado no agregado: a perda de cerca de 1 dB, medida por banda e pela mediana por quadro, não aparece no loudness K-weighted das palavras, que é o que o critério mede. A regra do item 7 conta a remoção do ruído como mudança da fala, e o critério fala da fala.
    - **Alternativa adotada:** nada muda no produto. A métrica com a regra do item 7 continua no relatório como foi medida: −1,03 LU, reprovada. O critério não é afrouxado.
    - **Critério proposto:** medir a mudança da fala contra a fala limpa de que a fixture ruidosa foi feita, com o mesmo estágio, as mesmas palavras e o limite de ±1 dB (métrica `S5-A2-speech-vs-clean`). Medido: −0,23 LU. A métrica reprova se o modelo abaixar ou danificar a fala. Ela só existe porque a fixture é sintética. Com gravação real não há fala limpa de referência, e vale o piso de ruído mais a audição.
    - **Limite da métrica proposta (auditoria da sprint):** ela compara loudness, não forma de onda. O que sobra do ruído e a distorção ficam em cerca de −40 dB dentro das palavras e somam uns +0,08 dB à saída. O ganho da saída contra a fala limpa, por mínimos quadrados, dá −0,31 dB na fixture ruidosa e −0,37 dB na limpa. A mudança real da fala fica perto de −0,31 dB, não −0,23, e continua dentro de ±1 dB. Esse ganho de −0,37 dB na fixture limpa contradiz o "1,0 a 1,7 dB em todas as bandas" do item 9 como perda de energia, e por isso aquela frase foi retirada.

## Alternativas consideradas

- **Dependência `deep_filter` com a feature `tract` (tract 0.19):** funciona e foi a prova inicial, mas traz a RUSTSEC-2026-0217 e uma segunda linha do tract, congelada desde 2023. Exigiria uma exceção de vulnerabilidade no `cargo deny`.
- **ONNX Runtime (`ort`):** exigiria a DLL do ONNX Runtime, de fonte fora da §15 (como no ADR 0011).
- **Compensar o nível da fala depois da redução de ruído:** rejeitada (item 10).
- **Cadeia inteira antes dos cortes, na linha do tempo da fonte:** mais simples de cachear, mas o compressor e a normalização veriam o áudio cortado fora. A normalização mediria o que não vai para a exportação.
- **`loudnorm` do FFmpeg:** no modo dinâmico, muda o ganho ao longo do tempo, e a §9.5 pede normalização linear. No modo linear, cai para o dinâmico quando o pico não cabe. A medição com `ebur128` mais o ganho fixo deixa a regra explícita.
- **Medir em mono:** daria 3 LU de erro (item 12).

## Consequências

- O binário cresce cerca de 8,6 MB com os pesos do modelo.
- A redução de ruído custa cerca de 0,1 s por segundo de áudio no perfil de desenvolvimento, numa thread.
- O S5-A2, pela regra do item 7, não fecha na metade da fala por 0,03 LU. Os 0,80 LU de ruído removido entram como perda (item 37). Pelo critério proposto, contra a fala limpa, a mudança é de −0,23 LU. Ressalva no relatório da sprint.
- Cada exportação com a cadeia faz de duas a cinco passagens só de áudio antes de codificar: segundos para minutos de áudio.
