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
