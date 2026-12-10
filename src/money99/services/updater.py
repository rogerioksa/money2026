"""Atualização automática a partir do GitHub.

Ao iniciar, o app consulta o commit mais recente da branch padrão no GitHub.
Se o build atual estiver atrás:

- **EXE (PyInstaller)**: baixa o `Money2026.exe` da Release `latest`
  (publicada pelo workflow de Release a cada push), confere o SHA-256 do
  asset quando disponível, agenda a substituição para quando o processo
  sair e reinicia pelo script agendado.
- **Código-fonte**: executa `git pull --ff-only` e reinicia o processo.

Desativar com a variável de ambiente `MONEY99_NO_UPDATE_CHECK=1`.
Sem rede ou em qualquer erro, a verificação é silenciosa e o app abre
normalmente na versão atual.
"""

from __future__ import annotations

import hashlib
import json
import os
import shutil
import subprocess
import sys
import urllib.request
from pathlib import Path

from money99 import version as version_module

DEFAULT_REPO = os.environ.get("MONEY99_UPDATE_REPO", "rogerioksa/money2026")
API_BASE = "https://api.github.com/repos/{repo}"
RELEASE_ASSET_NAME = "Money2026.exe"
_USER_AGENT = "Money2026-Updater"


def is_update_check_disabled() -> bool:
    return os.environ.get("MONEY99_NO_UPDATE_CHECK", "").strip() in {"1", "true", "True"}


def _fetch_json(url: str, timeout: float = 10.0) -> dict:
    request = urllib.request.Request(
        url, headers={"User-Agent": _USER_AGENT, "Accept": "application/vnd.github+json"}
    )
    with urllib.request.urlopen(request, timeout=timeout) as response:
        return json.loads(response.read().decode("utf-8"))


def commit_is_newer(current: str, remote_sha: str) -> bool:
    """True se o SHA remoto não corresponde ao commit atual do build."""
    current = (current or "").strip().lower()
    remote = (remote_sha or "").strip().lower()
    if not current or current == "unknown" or not remote:
        return False
    return not (remote.startswith(current) or current.startswith(remote))


def latest_remote_commit(repo: str = DEFAULT_REPO, *, fetch_json=_fetch_json) -> str:
    data = fetch_json(f"{API_BASE.format(repo=repo)}/commits/master")
    return str(data.get("sha") or "")


def find_release_asset(release: dict, name: str = RELEASE_ASSET_NAME) -> dict | None:
    for asset in release.get("assets") or []:
        if asset.get("name") == name:
            return asset
    return None


def sha256_of(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def _download_file(url: str, dest: Path, timeout: float = 180.0) -> Path:
    request = urllib.request.Request(url, headers={"User-Agent": _USER_AGENT})
    with urllib.request.urlopen(request, timeout=timeout) as response:
        with dest.open("wb") as handle:
            shutil.copyfileobj(response, handle, length=1024 * 1024)
    return dest


def build_replace_script(exe_path: Path, new_path: Path) -> str:
    """Script .bat: espera o app sair, substitui o EXE e reinicia."""
    return (
        "@echo off\r\n"
        "setlocal\r\n"
        f'set "EXE={exe_path}"\r\n'
        f'set "NEW={new_path}"\r\n'
        ":wait\r\n"
        f'tasklist /FI "IMAGENAME eq {exe_path.name}" 2>NUL | find "{exe_path.name}" >NUL\r\n'
        "if not errorlevel 1 (\r\n"
        "  ping -n 2 127.0.0.1 >NUL\r\n"
        "  goto wait\r\n"
        ")\r\n"
        ":replace\r\n"
        'move /Y "%NEW%" "%EXE%" >NUL 2>&1\r\n'
        "if errorlevel 1 (\r\n"
        "  ping -n 2 127.0.0.1 >NUL\r\n"
        "  goto replace\r\n"
        ")\r\n"
        'start "" "%EXE%"\r\n'
        'del "%~f0"\r\n'
    )


def _apply_frozen_update(exe_path: Path, new_path: Path) -> None:
    script_path = exe_path.with_name(exe_path.stem + "-update.bat")
    script_path.write_text(build_replace_script(exe_path, new_path), encoding="utf-8")
    creationflags = 0
    if os.name == "nt":
        creationflags = getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0)
        creationflags |= getattr(subprocess, "DETACHED_PROCESS", 0)
    subprocess.Popen(
        ["cmd", "/c", str(script_path)],
        cwd=str(exe_path.parent),
        creationflags=creationflags,
        close_fds=True,
    )


