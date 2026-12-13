# 07 — Migração para Rust (desktop + mobile)

Decisão: migrar o Money 2026 para **Rust** com uma única base de código para
desktop e mobile, sem interromper o app Python atual até a paridade.

## Arquitetura

```
rust/
├── Cargo.toml                  # workspace (Cargo.lock versionado)
├── crates/
│   ├── money-core/             # domínio puro: sem I/O, sem framework
│   │   ├── money    (parse/format BRL em centavos)
│   │   ├── date     (ISO, meses com clamp/âncora)
│   │   ├── transaction + account + category + title
│   │   ├── pix      (BR Code + CRC16)
│   │   ├── boleto   (linha digitável 47 dígitos)
│   │   └── tax      (DAS-MEI e Carnê-Leão parametrizáveis)
│   └── money-db/               # rusqlite (WAL, FK, busy_timeout)
│       └── schema compatível com o banco Python (user_version 10)
└── apps/money-app/
    ├── ui/                     # WebView compartilhada (HTML/CSS/JS)
    └── src-tauri/              # Tauri 2: Windows/macOS/Linux/Android/iOS
        └── comandos: perfis, contas, saldos, transações, títulos/baixa
```

- **Um núcleo, várias cascas:** `money-core` não depende de SO nem de UI;
  `money-db` só usa `rusqlite` (SQLite embutido). A casca Tauri expõe
  comandos IPC finos sobre essas duas crates.
- **Mobile de verdade:** o mesmo `lib.rs` compila para Android/iOS;
  `cargo check -p money-core` para `aarch64-linux-android` e
  `aarch64-apple-ios` faz parte do CI (`.github/workflows/rust.yml`).
- **Dados compatíveis:** o schema Rust cria as mesmas tabelas do Python
  para o núcleo (profiles/accounts/categories/transactions/splits/titles)
  e pode abrir um `money99.sqlite` existente. O banco do app Tauri é
  `money2026.sqlite` no diretório de dados do app.

## Status da paridade (Python → Rust)

| Área | Python | Rust |
|---|---|---|
| Dinheiro/datas | `domain/money.py` | ✅ `money-core` (testes de paridade) |
| Transação/splits | `domain/transaction.py` | ✅ `money-core` + `money-db` (atômico) |
| Conta/categoria/título | `domain/*` | ✅ núcleo + CRUD + baixa (`settle/unsettle`) |
| Pix copia-e-cola | `domain/pix.py` | ✅ `money-core::pix` (vetor CRC 0x29B1) |
| Boleto | `domain/boleto.py` | ✅ `money-core::boleto` |
| DAS-MEI/Carnê-Leão | `services/tax_tables.py` | ✅ `money-core::tax` |
| Orçamentos/relatórios | `services/budget.py`, `reports.py` | ⏳ próxima etapa |
| Importadores OFX/CSV/QIF | `services/importer.py` | ⏳ |
| Importação NF-e do fornecedor (XML) | — (novo) | ✅ `money-core::nfe` + `money-db::import_nfe` (fornecedor, catálogo/estoque, títulos pelas duplicatas, dedup pela chave) |
| Conciliação formal | `services/reconcile.py` | ⏳ (trava já respeitada no `money-db`) |
| Cartões/dívidas | `services/cards.py`, `domain/debt.py` | ✅ `money-core::card/calendar` + `money-db` (ciclos, parcelas, baixa integral) |
| Investimentos B3 | `services/investments.py` | ✅ `money-core::invest` + `money-db` (custo médio RV, FIFO RF; cotação manual, accrual BCB/importação B3 pendentes) |
| Planejamento (orçamentos) | `services/budget.py` | ✅ `money-core::budget` + `money-db` (mensal prioritário sobre anual/12, roll-up por categoria) |
| MEI (caderno/limite) | `services/mei.py` | ⏳ |
| Faturas/horas/catálogo | `services/invoicing.py` | ⏳ |
| Plataforma (OF/Pix/NFS-e/LGPD) | `services/*platform*` | ⏳ |
| SPA completa (5,5 mil linhas) | `web/static/js/app.js` | ⏳ migrar tela a tela para a WebView Tauri |
| Auth PBKDF2 | `services/auth.py` | ✅ `money-db` (PBKDF2-SHA256 200k, mesmo formato do Python; tela de login/bloqueio, sessão só em memória) |
| Updater | GitHub + `.bat` | ⏳ substituir pelo updater assinado do Tauri |

## Como rodar

Pré-requisitos: Rust stable (`rustup`), WebView2 (Windows 11 já traz),
MSVC Build Tools no Windows.

```powershell
cd rust
cargo test -p money-core -p money-db      # testes do núcleo/banco
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
cargo build -p money-app                  # binário desktop (debug)
```

Com a CLI do Tauri (`cargo install tauri-cli --locked`):

```powershell
cd rust/apps/money-app
cargo tauri dev                           # desktop em desenvolvimento
cargo tauri build                         # instaladores desktop
```

### Mobile

- **Android:** JDK 17+, Android SDK e NDK. `cargo tauri android init`
  gera o projeto Gradle; `cargo tauri android build --apk` compila.
  Sem o NDK local, o `cargo check -p money-db --target aarch64-linux-android`
  falha em `libsqlite3-sys` (não encontra o clang do NDK) — o CI
  (`android-apk`, manual) já instala SDK+NDK.
- **iOS:** requer macOS com Xcode (não compila no Windows). O núcleo já
  passa em `cargo check --target aarch64-apple-ios`; `cargo tauri ios init`
  gera o projeto Xcode num Mac.

## Estabilidade (gates antes de entregar)

1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `cargo test --workspace` (core+db; o app Tauri compila no build)
4. Smoke test do executável desktop (processo vivo após ~8 s)
5. Suíte Python continua verde até a aposentadoria do app antigo

## Próximas etapas

1. Portar serviços restantes para `money-core`/`money-db` com testes de
   paridade (orçamentos → relatórios → importador → conciliação → cartões).
2. Migrar a SPA tela a tela para comandos Tauri (começando por Extrato),
   mantendo layout/IDs atuais.
3. Portar auth (mesmo PBKDF2), manutenção/backup e LGPD.
4. Gerar projetos Android/iOS (`cargo tauri android/ios init`), assinar
   builds (Tauri updater + certificados) e aposentar o EXE PyInstaller.
