"""Fase 5: Lifetime/FIRE, DAS-MEI, Carnê-Leão e exportações IRPF/TXF."""

from __future__ import annotations

import pytest

from money99.db.repository import Repository
from money99.db.session import connect, init_db, make_session
from money99.domain.account import Account
from money99.domain.lifetime import LifetimeAssumptions, LifetimeGoal, project_lifetime
from money99.domain.transaction import Split, Transaction
from money99.services.exports import export_irpf_csv, export_txf
from money99.services.tax_tables import carna_leao_tax, das_mei


def _repo(tmp_path):
    engine = connect(tmp_path / "fase5.sqlite")
    init_db(engine)
    session = make_session(engine)
    repo = Repository(session)
    account = repo.add_account(Account(name="BANCO", type="bank", initial_balance=100000))
    return repo, account


# ---------- lifetime ----------

def test_lifetime_projection_zero_return_is_linear():
    assumptions = LifetimeAssumptions(
        current_age=30,
        retirement_age=60,
        monthly_income_cents=500000,
        monthly_expense_cents=300000,
        current_wealth_cents=0,
        inflation_pct="0",
        real_return_pct="0",
        goals=[LifetimeGoal(name="META", target_cents=36000000, target_year=2041)],
    )
    result = project_lifetime(assumptions, current_year=2026)
    assert result["wealth_at_retirement_real_cents"] == 30 * 2400000
    assert result["retirement_coverage_years"] == 20.0
    assert result["goals"][0]["reached"] is True
    assert result["goals"][0]["year_reached"] == 2041
    assert result["rows"][-1]["age"] == 60


def test_lifetime_nominal_converges_with_inflation():
    assumptions = LifetimeAssumptions(
        current_age=40,
        retirement_age=41,
        monthly_income_cents=100000,
        monthly_expense_cents=100000,
        current_wealth_cents=1200000,
        inflation_pct="10",
        real_return_pct="0",
    )
    result = project_lifetime(assumptions, current_year=2026)
    last = result["rows"][-1]
    assert last["wealth_real_cents"] == 1200000
    assert abs(last["wealth_nominal_cents"] - round(1200000 * 1.1)) <= 1


def test_lifetime_validation():
    with pytest.raises(ValueError):
        LifetimeAssumptions(current_age=60, retirement_age=50)
    with pytest.raises(ValueError):
        LifetimeAssumptions(current_age=30, retirement_age=60,
                            real_return_pct=1.5)  # float proibido


def test_lifetime_endpoint_defaults_wealth_from_net_worth(client):
    client.post("/api/accounts", json={
        "name": "BANCO", "type": "bank", "initial_balance": 100000,
    })
    res = client.post("/api/lifetime/projection", json={
        "current_age": 35,
        "retirement_age": 65,
        "monthly_income_cents": 500000,
        "monthly_expense_cents": 300000,
        "goals": [{"name": "CASA", "target_cents": 10000000, "target_year": 2036}],
    })
    assert res.status_code == 200
    body = res.get_json()
    assert body["assumptions"]["current_wealth_cents"] == 100000
    assert len(body["rows"]) == 31
    assert body["goals"][0]["name"] == "CASA"


# ---------- DAS-MEI / Carnê-Leão ----------

def test_das_mei_2025_components():
    servicos = das_mei(2025, ["servicos"])
    assert servicos["monthly_total_cents"] == 8090
    assert servicos["components_cents"] == {"inss": 7590, "iss": 500}
    assert servicos["estimated"] is False

    ambos = das_mei(2025, ["comercio", "servicos"])
    assert ambos["monthly_total_cents"] == 8190

    futuro = das_mei(2099, ["comercio"])
    assert futuro["estimated"] is True
    assert futuro["table_year"] == 2025
    assert futuro["monthly_total_cents"] == 7690


