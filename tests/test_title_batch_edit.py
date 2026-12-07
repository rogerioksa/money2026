"""Edição em lote de títulos/parcelas a vencer."""

from __future__ import annotations


def create_category(client, name, kind="expense"):
    res = client.post("/api/categories", json={"name": name, "kind": kind})
    assert res.status_code == 201
    return res.get_json()


def create_account(client, name="BANCO"):
    res = client.post(
        "/api/accounts",
        json={"name": name, "type": "bank", "initial_balance": 100000},
    )
    assert res.status_code == 201
    return res.get_json()


def create_title(client, *, due_date="2026-05-10", amount=10000, **extra):
    res = client.post(
        "/api/titles",
        json={
            "type": "payable",
            "description": "ENERGIA",
            "amount": amount,
            "due_date": due_date,
            **extra,
        },
    )
    assert res.status_code == 201
    return res.get_json()


def create_series(client, *, count=3, **extra):
    res = client.post(
        "/api/titles/series",
        json={
            "type": "payable",
            "description": "CONSORCIO",
            "amount": 50000,
            "due_date": "2026-06-10",
            "recurrence_kind": "consortium",
            "interval": "monthly",
            "installments": count,
            **extra,
        },
    )
    assert res.status_code == 201
    return res.get_json()["items"]


def get_titles(client):
    return {t["id"]: t for t in client.get("/api/titles").get_json()}


def batch_edit(client, ids, changes):
    return client.post("/api/titles/batch-edit", json={"ids": ids, "changes": changes})


def test_batch_edit_series_category_due_shift_and_description(client):
    old_cat = create_category(client, "Moradia antiga")
    new_cat = create_category(client, "Moradia nova")
    items = create_series(client, category_id=old_cat["id"])
    other = create_title(
        client, description="OUTRO", due_date="2026-06-15", category_id=old_cat["id"]
    )

    res = batch_edit(
        client,
        [item["id"] for item in items],
        {
            "category_id": new_cat["id"],
            "due_date_shift_days": 5,
            "description": "CONSORCIO RENEGOCIADO",
        },
    )

    assert res.status_code == 200
    body = res.get_json()
    assert body["updated"] == 3
    titles = get_titles(client)
    for item in items:
        updated = titles[item["id"]]
        assert updated["category_id"] == new_cat["id"]
        assert updated["description"] == "CONSORCIO RENEGOCIADO"
    due_dates = [titles[item["id"]]["due_date"] for item in items]
    assert due_dates == ["2026-06-15", "2026-07-15", "2026-08-15"]

    untouched = titles[other["id"]]
    assert untouched["category_id"] == old_cat["id"]
    assert untouched["due_date"] == "2026-06-15"
    assert untouched["description"] == "OUTRO"


def test_batch_edit_clears_category_and_sets_account(client):
    cat = create_category(client, "Lazer")
    account = create_account(client)
    title = create_title(client, category_id=cat["id"])

    res = batch_edit(
        client, [title["id"]], {"category_id": None, "account_id": account["id"]}
    )

    assert res.status_code == 200
    updated = get_titles(client)[title["id"]]
    assert updated["category_id"] is None
    assert updated["account_id"] == account["id"]


def test_batch_edit_dedupes_ids(client):
    title = create_title(client)

    res = batch_edit(client, [title["id"], title["id"]], {"description": "NOVO NOME"})

    assert res.status_code == 200
    assert res.get_json()["updated"] == 1
    assert get_titles(client)[title["id"]]["description"] == "NOVO NOME"


def test_batch_edit_rejects_paid_title_and_keeps_others(client):
    open_title = create_title(client, due_date="2026-05-10")
    paid_title = create_title(client, due_date="2026-05-11")
    pay = client.post(
        f"/api/titles/{paid_title['id']}/pay", json={"amount": 10000}
    )
    assert pay.status_code == 200
    assert pay.get_json()["status"] == "paid"

    res = batch_edit(
        client,
        [open_title["id"], paid_title["id"]],
        {"description": "NAO PODE"},
    )

    assert res.status_code == 400
    titles = get_titles(client)
    assert titles[open_title["id"]]["description"] == "ENERGIA"
    assert titles[paid_title["id"]]["description"] == "ENERGIA"


def test_batch_edit_amount_and_paid_guard(client):
    title = create_title(client, amount=10000)

    res = batch_edit(client, [title["id"]], {"amount": 12000})
    assert res.status_code == 200
    assert get_titles(client)[title["id"]]["amount"] == 12000

    pay = client.post(f"/api/titles/{title['id']}/pay", json={"amount": 8000})
    assert pay.status_code == 200
    assert pay.get_json()["status"] == "partial"

    res = batch_edit(client, [title["id"]], {"amount": 5000})
    assert res.status_code == 400
    assert get_titles(client)[title["id"]]["amount"] == 12000

    res = batch_edit(client, [title["id"]], {"amount": 9000})
    assert res.status_code == 200
    assert get_titles(client)[title["id"]]["amount"] == 9000


def test_batch_edit_validates_input(client):
    title = create_title(client)

    assert batch_edit(client, [], {"description": "X"}).status_code == 400
    assert batch_edit(client, [title["id"]], {}).status_code == 400
    assert (
        batch_edit(
            client, [title["id"]], {"due_date_shift_days": 0}
        ).status_code
        == 400
    )
    assert (
        batch_edit(client, [title["id"]], {"status": "paid"}).status_code == 400
    )
    assert (
        batch_edit(client, [title["id"]], {"amount": 0}).status_code == 400
    )
    assert (
        batch_edit(client, [title["id"]], {"category_id": 99999}).status_code
        == 404
    )
    assert (
        batch_edit(client, [99999], {"description": "X"}).status_code == 404
    )
