# Bloqueios que dependem de ação humana

O agente registra aqui tudo o que não consegue resolver sozinho e segue com o resto do trabalho. Ao voltar, resolva os itens com status `ABERTO` e avise na sessão (ou reenvie o `/goal`) para o agente retomar o que dependia deles.

| ID | Data | Sprint | O que está bloqueado | O que foi tentado | O que você precisa fazer | Impacto | Status |
|---|---|---|---|---|---|---|---|
| B1 | 2026-12-09 | Fase 0 | Arquivo Figma "MCP Apps for Claude (Community)", citado como parte da identidade visual | Sem conector do Figma na sessão; a pasta `Documents\02_PROJETOS_CLAUDE\identidade visual` só contém o SnowUI (105 PDFs, 1 PNG) | Exportar esse arquivo do Figma (PDF, PNG ou tokens) para a mesma pasta | A interface usa só o SnowUI como referência | ABERTO |
| B2 | 2026-12-09 | Fase 0 | Licença do SnowUI Design System para uso em produto vendido | Não conferida: a página do Figma exige login | Conferir a licença na página do arquivo no Figma Community e informar | Pendência em `THIRD_PARTY.md`; risco jurídico na venda | ABERTO |
| B3 | 2026-12-09 | 6 | Assinatura de código do instalador para Windows | Depende de certificado pago (ESPECIFICACAO §14) | Comprar um certificado de assinatura de código | Sem ele, o SmartScreen mostra aviso ao instalar | ABERTO |
| B4 | 2026-12-10 | 5 | Download do modelo DeepFilterNet (DeepFilterNet3, MIT/Apache-2.0, repositório oficial `Rikorose/DeepFilterNet`, fonte da lista da §15), para a redução de ruído da cadeia de voz (S5-A2) | Nada baixado: a regra da sessão só permite baixar modelo com autorização do usuário (a Silero teve o mesmo tratamento na Sprint 2) | Autorizar o download na sessão | Sem ele, S5-A2 não pode ser medido; o resto da cadeia de áudio, receitas, lote e presets segue | RESOLVIDO (2026-12-10: autorizado; modelo embutido, ADR 0015) |