def test_carna_leao_known_values():
    exempt = carna_leao_tax(200000, year=2024)
    assert exempt["tax_cents"] == 0
    assert exempt["rate_pct"] == "0"

    top = carna_leao_tax(500000, year=2024)
    assert top["tax_cents"] == 49004

    mid = carna_leao_tax(300000, year=2024)
    assert mid["tax_cents"] == 7960

    future = carna_leao_tax(500000, year=2099)
    assert future["estimated"] is True
    assert future["table_year"] == 2024


def test_tax_endpoints(client):
    das = client.get("/api/tax/das-mei?year=2025&activities=servicos")
    assert das.status_code == 200
    assert das.get_json()["monthly_total_cents"] == 8090

    sim = client.post("/api/tax/carna-leao/simulate", json={
        "year": 2024, "monthly_income_cents": 500000, "deductions_cents": 0,
    })
    assert sim.status_code == 200
    assert sim.get_json()["tax_cents"] == 49004

    tables = client.get("/api/tax/tables").get_json()
    assert tables["minimum_wage_cents"]["2025"] == 151800
    assert tables["carna_leao_years"] == [2024]


# ---------- exportações ----------

def _seed_year(repo, account):
    cats = {c.name: c for c in repo.list_categories()}
    repo.add_transaction(Transaction(
        date="2026-01-05", account_id=account.id, amount=500000,
        category_id=cats["SALÁRIO"].id, description="SALARIO",
    ))
    repo.add_transaction(Transaction(
        date="2026-01-06", account_id=account.id, amount=-30000,
        category_id=cats["ALIMENTAÇÃO"].id, description="MERCADO",
    ))
    repo.add_transaction(Transaction(
        date="2026-01-07", account_id=account.id, amount=-10000,
        description="SPLIT",
        splits=[
            Split(category_id=cats["ALIMENTAÇÃO"].id, amount=-6000),
            Split(category_id=cats["TRANSPORTE"].id, amount=-4000),
        ],
    ))
    repo.session.commit()
    return cats


def test_export_irpf_csv_sections(tmp_path):
    repo, account = _repo(tmp_path)
    _seed_year(repo, account)
    text = export_irpf_csv(repo, 2026)
    assert "rendimentos_por_categoria" in text
    assert "SALÁRIO;5.000,00" in text
    assert "despesas_por_categoria" in text
    assert "ALIMENTAÇÃO;360,00" in text or "ALIMENTAÇÃO;300,00" in text
    assert "saldos_contas_31_12" in text
    assert "5.600,00" in text  # 1000 inicial + 5000 - 300 - 100


def test_export_txf_structure(tmp_path):
    repo, account = _repo(tmp_path)
    _seed_year(repo, account)
    text = export_txf(repo, 2026)
    assert text.startswith("!Type:Cat")
    assert "^EndCat" in text
    assert text.count("^EndTrans") == 3
    assert "D01/05/2026" in text
    assert "T5000.00" in text
    assert "SALÁRIO" in text
    assert "S-60.00" in text  # split alimentação
    assert "S-40.00" in text  # split transporte


def test_export_endpoints(client):
    account = client.post("/api/accounts", json={
        "name": "BANCO", "type": "bank", "initial_balance": 0,
    }).get_json()
    cats = {c["name"]: c for c in client.get("/api/categories").get_json()}
    client.post("/api/transactions", json={
        "date": "2026-01-05", "account_id": account["id"], "amount": 500000,
        "category_id": cats["SALÁRIO"]["id"], "description": "SALARIO",
    })

    irpf = client.get("/api/reports/export-irpf.csv?year=2026")
    assert irpf.status_code == 200
    assert irpf.content_type.startswith("text/csv")
    assert "rendimentos_por_categoria" in irpf.get_data(as_text=True)

    txf = client.get("/api/reports/export.txf?year=2026")
    assert txf.status_code == 200
    assert "!Type:Trans" in txf.get_data(as_text=True)

    assert client.get("/api/reports/export.txf").status_code == 400
