"""Atualização automática: comparação de commits, download e aplicação."""

from __future__ import annotations

import hashlib

import pytest

from money99 import version as version_module
from money99.services import updater

REMOTE = "abcdef1234567890" * 2 + "12345678"  # 40 hex chars


def fetch_map(mapping):
    def _fetch(url, timeout=10.0):
        for key, value in mapping.items():
            if key in url:
                if isinstance(value, Exception):
                    raise value
                return value
        raise AssertionError(f"URL inesperada: {url}")

    return _fetch


def fake_download(payload: bytes = b"NEWEXE"):
    def _download(url, dest, timeout=180.0):
        dest.write_bytes(payload)
        return dest

    return _download


def test_commit_is_newer():
    assert updater.commit_is_newer(REMOTE[:7], REMOTE) is False
    assert updater.commit_is_newer(REMOTE, REMOTE) is False
    assert updater.commit_is_newer(REMOTE[:7], "0" * 40) is True
    assert updater.commit_is_newer("unknown", REMOTE) is False
    assert updater.commit_is_newer("", REMOTE) is False
    assert updater.commit_is_newer(REMOTE[:7], "") is False


def test_get_build_commit_from_git_repo():
    commit = version_module.get_build_commit()
    assert commit != "unknown"
    assert len(commit) >= 7
    int(commit, 16)  # SHA hex válido


def test_up_to_date_short_circuits(tmp_path):
    calls: list[str] = []

    def fetch(url, timeout=10.0):
        calls.append(url)
        return {"sha": REMOTE}

    result = updater.check_and_update(
        current_commit=REMOTE[:7],
        frozen=True,
        exe_path=tmp_path / "Money2026.exe",
        fetch_json=fetch,
    )
    assert result["status"] == "up-to-date"
    assert calls == [f"{updater.API_BASE.format(repo=updater.DEFAULT_REPO)}/commits/master"]


def test_network_failure_is_silent(tmp_path):
    result = updater.check_and_update(
        current_commit=REMOTE[:7],
        frozen=True,
        exe_path=tmp_path / "Money2026.exe",
        fetch_json=fetch_map({"/commits/": OSError("sem rede")}),
    )
    assert result["status"] == "unknown"


def test_frozen_update_downloads_and_applies(tmp_path):
    exe = tmp_path / "Money2026.exe"
    exe.write_bytes(b"OLD")
    payload = b"NEWEXE"
    digest = "sha256:" + hashlib.sha256(payload).hexdigest()
    applied: list[tuple] = []

    result = updater.check_and_update(
        current_commit="0000000",
        frozen=True,
        exe_path=exe,
        fetch_json=fetch_map({
            "/commits/master": {"sha": REMOTE},
            "/releases/latest": {
                "assets": [
                    {"name": "outro.zip", "browser_download_url": "https://x/outro.zip"},
                    {
                        "name": "Money2026.exe",
                        "browser_download_url": "https://x/Money2026.exe",
                        "digest": digest,
                    },
                ]
            },
        }),
        download_file=fake_download(payload),
        apply_frozen=lambda e, n: applied.append((e, n)),
    )

    assert result["status"] == "updated"
    assert result["remote_commit"] == REMOTE
    assert applied == [(exe, exe.with_name("Money2026.update.exe"))]
    assert applied[0][1].read_bytes() == payload


def test_frozen_digest_mismatch_aborts(tmp_path):
    exe = tmp_path / "Money2026.exe"
    exe.write_bytes(b"OLD")

    result = updater.check_and_update(
        current_commit="0000000",
        frozen=True,
        exe_path=exe,
        fetch_json=fetch_map({
            "/commits/master": {"sha": REMOTE},
            "/releases/latest": {
                "assets": [{
                    "name": "Money2026.exe",
                    "browser_download_url": "https://x/Money2026.exe",
                    "digest": "sha256:" + "0" * 64,
                }]
            },
        }),
        download_file=fake_download(b"CORROMPIDO"),
        apply_frozen=lambda e, n: pytest.fail("não deveria aplicar"),
    )

    assert result["status"] == "unknown"
    assert not exe.with_name("Money2026.update.exe").exists()


def test_frozen_without_release_asset_reports_available(tmp_path):
    result = updater.check_and_update(
        current_commit="0000000",
        frozen=True,
        exe_path=tmp_path / "Money2026.exe",
        fetch_json=fetch_map({
            "/commits/master": {"sha": REMOTE},
            "/releases/latest": {"assets": []},
        }),
    )
    assert result["status"] == "available"


def test_source_mode_pulls_and_restarts(tmp_path):
    (tmp_path / ".git").mkdir()
    events: list[str] = []

    result = updater.check_and_update(
        current_commit="0000000",
        frozen=False,
        repo_root=tmp_path,
        fetch_json=fetch_map({"/commits/master": {"sha": REMOTE}}),
        git_pull=lambda root: events.append("pull") or True,
        restart=lambda root: events.append("restart"),
    )
    assert result["status"] == "updated"
    assert events == ["pull", "restart"]


def test_source_pull_failure_skips_restart(tmp_path):
    (tmp_path / ".git").mkdir()
    result = updater.check_and_update(
        current_commit="0000000",
        frozen=False,
        repo_root=tmp_path,
        fetch_json=fetch_map({"/commits/master": {"sha": REMOTE}}),
        git_pull=lambda root: False,
        restart=lambda root: pytest.fail("não deveria reiniciar"),
    )
    assert result["status"] == "unknown"


def test_disabled_by_env(tmp_path, monkeypatch):
    monkeypatch.setenv("MONEY99_NO_UPDATE_CHECK", "1")
    result = updater.check_and_update(
        current_commit="0000000",
        frozen=True,
        exe_path=tmp_path / "Money2026.exe",
        fetch_json=lambda url, timeout=10.0: pytest.fail("não deveria consultar"),
    )
    assert result["status"] == "disabled"


def test_build_replace_script(tmp_path):
    exe = tmp_path / "Money2026.exe"
    new = tmp_path / "Money2026.update.exe"
    script = updater.build_replace_script(exe, new)
    assert "move /Y" in script
    assert str(new) in script
    assert str(exe) in script
    assert "start" in script
