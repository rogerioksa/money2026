# 04 — Build, testes e release

## Ambiente

```powershell
.\.venv\Scripts\Activate.ps1
pip install -e ".[dev,build]"   # dev: pytest, ruff · build: pyinstaller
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

## Gerar o EXE

```powershell
money99-build
# ou (manual):
npm run build:css
.\.venv\Scripts\pyinstaller.exe webview_pack.spec --noconfirm --clean
```

- Entry: `src/money99/__main_webview__.py`; `pathex: src`; `datas` embutem
  `web/templates` + `web/static` (inclui o corretor: `js/spellcheck*.js`,
  `dict/pt_BR.aff|dic` e `vendor/hunspell/`).
- Saída: `dist/Money2026.exe` (janela, sem console). O corretor acrescenta cerca
  de 6 MB ao executável; se o build ficar sem os arquivos de `dict/`/`vendor/`,
  confira `datas` no `webview_pack.spec`.
- O spec grava `build/build_info.json` com o commit (via `git rev-parse HEAD`)
  embutido nos dados — é ele que o updater compara com o GitHub.

## Atualização automática

Ao iniciar, o app verifica em background se o commit do GitHub
(`rogerioksa/money2026`, branch `master`) é mais novo que o do build
(`src/money99/services/updater.py` + `src/money99/version.py`):

- **EXE**: baixa o `Money2026.exe` da Release `latest` (confere o SHA-256
  do asset quando disponível), agenda a troca para a saída do processo
  (`.bat` substitui e reinicia) e a janela é fechada para aplicar.
- **Fonte** (`python -m money99`): faz `git pull --ff-only` e reinicia.
- Sem rede/commit indeterminado: segue silenciosamente na versão atual.
  Desativar com `MONEY99_NO_UPDATE_CHECK=1`; repo alternativo com
  `MONEY99_UPDATE_REPO=owner/repo`.

O workflow `.github/workflows/release.yml` roda a cada push no `master`:
compila, faz smoke e publica/atualiza a Release `latest` com o EXE.
Enquanto não há Release publicada, o EXE apenas detecta o commit novo e
segue na versão atual (status `available`).

## Smoke test (obrigatório pós-build)

```powershell
$p = Start-Process -FilePath "dist\Money2026.exe" -PassThru
Start-Sleep -Seconds 12
if (Get-Process -Id $p.Id -ErrorAction SilentlyContinue) { "RUNNING-OK" } else { "EXITED" }
Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
```

## Armadilhas

- O shell é **PowerShell 5.1**: sem `&&` (usar `;`).
- PyInstaller leva ~1,5 min: usar timeout de ferramenta ≥ 300000 ms.
- SQLite do usuário: `init_db` migra colunas; jamais deletar o banco real.
