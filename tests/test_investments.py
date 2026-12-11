"""Fase 4: investimentos B3 (custo médio, eventos, accrual, importação)."""

from __future__ import annotations

from datetime import date
from decimal import Decimal

import pytest

from money99.db.repository import Repository
from money99.db.session import connect, init_db, make_session
from money99.domain.investments import InvestmentAsset, compute_position
from money99.services.investments import (
    accrual_factor,
    create_event,
    import_events,
    parse_import_rows,
    portfolio_summary,
)


def _repo(tmp_path):
    engine = connect(tmp_path / "inv.sqlite")
    init_db(engine)
    return Repository(make_session(engine))


def _asset(repo, ticker="PETR4", asset_class="stock", **extra):
    return repo.add_investment_asset(InvestmentAsset(
        ticker=ticker, asset_class=asset_class, **extra
    ))


def _event(repo, asset_id, date_str, type_, qty="0", price=0, amount=0, external_id=""):
    return create_event(repo, {
        "asset_id": asset_id, "date": date_str, "type": type_,
        "qty": qty, "unit_price_cents": price, "amount_cents": amount,
        "external_id": external_id,
    })


def test_average_cost_and_realized_gain(tmp_path):
    repo = _repo(tmp_path)
    asset = _asset(repo)
    _event(repo, asset.id, "2026-01-05", "buy", qty="100", price=1000)
    _event(repo, asset.id, "2026-02-05", "buy", qty="100", price=2000)
    _event(repo, asset.id, "2026-03-05", "sell", qty="50", price=3000)

    events = repo.list_investment_events(asset.id)
    pos = compute_position(asset, events)
    assert pos.qty == Decimal("150")
    assert pos.avg_cost_cents == Decimal("1500")
    assert pos.cost_basis_cents == 225000
    assert pos.realized_gain_cents == 50 * (3000 - 1500)


def test_dividend_jcp_income_and_split(tmp_path):
    repo = _repo(tmp_path)
    asset = _asset(repo, ticker="MXRF11", asset_class="fii")
    _event(repo, asset.id, "2026-01-05", "buy", qty="100", price=1000)
    _event(repo, asset.id, "2026-02-05", "dividend", qty="100", amount=5000)
    _event(repo, asset.id, "2026-02-06", "jcp", qty="100", amount=2500)

    pos = compute_position(asset, repo.list_investment_events(asset.id))
    assert pos.income_cents == 7500
    assert pos.qty == Decimal("100")  # renda não altera a posição

    _event(repo, asset.id, "2026-03-01", "split", qty="2")
    pos = compute_position(asset, repo.list_investment_events(asset.id))
    assert pos.qty == Decimal("200")
    assert pos.avg_cost_cents == Decimal("500")
    assert pos.cost_basis_cents == 100000  # custo total preservado


def test_sell_more_than_held_is_rejected(tmp_path):
    repo = _repo(tmp_path)
    asset = _asset(repo)
    _event(repo, asset.id, "2026-01-05", "buy", qty="10", price=1000)
    with pytest.raises(ValueError):
        _event(repo, asset.id, "2026-02-05", "sell", qty="11", price=1000)


def test_external_id_idempotency(tmp_path):
    repo = _repo(tmp_path)
    asset = _asset(repo)
    first, created1 = _event(
        repo, asset.id, "2026-01-05", "buy", qty="10", price=1000, external_id="B3-1"
    )
    second, created2 = _event(
        repo, asset.id, "2026-01-05", "buy", qty="10", price=1000, external_id="B3-1"
    )
    assert created1 is True and created2 is False
    assert second.id == first.id
    assert len(repo.list_investment_events(asset.id)) == 1


def test_prefixed_accrual_one_year():
    asset = InvestmentAsset(ticker="TESOURO", asset_class="treasury",
                            indexator="prefixado", contracted_rate="12")
    factor = accrual_factor(asset, date(2025, 1, 1), date(2026, 1, 1))
    assert factor is not None
    assert abs(float(factor) - 1.12) < 0.001


def _fake_fetcher(rows_by_code):
    calls = []

    def fetch(url):
        calls.append(url)
        for code, rows in rows_by_code.items():
            if f"/{code}?" in url:
                return rows
        raise AssertionError(url)

    fetch.calls = calls
    return fetch


def test_cdi_accrual_with_fake_series(tmp_path):
    asset = InvestmentAsset(ticker="CDBX", asset_class="cdb",
                            indexator="cdi", contracted_rate="100")
    rows = [
        {"data": "01/01/2026", "valor": "0.05"},
        {"data": "02/01/2026", "valor": "0.05"},
    ]
    fetcher = _fake_fetcher({432: rows})
    factor = accrual_factor(
        asset, date(2026, 1, 1), date(2026, 1, 2),
        fetcher=fetcher, cache_dir=tmp_path,
    )
    # Só o dia 02 entra (from < dia <= to): 1 + 0,05%.
    assert factor is not None
    assert abs(float(factor) - 1.0005) < 1e-9


