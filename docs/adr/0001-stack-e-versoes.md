# ADR 0001 — Stack e versões fixadas

- **Status:** aceito
- **Data:** 2026-12-09
- **Sprint:** 0

## Contexto

O `CLAUDE.md` §4 define a stack e pede que as versões sejam fixadas no primeiro uso. O produto será vendido (`DECISOES.md`, resposta 1), então toda dependência precisa de licença compatível com uso comercial.

## Decisão

| Componente | Versão | Como é fixada |
|---|---|---|
| Rust | 1.100.1 (estável, MSVC) | `rust-toolchain.toml` |
| Targets | `x86_64-pc-windows-msvc`, `wasm32-unknown-unknown` | `rust-toolchain.toml` |
| Tauri | 2.13.0 (`tauri-build` 2.8.0) | `Cargo.lock` |
| tauri-specta | `=2.0.0-rc.30` | requisito exato no `Cargo.toml` (é uma versão RC) |
| specta / specta-typescript | `=2.0.0-rc.29` / `=0.0.16` | requisito exato, iguais aos que o tauri-specta resolve |
| Node / pnpm | 26.14.0 / 12.28.0 | `packageManager` no `package.json` |
| TypeScript | 6.0.x | `~6.0` no `package.json` |
| React / Vite / Tailwind | 19.3 / 8.4 / 4.3 | `pnpm-lock.yaml` |
| Zustand / i18next / react-i18next | 5.1 / 27.2 / 18.0 | `pnpm-lock.yaml` |
| ESLint / Prettier / Vitest / Playwright | 10.16 / 3.10 / 5.1 / 1.65 | `pnpm-lock.yaml` |
| FFmpeg (desenvolvimento) | 9.1 full build (gyan.dev) | instalado no sistema; ver ADR 0007 |

- O `Cargo.lock` e o `pnpm-lock.yaml` ficam no repositório. A CI usa `--frozen-lockfile`.
- **shadcn/ui** não é uma dependência: os componentes são copiados para `apps/desktop/src/components/ui/` conforme forem necessários, sobre `@radix-ui/*`, `class-variance-authority`, `clsx` e `tailwind-merge`.
- **Licenças Rust:** `deny.toml` aceita só MIT, Apache-2.0, BSD, ISC, Zlib, Unicode-3.0, MPL-2.0, BSL-1.0, CC0-1.0, 0BSD e Unlicense. Fontes de crates: só crates.io; dependências git entram uma a uma em `allow-git`, com commit fixo.
- **Licenças npm:** `apps/desktop/scripts/check-licenses.mjs` confere as dependências de produção contra uma lista equivalente.

## Alternativas consideradas

- **TypeScript 7.0.2** (a mais recente): rejeitada por enquanto. O `typescript-eslint` 8.75 declara `typescript <6.1.0` como peer. Voltar a avaliar quando o `typescript-eslint` aceitar a 7.
- **Tauri 3 alpha:** rejeitado. É pré-lançamento e o tauri-specta o trata como experimental.
- **Canal `stable` sem número no toolchain:** rejeitado. Uma atualização do Rust poderia introduzir lints novos e quebrar o `verify` sem mudança no código.

## Consequências

- Atualizar o Rust ou uma dependência RC é uma mudança explícita, com commit próprio.
- Os bindings TypeScript dependem do formato de saída do tauri-specta. O teste `bindings_are_up_to_date` acusa qualquer mudança.