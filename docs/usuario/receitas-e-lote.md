# Receitas e lote

## Receitas

Uma **receita** guarda um jeito de editar:

- intensidade dos cortes;
- se transcreve, e com qual modelo;
- template de legenda;
- perfil de áudio;
- opções de exportação.

Crie, edite e apague receitas em **Receitas**.

## Lote

Em **Receitas**, escolha uma receita, os arquivos ou pastas e a pasta de destino, e clique para processar. O lote roda sem perguntar nada:

- cada arquivo é importado, editado pela receita, exportado e conferido;
- um arquivo com problema (cortado, danificado, sem áudio) falha sozinho, com a explicação, e os outros seguem;
- arquivos com o mesmo nome em pastas diferentes recebem `(2)`, `(3)` no nome de saída;
- o lote pode ser cancelado, e o relatório diz o que ficou pronto.

Na pasta de destino ficam:

- os vídeos;
- o relatório (`<receita> - relatório.json`);
- um projeto `<receita> - lote.autoedit`, que pode ser aberto para ajustar um arquivo e exportar de novo.

## Pela linha de comando

```powershell
ae recipes list
ae batch "C:\Vídeos\aulas" --recipe "Podcast" --output "C:\Vídeos\aulas\editados"
```

### Outros comandos da Sprint 10

```powershell
ae interchange "C:\Vídeos\aula.autoedit" edl "C:\Vídeos\para o editor"
ae captions-video "C:\Vídeos\aula.autoedit" "C:\Vídeos\legendas" --export-preset 1080p
ae sync-audio "C:\Vídeos\aula.autoedit" 1 "C:\Vídeos\lapela.wav"
ae brands
ae brand apply "C:\Vídeos\aula.autoedit" 1 cliente-acao
```

- `interchange` grava os cortes de cada vídeo do projeto em `fcpxml`, `edl` ou `premiere`.
- `captions-video` grava as legendas sozinhas, com transparência, de cada vídeo que tem legendas.
- `sync-audio` sincroniza um som gravado à parte com o vídeo de número indicado (`ae list` mostra os números). `--off` volta ao som da câmera.
- `brands` lista os kits de marca, e `brand apply` ou `brand remove` aplica ou tira um kit.
