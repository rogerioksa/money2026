"""Business (Fase 1): favorecidos, catálogo, faturas, horas e Pix."""

from __future__ import annotations

import pytest

from money99.domain.pix import build_pix_payload, crc16_ccitt


def _business(client):
    profile = client.post("/api/profiles", json={
        "name": "MEI TESTE", "kind": "business", "activity": "servicos",
    }).get_json()
    client.put("/api/auth/profile", json={"profile_id": profile["id"]})
    account = client.post("/api/accounts", json={
        "name": "BANCO", "type": "bank", "initial_balance": 0,
    }).get_json()
    return profile, account


def _favorecido(client, **extra):
    payload = {"name": "CLIENTE UM", "kind": "customer", **extra}
    res = client.post("/api/favorecidos", json=payload)
    assert res.status_code == 201
    return res.get_json()


def _catalog_product(client, *, stock="10", price=10000, min_stock="2"):
    res = client.post("/api/catalog", json={
        "name": "ITEM PRODUTO", "kind": "product", "unit_price": price,
        "stock_qty": stock, "min_stock": min_stock, "tax_code": "CST 010",
    })
    assert res.status_code == 201
    return res.get_json()


def test_favorecido_crud_with_terms_and_limit(client):
    _business(client)
    created = _favorecido(client, payment_terms_days=30, credit_limit=500000)
    assert created["payment_terms_days"] == 30
    assert created["credit_limit"] == 500000

    listed = client.get("/api/favorecidos?kind=customer").get_json()
    assert [f["id"] for f in listed] == [created["id"]]

    updated = client.put(f"/api/favorecidos/{created['id']}", json={
        "name": "CLIENTE UM EDITADO", "kind": "both",
        "payment_terms_days": 15, "credit_limit": 0,
    }).get_json()
    assert updated["name"] == "CLIENTE UM EDITADO"
    assert updated["kind"] == "both"
    assert updated["payment_terms_days"] == 15

    assert client.delete(f"/api/favorecidos/{created['id']}").status_code == 200
    assert client.get("/api/favorecidos").get_json() == []


def test_favorecido_validation_and_delete_guard(client):
    _business(client)
    assert client.post("/api/favorecidos", json={"name": ""}).status_code == 400
    assert client.post("/api/favorecidos", json={
        "name": "X", "kind": "invalido",
    }).status_code == 400
    assert client.post("/api/favorecidos", json={
        "name": "X", "credit_limit": -1,
    }).status_code == 400

    fav = _favorecido(client)
    title = client.post("/api/titles", json={
        "type": "receivable", "description": "VENDA", "amount": 10000,
        "due_date": "2026-12-20", "favorecido_id": fav["id"],
    })
    assert title.status_code == 201
    assert title.get_json()["favorecido_id"] == fav["id"]
    assert client.delete(f"/api/favorecidos/{fav['id']}").status_code == 400


def test_title_accepts_favorecido_and_rejects_unknown(client):
    _business(client)
    res = client.post("/api/titles", json={
        "type": "payable", "description": "FORNECEDOR", "amount": 5000,
        "due_date": "2026-12-20", "favorecido_id": 99999,
    })
    assert res.status_code == 404


def test_catalog_crud_and_low_stock(client):
    _business(client)
    item = _catalog_product(client, stock="2", min_stock="2")
    assert item["low_stock"] is True

    updated = client.put(f"/api/catalog/{item['id']}", json={
        "name": "ITEM PRODUTO", "kind": "product", "unit_price": 11000,
        "stock_qty": "9", "min_stock": "2",
    }).get_json()
    assert updated["unit_price"] == 11000
    assert updated["low_stock"] is False

    assert client.delete(f"/api/catalog/{item['id']}").status_code == 200


def _invoice_payload(fav_id, item_id, entry_id, account_id=None):
    return {
        "favorecido_id": fav_id,
        "issue_date": "2026-12-01",
        "due_date": "2026-12-20",
        "discount_amount": 1000,
        "items": [
            {"catalog_item_id": item_id, "qty": "2"},
            {"time_entry_id": entry_id},
        ],
    }


def _setup_invoice(client):
    _, account = _business(client)
    fav = _favorecido(client)
    product = _catalog_product(client, stock="10", price=10000)
    entry = client.post("/api/time-entries", json={
        "favorecido_id": fav["id"], "description": "CONSULTORIA",
        "work_date": "2026-11-28", "hours": "2", "hourly_rate": 5000,
    }).get_json()
    return account, fav, product, entry


