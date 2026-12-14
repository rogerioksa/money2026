# 04 — Build, testes e release

## Ambiente

```powershell
.\.venv\Scripts\Activate.ps1
pip install -e ".[dev]"   # dev: pytest, ruff
```

Dependências: `SQLAlchemy>=2.0`, `flask>=3.0`, `pywebview>=4.0`.
Ruff: line-length 100, regras `E,F,I,UP,B`.

## Verificação (sempre nesta ordem antes de entregar)

```powershell
.\.venv\Scripts\python.exe -m pytest -q
.\.venv\Scripts\python.exe -m ruff check src tests
node --check "src\money99\web\static\js\app.js"
node --check "src\money99\web\static\js\spellcheck.js"
node --check "src\money99\web\static\js\spellcheck-worker.js"
```

Testes web usam `monkeypatch.chdir(tmp_path)` + `create_app()` + `test_client()`
(fixtures `app`/`client` em `conftest.py`), garantindo isolamento por teste.

## Executável (Rust/Tauri)

O EXE antigo baseado em PyInstaller foi **removido** do projeto (spec,
workflow de Release e updater automático apagados, inclusive a Release
`latest` no GitHub). O executável atual é o app Rust/Tauri em `rust/` —
comandos, paridade e builds mobile em `docs/07-rust-migration.md`:

```powershell
cd rust
cargo test -p money-core -p money-db
cargo clippy --workspace --all-targets -- -D warnings
cargo build -p money-app
```

## Atualizações pelo GitHub (Tauri updater)

O app verifica novas versões no GitHub (`rogerioksa/money2026`) ao abrir
(checagem silenciosa) e sob demanda em **Configurações → Atualizações**.
O endpoint é o `latest.json` da última Release; os artefatos são assinados
(minisign) e a chave pública fica em `plugins.updater.pubkey` no
`tauri.conf.json`.

⚠️ **A chave privada nunca vai para o repositório**: fica em
`%USERPROFILE%\.tauri\money2026.key` nesta máquina (gerada com
`cargo tauri signer generate`). Guarde uma cópia segura — sem ela, nenhum
pacote futuro poderá ser assinado e as atualizações param de funcionar.
Se precisar gerar outra, atualize o `pubkey` no `tauri.conf.json`.

Para publicar uma nova versão:

```powershell
# 1) suba a versão em rust/Cargo.toml (workspace.version) e confira
# 2) gere o instalador assinado (cria instalador + .sig + latest.json):
$env:TAURI_SIGNING_PRIVATE_KEY = "$env:USERPROFILE\.tauri\money2026.key"
# (chave sem senha; se tiver senha: $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = "...")
cd rust
cargo tauri build
# 3) crie a Release no GitHub com tag vX.Y.Z e anexe:
#    - o instalador (NSIS/MSI) gerado em target/release/bundle/
#    - o arquivo .sig correspondente
#    - o latest.json gerado no bundle (deve ser o asset da Release)
gh release create vX.Y.Z --title "Money 2026 vX.Y.Z" target/release/bundle/nsis/*setup.exe target/release/bundle/nsis/*.sig target/release/bundle/**/latest.json
```

Sem a variável `TAURI_SIGNING_PRIVATE_KEY`, o build gera instalador comum
(sem artefatos de updater) e o app apenas avisa que não conseguiu verificar.

O workflow `.github/workflows/release.yml` (manual, via Actions) faz o
mesmo build assinado no CI: requer o secret `TAURI_SIGNING_PRIVATE_KEY`
com o **conteúdo** do arquivo de chave privada. A primeira Release
(`v1.1.0`) foi publicada a partir do build local assinado.

## Smoke test (obrigatório pós-build)

```powershell
$p = Start-Process -FilePath "rust\target\debug\money-app.exe" -PassThru
Start-Sleep -Seconds 8
if (Get-Process -Id $p.Id -ErrorAction SilentlyContinue) { "RUNNING-OK" } else { "EXITED" }
Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
```

## Armadilhas

- O shell é **PowerShell 5.1**: sem `&&` (usar `;`).
- SQLite do usuário: `init_db` migra colunas; jamais deletar o banco real.
