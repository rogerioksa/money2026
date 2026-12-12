"""Fase 6 (plataforma): cofre, Open Finance, Pix/webhook, NFS-e, DDA, sync e LGPD."""

from __future__ import annotations

import hashlib
import hmac
import json
from datetime import date, timedelta

import pytest
from sqlalchemy import text

from money99.db.session import connect, init_db
from money99.domain.boleto import _mod10_digit, _mod11_barcode_digit
from money99.services import vault


def _personal_account(client, *, initial_balance=0):
    res = client.post("/api/accounts", json={
        "name": "BANCO", "type": "bank", "initial_balance": initial_balance,
    })
    assert res.status_code == 201
    return res.get_json()


def _business(client, *, cnpj="12345678000190"):
    profile = client.post("/api/profiles", json={
        "name": "MEI TESTE", "kind": "business", "activity": "servicos",
        "cnpj": cnpj, "legal_name": "MEI TESTE LTDA",
    }).get_json()
    client.put("/api/auth/profile", json={"profile_id": profile["id"]})
    account = _personal_account(client)
    return profile, account


def _emitted_invoice(client, account, *, pix_key="loja@exemplo.com"):
    fav = client.post("/api/favorecidos", json={
        "name": "CLIENTE PIX", "kind": "customer", "document": "12345678000190",
    }).get_json()
    created = client.post("/api/invoices", json={
        "favorecido_id": fav["id"],
        "issue_date": "2026-12-01",
        "due_date": "2026-12-20",
        "account_id": account["id"],
        "pix_key": pix_key,
        "items": [
            {"description": "SERVICO", "qty": "1", "unit_price": 29000},
        ],
    })
    assert created.status_code == 201
    invoice = created.get_json()
    emitted = client.post(f"/api/invoices/{invoice['id']}/emit")
    assert emitted.status_code == 200
    return fav, emitted.get_json()


def _make_boleto_line(amount_cents=12345, due=None):
    due = due or (date.today() + timedelta(days=30))
    factor = 1000 + (due - date(2026, 2, 22)).days
    free = "1234567890123456789012345"
    amount_text = f"{amount_cents:010d}"
    factor_text = f"{factor:04d}"
    body = "001" + "9" + factor_text + amount_text + free
    barcode = body[:4] + _mod11_barcode_digit(body) + body[4:]
    field1 = barcode[0:4] + free[0:5]
    field2 = free[5:15]
    field3 = free[15:25]
    return (
        field1 + _mod10_digit(field1)
        + field2 + _mod10_digit(field2)
        + field3 + _mod10_digit(field3)
        + barcode[4]
        + factor_text + amount_text
    )


# ---------- cofre ----------

def test_vault_roundtrip_and_tamper_detection():
    token = vault.encrypt_token("segredo-of", key=b"chave-teste")
    assert token != "segredo-of"
    assert vault.decrypt_token(token, key=b"chave-teste") == "segredo-of"
    assert vault.encrypt_token("") == ""
    assert vault.decrypt_token("") == ""
    flipped = ("A" if token[0] != "A" else "B") + token[1:]
    with pytest.raises(ValueError):
        vault.decrypt_token(flipped, key=b"chave-teste")
    with pytest.raises(ValueError):
        vault.decrypt_token(token, key=b"outra-chave")


# ---------- Open Finance ----------

def test_open_finance_mock_sync_is_idempotent(client):
    account = _personal_account(client)
    created = client.post("/api/platform/open-finance/connections", json={
        "account_id": account["id"],
        "provider": "mock",
        "external_account_id": "ext-001",
        "access_token": "token-real-nao-exposto",
    })
    assert created.status_code == 201
    conn = created.get_json()
    assert "token-real-nao-exposto" not in json.dumps(conn)
    assert conn["has_access_token"] is True
    assert conn["status"] == "active"

    first = client.post(f"/api/platform/open-finance/connections/{conn['id']}/sync", json={})
    assert first.status_code == 200
    result = first.get_json()
    assert result["fetched"] == 3
    assert result["imported"] == 3
    assert result["skipped_duplicates"] == 0

    second = client.post(f"/api/platform/open-finance/connections/{conn['id']}/sync", json={})
    result2 = second.get_json()
    assert result2["imported"] == 0
    assert result2["skipped_duplicates"] == 3

    txns = client.get("/api/transactions").get_json()
    assert len(txns) == 3

    revoked = client.delete(f"/api/platform/open-finance/connections/{conn['id']}")
    assert revoked.status_code == 200
    assert revoked.get_json()["status"] == "revoked"
    assert revoked.get_json()["has_access_token"] is False

    blocked = client.post(f"/api/platform/open-finance/connections/{conn['id']}/sync", json={})
    assert blocked.status_code == 400


def test_open_finance_unknown_account_404(client):
    res = client.post("/api/platform/open-finance/connections", json={
        "account_id": 99999, "provider": "mock",
    })
    assert res.status_code == 404


# ---------- Pix Cobrança + webhook ----------