def _git_pull(repo_root: Path) -> bool:
    result = subprocess.run(
        ["git", "pull", "--ff-only"],
        cwd=repo_root,
        capture_output=True,
        text=True,
        timeout=180,
        check=False,
    )
    return result.returncode == 0


def _restart_source_process(repo_root: Path) -> None:
    subprocess.Popen(
        [sys.executable, "-m", "money99"],
        cwd=str(repo_root),
        close_fds=True,
    )


def find_repo_root() -> Path | None:
    directory = Path(__file__).resolve().parent
    for parent in [directory, *directory.parents]:
        if (parent / ".git").exists():
            return parent
    return None


def check_and_update(
    *,
    current_commit: str,
    frozen: bool,
    exe_path: Path | None = None,
    repo_root: Path | None = None,
    repo: str = DEFAULT_REPO,
    fetch_json=_fetch_json,
    download_file=_download_file,
    git_pull=_git_pull,
    restart=_restart_source_process,
    apply_frozen=_apply_frozen_update,
) -> dict:
    """Verifica o GitHub e aplica a atualização se houver versão mais nova.

    Retorna um dict com `status`: `disabled`, `up-to-date`, `unknown`,
    `available` (há commit novo, mas sem asset p/ baixar) ou `updated`.
    Em modo fonte, `restart(repo_root)` é chamado após o pull; no modo
    EXE, quem chama deve fechar a janela para o script concluir a troca.
    """
    result: dict = {"status": "up-to-date", "remote_commit": None, "repo": repo}
    if is_update_check_disabled():
        result["status"] = "disabled"
        return result
    try:
        remote_sha = latest_remote_commit(repo, fetch_json=fetch_json)
    except Exception:  # rede/GitHub indisponível: segue na versão atual
        result["status"] = "unknown"
        return result
    result["remote_commit"] = remote_sha or None
    if not remote_sha or not commit_is_newer(current_commit, remote_sha):
        result["status"] = "up-to-date"
        return result

    try:
        if frozen:
            if exe_path is None:
                result["status"] = "available"
                return result
            release = fetch_json(f"{API_BASE.format(repo=repo)}/releases/latest")
            asset = find_release_asset(release or {})
            if not asset or not asset.get("browser_download_url"):
                result["status"] = "available"
                return result
            tmp_new = exe_path.with_name(exe_path.stem + ".update.exe")
            download_file(asset["browser_download_url"], tmp_new)
            expected = str(asset.get("digest") or "")
            if expected.lower().startswith("sha256:"):
                expected_hex = expected.split(":", 1)[1].strip().lower()
                if expected_hex and sha256_of(tmp_new).lower() != expected_hex:
                    tmp_new.unlink(missing_ok=True)
                    result["status"] = "unknown"
                    return result
            apply_frozen(exe_path, tmp_new)
            result["status"] = "updated"
            return result

        if repo_root is None or not (repo_root / ".git").exists():
            result["status"] = "available"
            return result
        if not git_pull(repo_root):
            result["status"] = "unknown"
            return result
        restart(repo_root)
        result["status"] = "updated"
        return result
    except Exception:
        result["status"] = "unknown"
        return result


def run_startup_update_check() -> dict:
    """Ponto de entrada do launcher: verifica (e aplica) em background."""
    frozen = version_module.is_frozen()
    exe_path = Path(os.sys.argv[0]).resolve() if frozen else None
    repo_root = None if frozen else find_repo_root()
    return check_and_update(
        current_commit=version_module.get_build_commit(),
        frozen=frozen,
        exe_path=exe_path,
        repo_root=repo_root,
    )
