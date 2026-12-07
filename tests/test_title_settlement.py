"""Baixa de títulos por conciliação com transações importadas."""

from __future__ import annotations


def create_account(client, name="BANCO"):
    res = client.post(
        "/api/accounts",
        json={"name": name, "type": "bank", "initial_balance": 100000},
    )
    assert res.status_code == 201
    return res.get_json()


def create_title(client, *, amount=10000, due_date="2026-05-10", type="payable", **extra):
    res = client.post(
        "/api/titles",
        json={
            "type": type,
            "description": "ENERGIA",
            "amount": amount,
            "due_date": due_date,
            **extra,
        },
    )
    assert res.status_code == 201
    return res.get_json()


def create_txn(client, account_id, *, amount=-10000, date="2026-05-10", description="PAGAMENTO"):
    res = client.post(
        "/api/transactions",
        json={
            "date": date,
            "account_id": account_id,
            "amount": amount,
            "description": description,
        },
    )
    assert res.status_code == 201
    return res.get_json()


def settle(client, txn_id, title_id):
    return client.post(
        f"/api/transactions/{txn_id}/settle", json={"title_id": title_id}
    )


def get_title(client, title_id):
    return next(
        t for t in client.get("/api/titles").get_json() if t["id"] == title_id
    )


def test_settle_imported_transaction_marks_title_paid(client):
    account = create_account(client)
    title = create_title(client, account_id=account["id"])
    txn = create_txn(client, account["id"])

    candidates = client.get(
        f"/api/titles/candidates?amount=-10000&account_id={account['id']}"
        "&date=2026-05-10"
    ).get_json()
    assert [c["id"] for c in candidates] == [title["id"]]
    assert candidates[0]["remaining"] == 10000

    res = settle(client, txn["id"], title["id"])
    assert res.status_code == 200

    paid = get_title(client, title["id"])
    assert paid["status"] == "paid"
    assert paid["paid_amount"] == 10000
    assert paid["paid_date"] == "2026-05-10"

    linked = client.get(
        f"/api/transactions?account_id={account['id']}"
    ).get_json()[0]
    assert linked["title_id"] == title["id"]
    assert linked["reconciled"] is True

    # Título pago não aparece mais como previsão nem como candidato.
    assert client.get("/api/titles/candidates?amount=-10000").get_json() == []


def test_partial_settlements_until_paid(client):
    account = create_account(client)
    title = create_title(client, account_id=account["id"], amount=10000)
    first = create_txn(client, account["id"], amount=-4000)
    second = create_txn(client, account["id"], amount=-6000, date="2026-05-11")

    assert settle(client, first["id"], title["id"]).status_code == 200
    partial = get_title(client, title["id"])
    assert partial["status"] == "partial"
    assert partial["paid_amount"] == 4000

    candidates = client.get("/api/titles/candidates?amount=-6000").get_json()
    assert candidates[0]["remaining"] == 6000

    assert settle(client, second["id"], title["id"]).status_code == 200
    paid = get_title(client, title["id"])
    assert paid["status"] == "paid"
    assert paid["paid_amount"] == 10000


def test_settle_validates_sign_amount_and_account(client):
    account = create_account(client)
    other = create_account(client, "OUTRA")
    payable = create_title(client, account_id=account["id"], amount=5000)
    receivable = create_title(
        client, account_id=account["id"], amount=5000, type="receivable"
    )

    wrong_sign = create_txn(client, account["id"], amount=5000)
    assert settle(client, wrong_sign["id"], payable["id"]).status_code == 400
    assert get_title(client, payable["id"])["status"] == "open"

    too_big = create_txn(client, account["id"], amount=-6000)
    assert settle(client, too_big["id"], payable["id"]).status_code == 400
    assert get_title(client, payable["id"])["status"] == "open"

    wrong_account = create_txn(client, other["id"], amount=-5000)
    assert settle(client, wrong_account["id"], payable["id"]).status_code == 400
    assert get_title(client, payable["id"])["status"] == "open"

    assert settle(client, wrong_sign["id"], receivable["id"]).status_code == 200


def test_unsettle_and_delete_revert_title(client):
    account = create_account(client)
    title = create_title(client, account_id=account["id"])
    txn = create_txn(client, account["id"])
    assert settle(client, txn["id"], title["id"]).status_code == 200

    res = client.post(f"/api/transactions/{txn['id']}/unsettle")
    assert res.status_code == 200
    reopened = get_title(client, title["id"])
    assert reopened["status"] == "open"
    assert reopened["paid_amount"] == 0
    released = client.get(
        f"/api/transactions?account_id={account['id']}"
    ).get_json()[0]
    assert released["title_id"] is None
    assert released["reconciled"] is False

    assert settle(client, txn["id"], title["id"]).status_code == 200
    assert client.delete(f"/api/transactions/{txn['id']}").status_code == 200
    after_delete = get_title(client, title["id"])
    assert after_delete["status"] == "open"
    assert after_delete["paid_amount"] == 0


def test_edit_linked_transaction_keeps_title_consistent(client):
    account = create_account(client)
    title = create_title(client, account_id=account["id"])
    txn = create_txn(client, account["id"])
    assert settle(client, txn["id"], title["id"]).status_code == 200

    def update_amount(amount):
        return client.put(
            f"/api/transactions/{txn['id']}",
            json={
                "date": txn["date"],
                "description": txn["description"],
                "account_id": account["id"],
                "amount": amount,
                "category_id": None,
            },
        )

    assert update_amount(-4000).status_code == 200
    partial = get_title(client, title["id"])
    assert partial["status"] == "partial"
    assert partial["paid_amount"] == 4000

    assert update_amount(-12000).status_code == 400
    assert get_title(client, title["id"])["paid_amount"] == 4000

    assert update_amount(-10000).status_code == 200
    assert get_title(client, title["id"])["status"] == "paid"


def test_pay_with_account_links_created_transaction(client):
    account = create_account(client)
    title = create_title(client, account_id=account["id"], amount=5000)
    res = client.post(
        f"/api/titles/{title['id']}/pay",
        json={"paid_date": "2026-05-10", "amount": 5000},
    )
    assert res.status_code == 200
    assert res.get_json()["status"] == "paid"

    txns = client.get(
        f"/api/transactions?account_id={account['id']}"
    ).get_json()
    assert len(txns) == 1
    assert txns[0]["title_id"] == title["id"]
    assert txns[0]["reconciled"] is True
