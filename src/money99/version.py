"""Versão do app e commit embutido no build (base do updater automático)."""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path

# Manter em sincronia com `version` em pyproject.toml.
APP_VERSION = "0.1.0-beta"


def is_frozen() -> bool:
    """True quando roda como executável PyInstaller."""
    return bool(getattr(sys, "frozen", False))


def _commit_from_build_info() -> str | None:
    candidates: list[Path] = []
    meipass = getattr(sys, "_MEIPASS", None)
    if meipass:
        candidates.append(Path(meipass) / "build_info.json")
    candidates.append(Path(__file__).resolve().parent.parent.parent / "build" / "build_info.json")
    for path in candidates:
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            continue
        commit = str(data.get("commit") or "").strip()
        if commit and commit != "unknown":
            return commit
    return None


def _commit_from_git() -> str | None:
    directory = Path(__file__).resolve().parent
    for parent in [directory, *directory.parents]:
        if (parent / ".git").exists():
            try:
                out = subprocess.run(
                    ["git", "rev-parse", "HEAD"],
                    cwd=parent,
                    capture_output=True,
                    text=True,
                    timeout=10,
                    check=False,
                )
            except (OSError, subprocess.SubprocessError):
                return None
            commit = (out.stdout or "").strip()
            return commit or None
    return None


def get_build_commit() -> str:
    """Commit SHA (completo ou curto) deste build; 'unknown' se indeterminado."""
    return _commit_from_build_info() or _commit_from_git() or "unknown"
