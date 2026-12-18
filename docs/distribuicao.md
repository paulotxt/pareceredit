# Distribuição

Como gerar, conferir e publicar uma versão do ParecerEdit. As decisões estão no ADR 0016 (itens 15 e 16).

## Gerar e conferir o instalador

```powershell
cargo xtask installer          # gera target/release/bundle/nsis/ParecerEdit_<versão>_x64-setup.exe
cargo xtask installer --check  # instala em target/, abre o app, importa e exporta com a CLI instalada e desinstala
```

O `--check` se recusa a rodar se o ParecerEdit já estiver instalado na máquina, para não substituir a instalação de verdade.

O instalador leva o app e a CLI (`ae.exe`). Enquanto o bloqueio B5 estiver aberto, não leva FFmpeg: o app e a CLI usam o do `PATH`, ou a pasta escolhida em Configurações.

## Chave do atualizador (uma vez)

O atualizador só aceita versões assinadas com a chave do projeto. A chave privada e a senha nunca entram no repositório.

1. Gere o par de chaves:

   ```powershell
   pnpm -C apps/desktop tauri signer generate -w $env:USERPROFILE\.tauri\pareceredit-updater.key
   ```

2. Guarde a chave privada e a senha num lugar seguro, com cópia de segurança. Perder a chave impede que as instalações existentes se atualizem.
3. Cole a chave pública (o conteúdo de `pareceredit-updater.key.pub`) em `plugins.updater.pubkey` de `apps/desktop/src-tauri/tauri.release.conf.json` e faça commit.

## Gerar uma versão publicável

1. Atualize a versão no `version` do workspace (`Cargo.toml`), que todos os crates herdam, nas versões das dependências internas que a declaram (`apps/desktop/src-tauri/Cargo.toml`, `crates/ae-store/Cargo.toml`) e em `apps/desktop/package.json`.
2. Gere o instalador assinado:

   ```powershell
   $env:TAURI_SIGNING_PRIVATE_KEY = "$env:USERPROFILE\.tauri\pareceredit-updater.key"
   $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = Read-Host -AsSecureString | ConvertFrom-SecureString -AsPlainText
   cargo build --release -p ae-cli
   pnpm -C apps/desktop tauri build --config src-tauri/tauri.installer.conf.json --config src-tauri/tauri.release.conf.json
   ```

   O build gera o instalador e o arquivo de assinatura `.sig` ao lado dele.

3. Confira com `cargo xtask installer --check`, e confira a atualização a partir da versão anterior com `cargo xtask upgrade --from 2.0` (ou `--from 1.0`). O teste instala a versão anterior em `target/`, com `%APPDATA%` e `%LOCALAPPDATA%` falsos, faz um projeto com ela, instala esta versão por cima e confere o que ficou (ADR 0026, item 4). Ele recusa rodar se o ParecerEdit estiver instalado de verdade na máquina.
4. Crie a versão no GitHub (`vX.Y.Z`) e anexe:
   - o instalador;
   - o `latest.json`, que o atualizador lê. O formato é o do atualizador do Tauri:

     ```json
     {
       "version": "X.Y.Z",
       "notes": "O que mudou",
       "pub_date": "2026-12-11T00:00:00Z",
       "platforms": {
         "windows-x86_64": {
           "signature": "<conteúdo do .sig>",
           "url": "https://github.com/paulotxt/pareceredit/releases/download/vX.Y.Z/ParecerEdit_X.Y.Z_x64-setup.exe"
         }
       }
     }
     ```

O app procura atualização só quando o usuário pede, em Configurações, no endereço `releases/latest/download/latest.json` do repositório. O repositório precisa ser público para isso funcionar.

## Assinatura de código do Windows

Sem um certificado de assinatura de código (bloqueio B3), o SmartScreen mostra um aviso ao abrir o instalador. A assinatura do atualizador é outra coisa: ela garante só que a atualização veio do projeto.
