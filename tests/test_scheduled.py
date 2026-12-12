"""Fase 2: transações recorrentes agendadas (Bills & Deposits)."""

from __future__ import annotations

from datetime import date, timedelta

from money99.db.repository import Repository
from money99.db.session import connect, init_db, make_session
from money99.domain.account import Account
from money99.domain.scheduled import ScheduledTransaction
from money99.services.reports import cash_flow_forecast
from money99.services.schedules import materialize_due, occurrence_dates


def _repo(tmp_path):
    engine = connect(tmp_path / "sched.sqlite")
    init_db(engine)
    session = make_session(engine)
    repo = Repository(session)
    account = repo.add_account(Account(name="BANCO", type="bank", initial_balance=0))
    return repo, account


def test_materialize_monthly_anchor_and_end(tmp_path):
    repo, account = _repo(tmp_path)
    template = repo.add_scheduled(ScheduledTransaction(
        account_id=account.id, amount=-5000, next_date="2026-01-31",
        description="ALUGUEL", frequency="monthly", total_count=3,
    ))
    result = materialize_due(repo, today=date(2026, 4, 15))
    assert result["created_transactions"] == 3

    dates = sorted(t.date for t in repo.list_transactions())
    assert dates == ["2026-01-31", "2026-02-28", "2026-03-31"]

    updated = repo.get_scheduled(template.id)
    assert updated.generated_count == 3
    assert updated.active is False
    assert updated.next_date == "2026-04-30"


def test_occurrence_dates_respect_weekly_and_count():
    template = ScheduledTransaction(
        account_id=1, amount=-1000, next_date="2026-01-05",
        frequency="weekly", total_count=2,
    )
    dates = occurrence_dates(template, "2026-01-01", "2026-03-01")
    assert dates == ["2026-01-05", "2026-01-12"]


def test_materialize_as_titles(tmp_path):
    repo, account = _repo(tmp_path)
    repo.add_scheduled(ScheduledTransaction(
        account_id=account.id, amount=7000, next_date="2026-01-10",
        description="CLIENTE RECORRENTE", frequency="monthly", generate_as="title",
    ))
    result = materialize_due(repo, today=date(2026, 3, 15))
    assert result["created_titles"] == 3
    titles = repo.list_titles()
    assert [t.due_date for t in titles] == ["2026-01-10", "2026-02-10", "2026-03-10"]
    assert all(t.type == "receivable" and t.amount == 7000 for t in titles)


def test_forecast_includes_scheduled_occurrences(tmp_path):
    repo, account = _repo(tmp_path)
    next_date = (date.today() + timedelta(days=10)).isoformat()
    repo.add_scheduled(ScheduledTransaction(
        account_id=account.id, amount=-8000, next_date=next_date,
        description="ASSINATURA", frequency="monthly",
    ))
    rows = {r["month"]: r for r in cash_flow_forecast(repo, 3)}
    assert rows[next_date[:7]]["scheduled_outflow"] == 8000


def test_scheduled_api_crud_and_run(client):
    account = client.post("/api/accounts", json={
        "name": "BANCO", "type": "bank", "initial_balance": 0,
    }).get_json()
    created = client.post("/api/scheduled", json={
        "account_id": account["id"], "amount": -2500,
        "description": "CONTA DE LUZ", "next_date": "2026-01-10",
        "frequency": "monthly", "total_count": 2,
    })
    assert created.status_code == 201
    item = created.get_json()
    assert item["anchor_date"] == "2026-01-10"

    listed = client.get("/api/scheduled?active_only=1").get_json()
    assert [i["id"] for i in listed] == [item["id"]]

    # Sem conta / valor zero são recusados.
    assert client.post("/api/scheduled", json={
        "account_id": account["id"], "amount": 0, "next_date": "2026-01-10",
    }).status_code == 400

    run = client.post("/api/scheduled/run", json={})
    assert run.status_code == 200
    assert run.get_json()["created_transactions"] == 2

    txns = client.get("/api/transactions?account_id=" + str(account["id"])).get_json()
    assert sorted(t["date"] for t in txns) == ["2026-01-10", "2026-02-10"]

    paused = client.put(f"/api/scheduled/{item['id']}", json={"active": False})
    assert paused.get_json()["active"] is False

    assert client.delete(f"/api/scheduled/{item['id']}").status_code == 200
    assert client.get("/api/scheduled").get_json() == []
