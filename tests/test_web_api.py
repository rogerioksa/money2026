"""Regressão ponta-a-ponta da API REST (contas, categorias, transações)."""

from __future__ import annotations


def create_account(client, name="BANCO", type_="bank", initial=100000):
    res = client.post("/api/accounts", json={"name": name, "type": type_,
                                             "initial_balance": initial})
    assert res.status_code == 201
    return res.get_json()


def expense_category(client):
    res = client.get("/api/categories?kind=expense")
    return res.get_json()[0]


def income_category(client):
    res = client.get("/api/categories?kind=income")
    return res.get_json()[0]


def test_accounts_crud(client):
    account = create_account(client)
    assert account["balance"] == 100000

    res = client.get("/api/accounts")
    assert len(res.get_json()) == 1

    res = client.put(f"/api/accounts/{account['id']}",
                     json={"name": "Banco Inter", "type": "bank",
                           "initial_balance": 50000, "active": True})
    assert res.status_code == 200
    assert res.get_json()["name"] == "BANCO INTER"
    assert res.get_json()["balance"] == 50000

    res = client.delete(f"/api/accounts/{account['id']}")
    assert res.status_code == 200
    assert client.get("/api/accounts").get_json() == []


def test_account_update_without_initial_balance_preserves_value(client):
    account = create_account(client, initial=12345)
    res = client.put(f"/api/accounts/{account['id']}", json={
        "name": "Conta sem ajuste inicial",
        "type": "bank",
        "active": True,
        "credit_limit": 1000,
    })
    assert res.status_code == 200
    body = res.get_json()
    assert body["initial_balance"] == 12345
    assert body["balance"] == 12345


def test_account_balance_ignores_future_transactions(client):
    account = create_account(client)
    cat = expense_category(client)
    res = client.post("/api/transactions", json={
        "date": "2200-01-01", "description": "Futuro", "account_id": account["id"],
        "amount": -1234, "category_id": cat["id"],
    })
    assert res.status_code == 201

    body = client.get(f"/api/accounts/{account['id']}/balance").get_json()
    assert body == {"balance": 100000, "future": -1234}
    listed = client.get("/api/accounts").get_json()[0]
    assert listed["balance"] == 100000
    assert listed["future"] == -1234


def test_account_balance_as_of(client):
    account = create_account(client)
    cat = expense_category(client)

    client.post("/api/transactions", json={
        "date": "2026-10-01", "description": "Despesa 1", "account_id": account["id"],
        "amount": -1000, "category_id": cat["id"],
    })
    client.post("/api/transactions", json={
        "date": "2026-10-03", "description": "Despesa 2", "account_id": account["id"],
        "amount": -500, "category_id": cat["id"],
    })

    body = client.get(f"/api/accounts/{account['id']}/balance?as_of=2026-10-01").get_json()
    assert body["balance"] == 99000


def test_account_validation_errors(client):
    res = client.post("/api/accounts", json={"name": "  "})
    assert res.status_code == 400
    res = client.post("/api/accounts", json={"name": "X", "type": "crypto"})
    assert res.status_code == 400
    res = client.get("/api/accounts/999")
    assert res.status_code == 404


def test_categories_seeded_and_filterable(client):
    all_cats = client.get("/api/categories").get_json()
    assert len(all_cats) == 12
    expense = client.get("/api/categories?kind=expense").get_json()
    assert all(c["kind"] == "expense" for c in expense)
    res = client.post("/api/categories", json={"name": "Pets", "kind": "expense"})
    assert res.status_code == 201
    res = client.post("/api/categories", json={"name": "X", "kind": "invalido"})
    assert res.status_code == 400


def test_transaction_crud_and_balance(client):
    account = create_account(client)
    cat = expense_category(client)

    res = client.post("/api/transactions", json={
        "date": "2026-10-05", "description": "MERCADO", "account_id": account["id"],
        "amount": -4532, "category_id": cat["id"],
    })
    assert res.status_code == 201
    txn = res.get_json()
    assert txn["amount"] == -4532

    res = client.get(f"/api/accounts/{account['id']}/balance")
    assert res.get_json()["balance"] == 100000 - 4532

    res = client.put(f"/api/transactions/{txn['id']}", json={
        "date": "2026-10-06", "description": "Mercado pão", "account_id": account["id"],
        "amount": -5000, "category_id": cat["id"],
    })
    assert res.status_code == 200
    assert res.get_json()["amount"] == -5000

    res = client.delete(f"/api/transactions/{txn['id']}")
    assert res.status_code == 200
    assert client.get("/api/transactions").get_json() == []