def test_pix_charge_and_webhook_settles_invoice(client):
    _, account = _business(client)
    _, invoice = _emitted_invoice(client, account)

    charge = client.post(f"/api/platform/invoices/{invoice['id']}/pix-charge")
    assert charge.status_code == 200
    body = charge.get_json()
    assert body["pix_txid"] == f"FATURA{invoice['id']}"
    assert body["pix_status"] == "pending"
    assert body["amount_cents"] == 29000
    assert body["copia_cola"]

    current = client.get(f"/api/invoices/{invoice['id']}").get_json()
    assert current["pix_txid"] == body["pix_txid"]
    assert current["pix_status"] == "pending"

    webhook = client.post("/api/platform/pix/webhook", json={
        "txid": body["pix_txid"], "status": "paid",
        "account_id": account["id"], "paid_date": "2026-12-01",
    })
    assert webhook.status_code == 200
    assert webhook.get_json()["ok"] is True

    after = client.get(f"/api/invoices/{invoice['id']}").get_json()
    assert after["status"] == "paid"
    assert after["pix_status"] == "paid"
    balances = client.get(f"/api/accounts/{account['id']}/balance").get_json()
    assert balances["balance"] == 29000

    # Reenvio idempotente: não duplica o crédito.
    again = client.post("/api/platform/pix/webhook", json={
        "txid": body["pix_txid"], "status": "paid",
        "account_id": account["id"], "paid_date": "2026-12-01",
    })
    assert again.get_json()["already_paid"] is True
    balances2 = client.get(f"/api/accounts/{account['id']}/balance").get_json()
    assert balances2["balance"] == 29000


def test_pix_webhook_signature_required(app, client, monkeypatch):
    monkeypatch.setenv("MONEY99_PIX_WEBHOOK_SECRET", "segredo-webhook")
    _, account = _business(client)
    _, invoice = _emitted_invoice(client, account)
    client.post(f"/api/platform/invoices/{invoice['id']}/pix-charge")
    txid = f"FATURA{invoice['id']}"
    payload = {
        "txid": txid, "status": "paid",
        "account_id": account["id"], "paid_date": "2026-12-01",
    }
    raw = json.dumps(payload).encode("utf-8")

    anon = app.test_client()
    assert anon.get("/api/platform/status").status_code == 401
    unsigned = anon.post("/api/platform/pix/webhook", data=raw, content_type="application/json")
    assert unsigned.status_code == 401

    signature = hmac.new(b"segredo-webhook", raw, hashlib.sha256).hexdigest()
    signed = anon.post(
        "/api/platform/pix/webhook",
        data=raw,
        content_type="application/json",
        headers={"X-Money-Signature": signature},
    )
    assert signed.status_code == 200
    assert signed.get_json()["ok"] is True


def test_pix_charge_requires_issued_invoice_with_pix_key(client):
    _, account = _business(client)
    fav = client.post("/api/favorecidos", json={
        "name": "CLIENTE", "kind": "customer",
    }).get_json()
    draft = client.post("/api/invoices", json={
        "favorecido_id": fav["id"],
        "issue_date": "2026-12-01", "due_date": "2026-12-20",
        "items": [{"description": "ITEM", "qty": "1", "unit_price": 1000}],
    }).get_json()
    assert client.post(f"/api/platform/invoices/{draft['id']}/pix-charge").status_code == 400


# ---------- NFS-e ----------

def test_nfse_emit_mock_is_idempotent_and_xml_preview(client):
    _, account = _business(client)
    _, invoice = _emitted_invoice(client, account)

    emitted = client.post(f"/api/platform/invoices/{invoice['id']}/nfse", json={
        "description": "Serviço prestado", "tax_code": "1.05",
    })
    assert emitted.status_code == 200
    body = emitted.get_json()
    assert body["nfse_protocol"] == f"MOCKNFSE{invoice['id']:06d}"
    assert body["nfse_status"] == "authorized"
    assert body["already_emitted"] is False

    again = client.post(f"/api/platform/invoices/{invoice['id']}/nfse", json={}).get_json()
    assert again["already_emitted"] is True

    xml = client.get(f"/api/platform/invoices/{invoice['id']}/nfse.xml")
    assert xml.status_code == 200
    text = xml.get_data(as_text=True)
    assert "<ValorServicos>290.00</ValorServicos>" in text
    assert "CLIENTE PIX" in text
    assert "12345678000190" in text


# ---------- DDA ----------

def test_dda_import_dedupes_and_reports_invalid(client):
    account = _personal_account(client)
    line = _make_boleto_line()
    result = client.post("/api/platform/dda/import", json={
        "lines": [line, line, "123"],
        "account_id": account["id"],
    })
    assert result.status_code == 200
    body = result.get_json()
    assert body["created"] == 1
    assert body["skipped_duplicates"] == 1
    assert len(body["invalid"]) == 1
    assert body["invalid"][0]["row"] == 3

    titles = client.get("/api/titles").get_json()
    assert len(titles) == 1
    assert titles[0]["type"] == "payable"
    assert titles[0]["amount"] == 12345


# ---------- Sync incremental ----------