def test_invoice_lifecycle_emits_title_stock_and_payoff(client):
    _, fav, product, entry = _setup_invoice(client)
    created = client.post(
        "/api/invoices", json=_invoice_payload(fav["id"], product["id"], entry["id"])
    )
    assert created.status_code == 201
    invoice = created.get_json()
    assert invoice["status"] == "draft"
    assert invoice["subtotal_amount"] == 30000  # 2x10000 + 2h x 5000
    assert invoice["total_amount"] == 29000
    assert invoice["items"][0]["line_total"] == 20000
    assert invoice["items"][1]["kind"] == "time"

    # Entrada de horas vinculada ao rascunho.
    entries = client.get("/api/time-entries").get_json()
    assert entries[0]["invoice_id"] == invoice["id"]

    emitted = client.post(f"/api/invoices/{invoice['id']}/emit")
    assert emitted.status_code == 200
    emitted = emitted.get_json()
    assert emitted["status"] == "open"
    assert emitted["title_id"] is not None

    titles = client.get("/api/titles").get_json()
    assert len(titles) == 1
    title = titles[0]
    assert title["type"] == "receivable"
    assert title["amount"] == 29000
    assert title["invoice_id"] == invoice["id"]
    assert title["favorecido_id"] == fav["id"]

    # Estoque baixou 2 unidades.
    catalog = client.get("/api/catalog").get_json()
    assert catalog[0]["stock_qty"] == "8"

    # Emitir de novo é recusado.
    assert client.post(f"/api/invoices/{invoice['id']}/emit").status_code == 400

    # Baixa parcial -> fatura parcial; baixa total -> paga.
    pay = client.post(f"/api/titles/{title['id']}/pay", json={"amount": 9000})
    assert pay.status_code == 200
    current = client.get(f"/api/invoices/{invoice['id']}").get_json()
    assert current["status"] == "partial"

    pay = client.post(f"/api/titles/{title['id']}/pay", json={"amount": 20000})
    assert pay.status_code == 200
    current = client.get(f"/api/invoices/{invoice['id']}").get_json()
    assert current["status"] == "paid"


def test_invoice_cancel_restores_stock_and_frees_entry(client):
    _, fav, product, entry = _setup_invoice(client)
    invoice = client.post(
        "/api/invoices", json=_invoice_payload(fav["id"], product["id"], entry["id"])
    ).get_json()
    client.post(f"/api/invoices/{invoice['id']}/emit")

    cancelled = client.post(f"/api/invoices/{invoice['id']}/cancel").get_json()
    assert cancelled["status"] == "cancelled"

    title = client.get("/api/titles").get_json()[0]
    assert title["status"] == "cancelled"
    catalog = client.get("/api/catalog").get_json()
    assert catalog[0]["stock_qty"] == "10"
    entries = client.get("/api/time-entries").get_json()
    assert entries[0]["invoice_id"] is None


def test_delete_draft_invoice_frees_entry(client):
    _, fav, product, entry = _setup_invoice(client)
    invoice = client.post(
        "/api/invoices", json=_invoice_payload(fav["id"], product["id"], entry["id"])
    ).get_json()
    assert client.delete(f"/api/invoices/{invoice['id']}").status_code == 200
    entries = client.get("/api/time-entries").get_json()
    assert entries and entries[0]["invoice_id"] is None


def test_customer_statement_and_invoice_print(client):
    _, fav, product, entry = _setup_invoice(client)
    invoice = client.post(
        "/api/invoices", json=_invoice_payload(fav["id"], product["id"], entry["id"])
    ).get_json()
    client.post(f"/api/invoices/{invoice['id']}/emit")

    statement = client.get(f"/api/invoices/statement/{fav['id']}")
    assert statement.status_code == 200
    body = statement.get_json()
    assert body["favorecido"]["id"] == fav["id"]
    assert body["totals"]["receivable_open"] == 29000
    assert body["totals"]["open_count"] == 1
    assert body["invoices"][0]["status"] == "open"

    html = client.get(f"/reports/invoice?id={invoice['id']}")
    assert html.status_code == 200
    text = html.get_data(as_text=True)
    assert "Fatura #" in text
    assert "290" in text  # total formatado em R$

    html2 = client.get(f"/reports/customer-statement?favorecido_id={fav['id']}")
    assert html2.status_code == 200
    assert "Demonstrativo" in html2.get_data(as_text=True)


def test_pix_payload_format():
    payload = build_pix_payload(
        pix_key="loja@exemplo.com",
        amount_cents=12345,
        txid="FATURA42",
        receiver_name="Loja Teste",
        receiver_city="São Paulo",
    )
    assert payload.startswith("000201")
    assert "BR.GOV.BCB.PIX" in payload
    assert "5406123.45" in payload
    assert "FATURA42" in payload
    assert payload[-4:] == crc16_ccitt(payload[:-4])


def test_pix_payload_requires_key_and_positive_amount():
    with pytest.raises(ValueError):
        build_pix_payload(pix_key="", amount_cents=100, txid="X")
    with pytest.raises(ValueError):
        build_pix_payload(pix_key="a@b.com", amount_cents=0, txid="X")