def test_transaction_validation_via_api(client):
    account = create_account(client)
    cat = expense_category(client)

    # sem categoria é permitido (pendente de categorização)
    res = client.post("/api/transactions", json={
        "date": "2026-10-05", "account_id": account["id"], "amount": -100,
    })
    assert res.status_code == 201

    res = client.post("/api/transactions", json={
        "date": "19/10/2026", "account_id": account["id"], "amount": -100,
        "category_id": cat["id"],
    })
    assert res.status_code == 400  # data não-ISO

    res = client.post("/api/transactions", json={
        "date": "2026-10-05", "account_id": account["id"], "amount": 0,
        "category_id": cat["id"],
    })
    assert res.status_code == 400  # zero

    res = client.post("/api/transactions", json={
        "date": "2026-10-05", "account_id": 999, "amount": -100,
        "category_id": cat["id"],
    })
    assert res.status_code == 400


def test_transfer_via_api(client):
    checking = create_account(client, "Conta")
    savings = create_account(client, "Poupança", initial=0)

    res = client.post("/api/transactions", json={
        "date": "2026-10-10", "account_id": checking["id"], "amount": -30000,
        "transfer_account_id": savings["id"],
    })
    assert res.status_code == 201

    assert client.get(f"/api/accounts/{checking['id']}/balance").get_json()["balance"] == 70000
    assert client.get(f"/api/accounts/{savings['id']}/balance").get_json()["balance"] == 30000

    # transferência aparece no extrato das duas contas
    res = client.get(f"/api/transactions?account_id={savings['id']}")
    assert len(res.get_json()) == 1


def test_splits_via_api(client):
    account = create_account(client)
    cats = {c["name"]: c for c in client.get("/api/categories?kind=expense").get_json()}

    res = client.post("/api/transactions", json={
        "date": "2026-10-07", "account_id": account["id"], "amount": -9000,
        "description": "Viagem",
        "splits": [
            {"category_id": cats["TRANSPORTE"]["id"], "amount": -6000},
            {"category_id": cats["LAZER"]["id"], "amount": -3000},
        ],
    })
    assert res.status_code == 201

    res = client.get(f"/api/transactions?category_id={cats['LAZER']['id']}")
    assert len(res.get_json()) == 1
    res = client.get(f"/api/transactions?category_id={cats['SAÚDE']['id']}")
    assert res.get_json() == []


def test_transaction_filters(client):
    account = create_account(client)
    other = create_account(client, "Outra", initial=0)
    cat = expense_category(client)
    for date in ("2026-09-30", "2026-10-15", "2026-11-02"):
        client.post("/api/transactions", json={
            "date": date, "account_id": account["id"], "amount": -100,
            "category_id": cat["id"],
        })

    res = client.get("/api/transactions?start=2026-10-01&end=2026-10-31")
    assert len(res.get_json()) == 1

    res = client.get(f"/api/transactions?account_id={other['id']}")
    assert res.get_json() == []


def test_reconcile_endpoint(client):
    account = create_account(client)
    cat = expense_category(client)
    txn = client.post("/api/transactions", json={
        "date": "2026-10-05", "account_id": account["id"], "amount": -1000,
        "category_id": cat["id"],
    }).get_json()

    res = client.post(f"/api/transactions/{txn['id']}/reconcile", json={"reconciled": True})
    assert res.status_code == 200

    res = client.get("/api/transactions?reconciled=1")
    assert len(res.get_json()) == 1
    res = client.get("/api/transactions?reconciled=0")
    assert res.get_json() == []


def test_cannot_delete_account_with_transactions(client):
    account = create_account(client)
    cat = expense_category(client)
    client.post("/api/transactions", json={
        "date": "2026-10-05", "account_id": account["id"], "amount": -100,
        "category_id": cat["id"],
    })
    res = client.delete(f"/api/accounts/{account['id']}")
    assert res.status_code == 400


def test_persist_across_app_instances(tmp_path):
    """Dados persistem no SQLite entre 'reinícios' do app."""
    from money99.app import create_app

    db_file = tmp_path / "persist.sqlite"
    app1 = create_app(str(db_file))
    app1.config["TESTING"] = True
    c1 = app1.test_client()
    c1.post("/api/auth/setup", json={"username": "tester", "password": "senha123"})
    res = c1.post("/api/accounts", json={"name": "BANCO", "type": "bank"})
    assert res.status_code == 201

    app2 = create_app(str(db_file))
    app2.config["TESTING"] = True
    c2 = app2.test_client()
    c2.post("/api/auth/login", json={"username": "tester", "password": "senha123"})
    accounts = c2.get("/api/accounts").get_json()
    assert len(accounts) == 1
    assert accounts[0]["name"] == "BANCO"


