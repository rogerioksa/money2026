"""Fase 2: sessões formais de conciliação (saldo do extrato + trava)."""

from __future__ import annotations


def _setup(client):
    account = client.post("/api/accounts", json={
        "name": "BANCO", "type": "bank", "initial_balance": 0,
    }).get_json()
    cats = {c["name"]: c for c in client.get("/api/categories").get_json()}
    t1 = client.post("/api/transactions", json={
        "date": "2026-01-05", "account_id": account["id"], "amount": -10000,
        "category_id": cats["ALIMENTAÇÃO"]["id"] if "ALIMENTAÇÃO" in cats else None,
        "description": "COMPRA",
    }).get_json()
    t2 = client.post("/api/transactions", json={
        "date": "2026-02-01", "account_id": account["id"], "amount": 50000,
        "description": "SALARIO",
    }).get_json()
    return account, t1, t2


def test_reconcile_session_lifecycle_and_lock(client):
    account, t1, t2 = _setup(client)
    created = client.post("/api/reconcile/sessions", json={
        "account_id": account["id"], "statement_date": "2026-02-28",
        "statement_balance": 40000,
    })
    assert created.status_code == 201
    session = created.get_json()
    assert session["status"] == "open"
    assert session["pending_count_up_to"] == 2
    assert session["difference"] == 40000

    # Segunda sessão aberta para a mesma conta é recusada.
    dup = client.post("/api/reconcile/sessions", json={
        "account_id": account["id"], "statement_date": "2026-03-31",
        "statement_balance": 40000,
    })
    assert dup.status_code == 400

    # Fechar com pendentes até a data do extrato é recusado.
    assert client.post(f"/api/reconcile/sessions/{session['id']}/close").status_code == 400

    reconciled = client.post(f"/api/reconcile/sessions/{session['id']}/reconcile", json={})
    assert reconciled.status_code == 200
    body = reconciled.get_json()
    assert body["pending_count_up_to"] == 0
    assert body["reconciled_total_up_to"] == 40000
    assert body["difference"] == 0

    closed = client.post(f"/api/reconcile/sessions/{session['id']}/close")
    assert closed.status_code == 200
    assert closed.get_json()["status"] == "closed"
    assert closed.get_json()["closed_at"]

    # Transação de período fechado fica travada: editar/excluir/desconciliar falham.
    edited = client.put(f"/api/transactions/{t1['id']}", json={
        "date": "2026-01-05", "account_id": account["id"], "amount": -11000,
        "description": "COMPRA EDITADA", "reconciled": True,
    })
    assert edited.status_code == 400
    assert client.delete(f"/api/transactions/{t1['id']}").status_code == 400
    assert client.post(f"/api/transactions/{t1['id']}/reconcile", json={
        "reconciled": False,
    }).status_code == 400

    # Reabrir destrava.
    reopened = client.post(f"/api/reconcile/sessions/{session['id']}/reopen")
    assert reopened.status_code == 200
    assert reopened.get_json()["status"] == "open"
    assert client.post(f"/api/transactions/{t1['id']}/reconcile", json={
        "reconciled": False,
    }).status_code == 200

    # Com um pendente de novo, fechar volta a ser recusado.
    assert client.post(f"/api/reconcile/sessions/{session['id']}/close").status_code == 400


def test_manual_reconcile_stamps_reconciled_at(client):
    account, t1, _ = _setup(client)
    res = client.post(f"/api/transactions/{t1['id']}/reconcile", json={"reconciled": True})
    assert res.status_code == 200
    txns = client.get("/api/transactions?account_id=" + str(account["id"])).get_json()
    mine = next(t for t in txns if t["id"] == t1["id"])
    assert mine["reconciled"] is True
    assert mine["reconciled_at"]
    assert mine["reconcile_session_id"] is None
