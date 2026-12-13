"""Títulos recorrentes: séries de parcelas (consórcio, financiamento etc.)."""

from __future__ import annotations

import pytest

from money99.domain.title import (
    RecurrenceKind,
    Title,
    add_interval,
    build_series,
)


def make_title(**overrides) -> Title:
    data = {
        "type": "payable",
        "description": "consórcio",
        "amount": 50000,
        "due_date": "2026-01-31",
    }
    data.update(overrides)
    return Title(**data)


def create_account(client):
    res = client.post(
        "/api/accounts",
        json={"name": "BANCO", "type": "bank", "initial_balance": 100000},
    )
    assert res.status_code == 201
    return res.get_json()


def test_add_interval_handles_month_end_and_leap_years():
    assert add_interval("2026-01-31", "monthly", 1) == "2026-02-28"
    assert add_interval("2026-01-31", "monthly", 2) == "2026-03-31"
    assert add_interval("2024-01-31", "monthly", 1) == "2024-02-29"
    assert add_interval("2024-02-29", "annual", 1) == "2025-02-28"
    assert add_interval("2026-11-30", "quarterly", 1) == "2027-02-28"
    assert add_interval("2026-01-01", "weekly", 1) == "2026-01-08"
    assert add_interval("2026-01-01", "biweekly", 1) == "2026-01-15"


def test_add_interval_rejects_invalid_interval():
    with pytest.raises(ValueError):
        add_interval("2026-01-01", "daily")


def test_build_series_materializes_installments():
    items = build_series(
        make_title(),
        interval="monthly",
        count=3,
        recurrence_id="serie-1",
        kind=RecurrenceKind.CONSORTIUM,
    )
    assert [item.due_date for item in items] == [
        "2026-01-31",
        "2026-02-28",
        "2026-03-31",
    ]
    assert [item.installment_no for item in items] == [1, 2, 3]
    assert {item.installment_total for item in items} == {3}
    assert {item.recurrence_id for item in items} == {"serie-1"}
    assert {item.recurrence_kind for item in items} == {RecurrenceKind.CONSORTIUM}
    assert {item.recurrence_interval for item in items} == {"monthly"}
    assert all(item.id is None for item in items)


def test_build_series_validates_count_interval_and_kind():
    base = make_title()
    with pytest.raises(ValueError):
        build_series(base, interval="monthly", count=1, recurrence_id="x")
    with pytest.raises(ValueError):
        build_series(base, interval="", count=2, recurrence_id="x")
    with pytest.raises(ValueError):
        build_series(base, interval="daily", count=2, recurrence_id="x")
    with pytest.raises(ValueError):
        build_series(base, interval="monthly", count=2, recurrence_id="x", kind="invalid")
    with pytest.raises(ValueError):
        build_series(base, interval="monthly", count=2, recurrence_id="")
    with pytest.raises(ValueError):
        build_series(base, interval="monthly", count=601, recurrence_id="x")


def test_title_installment_validation():
    with pytest.raises(ValueError):
        make_title(installment_total=3)
    with pytest.raises(ValueError):
        make_title(
            recurrence_id="x",
            installment_total=3,
            recurrence_interval="monthly",
            installment_no=4,
        )

    title = make_title(
        recurrence_id="x",
        installment_total=3,
        recurrence_interval="monthly",
        installment_no=1,
    )
    assert title.recurrence_kind == RecurrenceKind.OTHER


def test_create_title_series(client):
    res = client.post(
        "/api/titles/series",
        json={
            "type": "payable",
            "description": "consórcio do carro",
            "amount": 50000,
            "due_date": "2026-01-31",
            "recurrence_kind": "consortium",
            "interval": "monthly",
            "installments": 3,
        },
    )
    assert res.status_code == 201
    body = res.get_json()
    assert body["recurrence_id"]
    assert [item["due_date"] for item in body["items"]] == [
        "2026-01-31",
        "2026-02-28",
        "2026-03-31",
    ]
    assert [item["installment_no"] for item in body["items"]] == [1, 2, 3]
    assert {item["installment_total"] for item in body["items"]} == {3}
    assert {item["recurrence_kind"] for item in body["items"]} == {"consortium"}
    assert {item["recurrence_interval"] for item in body["items"]} == {"monthly"}
    assert body["items"][0]["description"] == "CONSÓRCIO DO CARRO"

    listed = client.get("/api/titles").get_json()
    assert len(listed) == 3
    assert {item["recurrence_id"] for item in listed} == {body["recurrence_id"]}


def test_single_title_keeps_default_recurrence_fields(client):
    res = client.post(
        "/api/titles",
        json={
            "type": "payable",
            "description": "energia",
            "amount": 25000,
            "due_date": "2026-06-10",
        },
    )
    assert res.status_code == 201
    title = res.get_json()
    assert title["recurrence_id"] == ""
    assert title["recurrence_kind"] == ""
    assert title["recurrence_interval"] == ""
    assert title["installment_no"] == 1
    assert title["installment_total"] == 1


def test_delete_title_series_keeps_paid_installments(client):
    account = create_account(client)
    res = client.post(
        "/api/titles/series",
        json={
            "type": "payable",
            "description": "financiamento",
            "amount": 10000,
            "due_date": "2026-01-10",
            "recurrence_kind": "financing",
            "interval": "monthly",
            "installments": 3,
            "account_id": account["id"],
        },
    )
    assert res.status_code == 201
    body = res.get_json()
    first = body["items"][0]

    paid = client.post(
        f"/api/titles/{first['id']}/pay",
        json={"paid_date": "2026-01-10", "amount": 10000},
    )
    assert paid.status_code == 200

    deleted = client.delete(f"/api/titles/series/{body['recurrence_id']}")
    assert deleted.status_code == 200
    assert deleted.get_json()["deleted"] == 2
    assert deleted.get_json()["kept"] == 1

    remaining = client.get("/api/titles").get_json()
    assert len(remaining) == 1
    assert remaining[0]["status"] == "paid"

    transactions = client.get(
        f"/api/transactions?account_id={account['id']}"
    ).get_json()
    assert transactions[0]["description"] == "FINANCIAMENTO (PARCELA 1/3)"


@pytest.mark.parametrize(
    "payload",
    [
        {"interval": "monthly", "installments": 1},
        {"interval": "daily", "installments": 2},
        {"interval": "monthly", "installments": 2, "recurrence_kind": "invalid"},
    ],
)
def test_title_series_rejects_invalid_recurrence(client, payload):
    res = client.post(
        "/api/titles/series",
        json={
            "type": "payable",
            "description": "teste",
            "amount": 1000,
            "due_date": "2026-01-01",
            **payload,
        },
    )
    assert res.status_code == 400


def test_title_series_rejects_unknown_account(client):
    res = client.post(
        "/api/titles/series",
        json={
            "type": "payable",
            "description": "teste",
            "amount": 1000,
            "due_date": "2026-01-01",
            "interval": "monthly",
            "installments": 2,
            "account_id": 9999,
        },
    )
    assert res.status_code == 404


def test_delete_unknown_series_returns_404(client):
    assert client.delete("/api/titles/series/nao-existe").status_code == 404