def test_sync_manifest_includes_updated_rows(client):
    account = _personal_account(client)
    cats = {c["name"]: c for c in client.get("/api/categories").get_json()}
    client.post("/api/transactions", json={
        "date": "2026-12-01", "account_id": account["id"], "amount": -5000,
        "category_id": cats["MORADIA"]["id"], "description": "ALUGUEL",
    })
    client.post("/api/titles", json={
        "type": "payable", "description": "CONTA", "amount": 7000,
        "due_date": "2026-12-10",
    })

    manifest = client.get("/api/platform/sync/manifest").get_json()
    assert len(manifest["transactions"]) == 1
    assert manifest["transactions"][0]["updated_at"]
    assert len(manifest["titles"]) == 1

    future = client.get("/api/platform/sync/manifest?since=9999-01-01%2000:00:00").get_json()
    assert future["transactions"] == []
    assert future["titles"] == []


# ---------- LGPD ----------

def test_status_reports_mock_providers(client):
    data = client.get("/api/platform/status").get_json()
    assert data["open_finance_provider"] == "mock"
    assert data["pix_provider"] == "mock"
    assert data["nfse_provider"] == "mock"
    assert data["pix_webhook_secret_configured"] is False


def test_lgpd_export_and_delete_profile_data(client):
    account = _personal_account(client, initial_balance=1000)
    cats = {c["name"]: c for c in client.get("/api/categories").get_json()}
    client.post("/api/transactions", json={
        "date": "2026-12-01", "account_id": account["id"], "amount": 5000,
        "category_id": cats["SALÁRIO"]["id"], "description": "SALARIO",
    })
    client.post("/api/platform/open-finance/connections", json={
        "account_id": account["id"], "provider": "mock",
        "external_account_id": "ext-lgpd", "access_token": "token-secreto-lgpd",
    })

    exported = client.get("/api/platform/lgpd/export")
    assert exported.status_code == 200
    text = exported.get_data(as_text=True)
    assert "token-secreto-lgpd" not in text
    data = json.loads(text)
    assert len(data["accounts"]) == 1
    assert len(data["transactions"]) == 1
    assert data["open_finance_connections"][0]["has_access_token"] is True

    wrong = client.post("/api/platform/lgpd/delete-profile-data", json={"confirm": "SIM"})
    assert wrong.status_code == 400

    deleted = client.post("/api/platform/lgpd/delete-profile-data", json={"confirm": "APAGAR"})
    assert deleted.status_code == 200
    counts = deleted.get_json()["deleted"]
    assert counts["transactions"] == 1
    assert counts["accounts"] == 1
    assert counts["open_finance_connections"] == 1

    assert client.get("/api/accounts").get_json() == []
    # Categorias padrão são recriadas para o perfil seguir utilizável.
    assert len(client.get("/api/categories").get_json()) == 12


# ---------- migração legada (schema < 10) ----------

def test_legacy_migration_adds_platform_columns(tmp_path):
    """Banco pré-Fase 6: colunas novas de fatura/transação/título + tabela OF."""
    engine = connect(tmp_path / "legacy_fase6.sqlite")
    with engine.begin() as conn:
        conn.execute(text(
            "CREATE TABLE invoices ("
            "id INTEGER PRIMARY KEY, profile_id INTEGER,"
            "favorecido_id INTEGER, issue_date VARCHAR(10),"
            "due_date VARCHAR(10), status VARCHAR(12),"
            "account_id INTEGER, category_id INTEGER,"
            "cost_center_id INTEGER, notes TEXT, pix_key VARCHAR(120),"
            "discount_amount INTEGER)"
        ))
        conn.execute(text(
            "INSERT INTO invoices (profile_id, status, pix_key)"
            " VALUES (NULL, 'draft', 'a@b.com')"
        ))
        conn.execute(text(
            "CREATE TABLE transactions ("
            "id INTEGER PRIMARY KEY, profile_id INTEGER,"
            "date VARCHAR(10), description VARCHAR(240),"
            "account_id INTEGER, amount INTEGER)"
        ))
        conn.execute(text(
            "INSERT INTO transactions (profile_id, date, description,"
            " account_id, amount) VALUES (NULL, '2026-01-15', 'ANTIGA', NULL, -999)"
        ))
    init_db(engine)
    with engine.connect() as conn:
        invoice_cols = {r[1] for r in conn.execute(text("PRAGMA table_info(invoices)"))}
        assert {"pix_txid", "pix_status", "nfse_protocol", "nfse_status"} <= invoice_cols
        row = conn.execute(text(
            "SELECT pix_txid, pix_status, nfse_protocol, nfse_status, discount_amount"
            " FROM invoices"
        )).fetchone()
        assert row == ("", "", "", "", 0)
        txn_cols = {r[1] for r in conn.execute(text("PRAGMA table_info(transactions)"))}
        assert {"external_id", "updated_at"} <= txn_cols
        tables = {
            r[0] for r in conn.execute(
                text("SELECT name FROM sqlite_master WHERE type='table'")
            )
        }
        assert "open_finance_connections" in tables