def test_spellchecker_assets_are_bundled(client):
    """O corretor offline depende dos JS, do dicionário VERO e do WASM."""
    page = client.get("/").get_data(as_text=True)
    assert "js/spellcheck.js" in page
    # O módulo precisa estar carregado antes do app.js.
    assert page.index("js/spellcheck.js") < page.index("js/app.js")

    for asset in (
        "js/spellcheck.js",
        "js/spellcheck-worker.js",
        "dict/pt_BR.aff",
        "dict/pt_BR.dic",
        "vendor/hunspell/hunspell.js",
    ):
        res = client.get(f"/static/{asset}")
        assert res.status_code == 200, asset
        assert len(res.data) > 1000, asset


def test_purpose_cycle_flow(client):
    assert client.get("/api/purpose").get_json() == {"cycle": None}

    res = client.put("/api/purpose", json={
        "text": "meu propósito",
        "reason": "porque sim",
    })
    assert res.status_code == 200
    cycle = res.get_json()["cycle"]
    assert cycle["text"] == "MEU PROPÓSITO"
    assert cycle["reason"] == "PORQUE SIM"
    assert cycle["day"] == 1
    assert cycle["cycle_days"] == 90
    assert cycle["days_left"] == 89

    res = client.post("/api/purpose/checkin", json={"slot": "morning"})
    assert res.status_code == 200
    cycle = res.get_json()["cycle"]
    assert cycle["today_slots"] == ["morning"]
    assert cycle["total_checkins"] == 1
    assert cycle["streak"] == 0

    res = client.post("/api/purpose/checkin", json={"slot": "evening"})
    cycle = res.get_json()["cycle"]
    assert cycle["complete_days"] == 1
    assert cycle["streak"] == 1

    res = client.delete("/api/purpose/checkin?slot=evening")
    assert res.status_code == 200
    cycle = res.get_json()["cycle"]
    assert cycle["today_slots"] == ["morning"]
    assert cycle["complete_days"] == 0

    res = client.post("/api/purpose/restart")
    assert res.status_code == 200
    cycle = res.get_json()["cycle"]
    assert cycle["total_checkins"] == 0
    assert cycle["day"] == 1


def test_purpose_requires_cycle_before_checkin(client):
    assert client.post("/api/purpose/checkin", json={"slot": "morning"}).status_code == 400
    assert client.post("/api/purpose/restart").status_code == 400


def test_purpose_validates_checkin(client):
    client.put("/api/purpose", json={"text": "meta"})
    assert client.post(
        "/api/purpose/checkin", json={"slot": "afternoon"}
    ).status_code == 400
    assert client.post(
        "/api/purpose/checkin", json={"slot": "morning", "date": "2200-01-01"}
    ).status_code == 400
    assert client.post(
        "/api/purpose/checkin", json={"slot": "morning", "date": "2020-01-01"}
    ).status_code == 400


def test_purpose_is_scoped_by_profile(client):
    client.put("/api/purpose", json={"text": "pessoal"})

    created = client.post(
        "/api/profiles", json={"name": "Empresa", "kind": "personal"}
    ).get_json()
    client.put("/api/auth/profile", json={"profile_id": created["id"]})
    assert client.get("/api/purpose").get_json() == {"cycle": None}

    client.put("/api/purpose", json={"text": "empresa"})
    assert client.get("/api/purpose").get_json()["cycle"]["text"] == "EMPRESA"

    profiles = client.get("/api/profiles").get_json()
    personal = next(p for p in profiles if p["name"] == "PESSOAL")
    client.put("/api/auth/profile", json={"profile_id": personal["id"]})
    assert client.get("/api/purpose").get_json()["cycle"]["text"] == "PESSOAL"


def test_category_subcategory_parent_validation(client):
    cats = client.get("/api/categories").get_json()
    food = next(c for c in cats if c["name"] == "ALIMENTAÇÃO")
    salary = next(c for c in cats if c["name"] == "SALÁRIO")

    created = client.post("/api/categories", json={
        "name": "Restaurante", "kind": "expense", "parent_id": food["id"],
    })
    assert created.status_code == 201
    assert created.get_json()["parent_id"] == food["id"]

    # Pai de outro tipo (receita x despesa) é recusado.
    bad_kind = client.post("/api/categories", json={
        "name": "Errada", "kind": "expense", "parent_id": salary["id"],
    })
    assert bad_kind.status_code == 400

    missing = client.post("/api/categories", json={
        "name": "Órfã", "kind": "expense", "parent_id": 99999,
    })
    assert missing.status_code == 404

