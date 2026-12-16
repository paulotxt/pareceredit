# RELATÓRIO FINAL — AutoEdit Studio (ParecerEdit) 2.0.0

O escopo da Fase 0 foi v1 + v2, Sprints 0 a 11. As 12 sprints estão como CONCLUÍDA ou CONCLUÍDA COM RESSALVAS em `docs/PROGRESSO.md`. Cada uma tem relatório em `docs/sprints/` e veredito APROVADA ou APROVADA COM RESSALVAS do `auditor-de-sprint`. O branch `main` contém o merge da Sprint 11 e as tags `sprint-11` e `v2.0.0`.

## Sprints

| Sprint | Nome | Status | Auditor | Relatório | Tag |
|---|---|---|---|---|---|
| 0 | Fundação e provas técnicas | CONCLUÍDA | APROVADA (2ª auditoria) | [sprint-00.md](sprint-00.md) | sprint-00 |
| 1 | Esqueleto ponta a ponta | CONCLUÍDA | APROVADA (3ª auditoria) | [sprint-01.md](sprint-01.md) | sprint-01 |
| 2 | Análise, cortes e timeline básica | CONCLUÍDA COM RESSALVAS | APROVADA COM RESSALVAS (1ª auditoria concluída) | [sprint-02.md](sprint-02.md) | sprint-02 |
| 3 | Transcrição e edição pelo texto | CONCLUÍDA | APROVADA (2ª auditoria) | [sprint-03.md](sprint-03.md) | sprint-03 |
| 4 | Legendas | CONCLUÍDA | APROVADA (1ª auditoria) | [sprint-04.md](sprint-04.md) | sprint-04 |
| 5 | Áudio essencial, receitas e lote | CONCLUÍDA COM RESSALVAS | APROVADA COM RESSALVAS (1ª auditoria) | [sprint-05.md](sprint-05.md) | sprint-05 |
| 6 | Estabilidade e distribuição da v1 | CONCLUÍDA | APROVADA (2ª auditoria) | [sprint-06.md](sprint-06.md) | sprint-06, v1.0.0 |
| 7 | Sound effects (v2) | CONCLUÍDA COM RESSALVAS | APROVADA COM RESSALVAS (conferida pela auditoria da Sprint 11, ADR 0023); o 3º ciclo da Sprint 7 reprovou só por C4, corrigido depois (ADR 0018) | [sprint-07.md](sprint-07.md) | sprint-07 |
| 8 | Música, ducking e timeline multipista (v2) | CONCLUÍDA | APROVADA (3ª auditoria) | [sprint-08.md](sprint-08.md) | sprint-08 |
| 9 | Reenquadramento, zoom e cor (v2) | CONCLUÍDA COM RESSALVAS | APROVADA COM RESSALVAS (3ª auditoria) | [sprint-09.md](sprint-09.md) | sprint-09 |
| 10 | Kit de marca e interoperabilidade (v2) | CONCLUÍDA | APROVADA (2ª auditoria) | [sprint-10.md](sprint-10.md) | sprint-10 |
| 11 | Estabilidade da v2 e release 2.0 | CONCLUÍDA | APROVADA (2ª auditoria) | [sprint-11.md](sprint-11.md) | sprint-11, v2.0.0 |

## Bloqueios humanos pendentes

Estão em `docs/BLOQUEIOS.md` e `docs/v1-pendencias.md`. Nenhum impede o app de rodar. Cada um limita uma parte da entrega.

| ID | O que falta | O que a pessoa precisa fazer | Impacto enquanto estiver aberto |
|---|---|---|---|
| B1 | Arquivo Figma "MCP Apps for Claude", citado como parte da identidade visual | Exportá-lo do Figma (PDF, PNG ou tokens) para a pasta de referências | A interface usa só o SnowUI como referência |
| B2 | Licença do SnowUI Design System para um produto vendido | Conferir a licença no Figma Community e informar | Risco jurídico na venda; pendência em `THIRD_PARTY.md` |
| B3 | Certificado de assinatura de código do Windows | Comprar o certificado | O SmartScreen mostra um aviso ao instalar |
| B5 | FFmpeg LGPL (BtbN/FFmpeg-Builds) dentro do instalador | Autorizar o download, conferido pelo `checksums.sha256` da release | O instalador não leva FFmpeg; o app usa o do `PATH` ou a pasta escolhida em Configurações |
| B6 | Chave de assinatura do atualizador (minisign do Tauri) | Gerar a chave como em `docs/distribuicao.md` e guardá-la fora do repositório | Sem atualização automática: cada versão é instalada à mão |
| B8 | Modelo de rosto YuNet (opencv_zoo, MIT) | Autorizar o download, conferido por SHA-256 | O reenquadramento é manual ou central e não segue o rosto; o S9-A1 com amostras reais não foi medido |
| B10 | Modelos de diarização | Autorizar uma fonte e o download | Sem cor de legenda por locutor |
| P03 | Restos no primeiro computador (`C:\dev\pvk` e dados de execuções antigas do accept) | Apagar à mão, se quiser | Só espaço em disco |
| P07 | O app não foi usado à mão; arrastar, diálogos e atalhos têm só testes de componente e de Playwright | Usar o app e relatar o que estranhar | Defeitos de uso real podem existir |
| P25 | Métrica com amostras reais não rodou no segundo computador | Rodar `cargo xtask accept --sprint 3` lá, com os vídeos reais | A precisão da transcrição em vídeos reais só foi medida em uma máquina |
| P28 | Metas de desempenho medidas em um computador só | Rodar o `accept` em outra máquina | Os números valem para esta máquina |
| P35 | Aceitar ou recusar o critério proposto para o S5-A2 (fala medida contra a fala limpa, ADR 0015, item 37) | Decidir | Enquanto isso, o S5-A2-speech fica com ressalva |