def test_ipca_accrual_and_unavailable_series(tmp_path):
    asset = InvestmentAsset(ticker="TESOURO IPCA", asset_class="treasury",
                            indexator="ipca", contracted_rate="0")
    rows = [{"data": "01/02/2026", "valor": "0.50"}]
    factor = accrual_factor(
        asset, date(2026, 1, 15), date(2026, 2, 15),
        fetcher=_fake_fetcher({433: rows}), cache_dir=tmp_path,
    )
    assert factor is not None
    assert abs(float(factor) - 1.005) < 1e-9

    def failing(url):
        raise OSError("offline")

    assert accrual_factor(
        asset, date(2026, 1, 15), date(2026, 2, 15),
        fetcher=failing, cache_dir=tmp_path / "other",
    ) is None


def test_fixed_income_summary_accrues_and_unavailable(tmp_path):
    repo = _repo(tmp_path)
    asset = _asset(repo, ticker="CDBX", asset_class="cdb",
                   indexator="prefixado", contracted_rate="12")
    _event(repo, asset.id, "2025-01-01", "buy", qty="10", price=100000)

    summary = portfolio_summary(repo, as_of="2026-01-01")
    item = summary["assets"][0]
    assert item["cost_basis_cents"] == 1000000
    assert item["market_value_cents"] is not None
    assert abs(item["market_value_cents"] - 1120000) <= 2

    cdi_asset = _asset(repo, ticker="CDBY", asset_class="lci",
                       indexator="cdi", contracted_rate="90")
    _event(repo, cdi_asset.id, "2026-01-01", "buy", qty="5", price=100000)

    def failing(url):
        raise OSError("offline")

    summary2 = portfolio_summary(repo, as_of="2026-02-01", fetcher=failing,
                                 cache_dir=tmp_path / "cache2")
    by_ticker = {a["ticker"]: a for a in summary2["assets"]}
    assert by_ticker["CDBY"]["accrual_unavailable"] is True
    assert by_ticker["CDBY"]["market_value_cents"] is None


def test_import_csv_idempotent_and_creates_assets(tmp_path):
    repo = _repo(tmp_path)
    content = (
        "Data;Ativo;Tipo;Quantidade;Preço\n"
        "05/01/2026;PETR4;Compra;100;10,00\n"
        "06/01/2026;PETR4;Dividendo;100;0,50\n"
    )
    rows = parse_import_rows(content, "b3.csv")
    first = import_events(repo, rows)
    assert first["imported"] == 2
    assert first["created_assets"] == ["PETR4"]

    second = import_events(repo, rows)
    assert second["imported"] == 0
    assert second["skipped_duplicates"] == 2

    asset = repo.get_asset_by_ticker("PETR4")
    pos = compute_position(asset, repo.list_investment_events(asset.id))
    assert pos.qty == Decimal("100")
    assert pos.income_cents == 50


def test_import_invalid_rows_are_reported(tmp_path):
    repo = _repo(tmp_path)
    content = (
        "Data;Ativo;Tipo;Quantidade;Preço\n"
        "99/99/2026;PETR4;Compra;1;10,00\n"
    )
    rows = parse_import_rows(content, "b3.csv")
    result = import_events(repo, rows)
    assert result["imported"] == 0
    assert len(result["skipped_invalid"]) == 1


def test_investment_api_flow(client):
    asset = client.post("/api/investments/assets", json={
        "ticker": "PETR4", "asset_class": "stock", "current_price_cents": 3500,
    }).get_json()
    buy = client.post("/api/investments/events", json={
        "asset_id": asset["id"], "date": "2026-01-05", "type": "buy",
        "qty": "100", "unit_price_cents": 3000, "external_id": "X1",
    })
    assert buy.status_code == 201
    dup = client.post("/api/investments/events", json={
        "asset_id": asset["id"], "date": "2026-01-05", "type": "buy",
        "qty": "100", "unit_price_cents": 3000, "external_id": "X1",
    })
    assert dup.status_code == 200
    assert dup.get_json()["id"] == buy.get_json()["id"]

    summary = client.get("/api/investments/summary").get_json()
    item = summary["assets"][0]
    assert item["market_value_cents"] == 100 * 3500
    assert item["unrealized_gain_cents"] == 100 * (3500 - 3000)
    assert summary["allocation_by_class"]["stock"]["pct"] == 100.0

    imported = client.post("/api/investments/import", json={
        "filename": "b3.csv",
        "content": "Data;Ativo;Tipo;Quantidade;Preço\n05/01/2026;PETR4;Compra;100;30,00\n",
    })
    assert imported.status_code == 201
    # Sem external_id na planilha, o id composto torna a 2ª importação idempotente.
    imported2 = client.post("/api/investments/import", json={
        "filename": "b3.csv",
        "content": "Data;Ativo;Tipo;Quantidade;Preço\n05/01/2026;PETR4;Compra;100;30,00\n",
    }).get_json()
    assert imported2["skipped_duplicates"] == 1
