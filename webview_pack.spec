# -*- mode: python ; coding: utf-8 -*-
# PyInstaller spec do Money 2026 (arquivo unico, janela, sem console).
import json
import subprocess
from pathlib import Path

try:
    commit = subprocess.check_output(
        ["git", "rev-parse", "HEAD"], text=True, stderr=subprocess.DEVNULL
    ).strip()
except Exception:
    commit = "unknown"
build_info_path = Path(SPECPATH) / "build" / "build_info.json"
build_info_path.parent.mkdir(parents=True, exist_ok=True)
build_info_path.write_text(
    json.dumps({"commit": commit, "version": "0.1.0-beta"}), encoding="utf-8"
)

a = Analysis(
    ["src\\money99\\__main_webview__.py"],
    pathex=["src"],
    binaries=[],
    datas=[
        ("src\\money99\\web\\templates", "web\\templates"),
        ("src\\money99\\web\\static", "web\\static"),
        (str(build_info_path), "."),
    ],
    hiddenimports=["webview", "flask", "sqlalchemy", "sqlalchemy.dialects.sqlite"],
    hookspath=[],
    runtime_hooks=[],
    excludes=["tkinter", "pytest"],
    noarchive=False,
)
pyz = PYZ(a.pure)

exe = EXE(
    pyz,
    a.scripts,
    a.binaries,
    a.datas,
    [],
    name="Money2026",
    icon="src\\money99\\web\\static\\img\\icon.ico",
    debug=False,
    bootloader_ignore_signals=False,
    strip=False,
    upx=False,
    console=False,
    disable_windowed_traceback=False,
)