Resolvidos ao longo do projeto: B4 (DeepFilterNet), B7, B9 e B13 (teto de quadros da máquina), B11 e B12 (espaço em disco).

## Ressalvas

Nenhum critério foi afrouxado em silêncio. Cada ressalva tem ADR, e as métricas reprovadas foram medidas de novo na regressão da Sprint 11 (`docs/sprints/sprint-11-metricas.json`).

- **Sprint 2 (ADR 0012):** o S2-A7 usa o limiar de 58 quadros por segundo na timeline, no lugar dos 60 do critério (medido de 59,8 a 60,0). Dois desvios registrados com medição (itens 13 e 15).
- **Sprint 5 (ADR 0015, item 37):** a fala do S5-A2 mede −1,03 LU pela regra original, contra a meta de ±1,0 LU. A causa é que a regra conta como perda de fala o ruído que o DeepFilterNet tira. Contra a fala limpa, dá −0,23 LU. A decisão é do usuário (P35).
- **Sprint 7 (ADR 0018):** o 3º e último ciclo de auditoria reprovou só por documentação de processo, corrigida depois. A auditoria da Sprint 11 conferiu essa correção e confirmou o veredito APROVADA COM RESSALVAS (ADR 0023, item 9).
- **Sprint 9 (ADR 0020):** a imagem colorida do S9-A3 dá 1,22 % contra 1,0 %, por uma segunda reamostragem do croma 4:2:0. A fala, o HLG e a paridade do shader passam. O S9-A1 com amostras reais espera o modelo de rosto (B8).
- **Sprint 11 (ADR 0023):** na regressão, três métricas reprovaram com a ressalva fixada antes de medir, cada uma com a condição cumprida na mesma rodada:
  - S5-A2-speech, −1,030 LU;
  - S8-A3, 56,865 fps, com a página vazia a 56,37 fps logo antes;
  - S9-A3-picture, 1,220 %.
- **Desempenho:** as timelines a 60 fps dependem de a máquina estar livre. Com outros programas abertos, até uma página vazia fica abaixo de 58 fps (B7, B9 e B13).
- **Escopo sem código:** diarização (B10) e reenquadramento que segue o rosto (B8). Nenhum controle aparece para eles: o produto não tem botão decorativo.

## Comandos

Todos na pasta do projeto, `C:\dev\pareceredit`, num PowerShell. A primeira vez numa máquina nova segue `docs/CONTINUAR-EM-OUTRO-PC.md`.

Preparar e conferir o ambiente:

```powershell
cargo xtask doctor
```

```powershell
pnpm -C apps/desktop install
```

```powershell
cargo xtask fixtures
```

Rodar o app em modo de desenvolvimento:

```powershell
pnpm -C apps/desktop tauri dev
```

Usar a linha de comando (ajuda dos subcomandos `import`, `process`, `brand`, `interchange` e outros):

```powershell
cargo run -p ae-cli -- --help
```

Testar:

```powershell
cargo xtask verify --quick
```

```powershell
cargo xtask verify
```

```powershell
cargo xtask accept --sprint 11
```

O `verify` completo leva alguns minutos. O `accept --sprint 11` leva horas, porque mede de novo as Sprints 1 a 10. Feche os programas pesados antes dos dois, por causa das medidas de 60 fps.

Gerar, conferir e instalar o instalador:

```powershell
cargo xtask installer
```

```powershell
cargo xtask installer --check
```

```powershell
.\target\release\bundle\nsis\ParecerEdit_2.0.0_x64-setup.exe
```

O `--check` instala numa pasta de `target/`, abre o app, importa e exporta com a CLI instalada e desinstala. Ele se recusa a rodar se o ParecerEdit já estiver instalado. O último comando instala o app de verdade. Sem o certificado (B3), o SmartScreen mostra um aviso. Sem o B5, o FFmpeg tem de estar no `PATH` ou ser escolhido em Configurações.

O guia do usuário está em `docs/usuario/README.md`, e as novidades da 2.0 em `docs/usuario/novidades-2.0.md`.
