"""Fase 3: calendário bancário, cartão BR, simulador de dívidas e boleto."""

from __future__ import annotations

from datetime import date, timedelta

import pytest

from money99.domain.boleto import _mod10_digit, _mod11_barcode_digit, parse_boleto_line
from money99.domain.calendar import is_business_day, next_business_day
from money99.domain.debt import DebtInput, LoanTerms, loan_schedule, loan_summary, simulate_payoff
from money99.services.cards import cycle_for, due_for_cycle

# ---------- calendário ----------

def test_business_day_skips_weekend_and_holidays():
    assert is_business_day(date(2026, 12, 24)) is True   # quinta véspera
    assert is_business_day(date(2026, 12, 25)) is False  # Natal (sexta)
    assert is_business_day(date(2026, 12, 26)) is False  # sábado
    assert next_business_day(date(2026, 12, 25)) == date(2026, 12, 28)
    # Sexta-feira Santa 2026 = 03/04 -> próximo dia útil segunda 06/04.
    assert next_business_day(date(2026, 4, 3)) == date(2026, 4, 6)


# ---------- dívidas ----------

def test_sac_vs_price_totals():
    terms = LoanTerms(principal_cents=120000, monthly_rate_pct="1", months=12)
    sac = loan_summary("sac", terms)
    price = loan_summary("price", terms)
    assert sac["total_interest"] == 7800  # 10000 x (12%+11%+...+1%)
    assert price["total_interest"] > sac["total_interest"]
    for summary in (sac, price):
        assert summary["schedule"][-1]["balance"] == 0
        assert sum(r["amortization"] for r in summary["schedule"]) == 120000


def test_price_zero_rate_splits_evenly():
    rows = loan_schedule("price", LoanTerms(10000, "0", 3))
    assert [r["payment"] for r in rows] == [3333, 3333, 3334]
    assert sum(r["interest"] for r in rows) == 0


def _two_debts():
    return [
        DebtInput(name="ALTA", balance_cents=100000, monthly_rate_pct="5", min_payment_cents=10000),
        DebtInput(name="BAIXA", balance_cents=50000, monthly_rate_pct="1", min_payment_cents=10000),
    ]


def test_avalanche_beats_snowball_on_interest():
    avalanche = simulate_payoff(_two_debts(), extra_monthly_cents=20000, strategy="avalanche")
    snowball = simulate_payoff(_two_debts(), extra_monthly_cents=20000, strategy="snowball")
    assert avalanche["total_interest"] < snowball["total_interest"]
    assert avalanche["interest_saved"] > 0
    assert avalanche["months"] <= avalanche["baseline_months"]
    assert avalanche["debts"][0]["payoff_month"] is not None


def test_payoff_baseline_without_extra_saves_nothing():
    result = simulate_payoff(_two_debts(), extra_monthly_cents=0, strategy="avalanche")
    assert result["interest_saved"] == 0
    assert result["months"] == result["baseline_months"]


# ---------- boleto ----------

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
    line = (
        field1 + _mod10_digit(field1)
        + field2 + _mod10_digit(field2)
        + field3 + _mod10_digit(field3)
        + barcode[4]
        + factor_text + amount_text
    )
    return line, due


def test_parse_boleto_line():
    line, due = _make_boleto_line()
    parsed = parse_boleto_line(line, today=date.today())
    assert parsed["bank_code"] == "001"
    assert parsed["amount_cents"] == 12345
    assert parsed["due_date"] == due.isoformat()


def test_parse_boleto_rejects_bad_dv():
    line, _ = _make_boleto_line()
    broken = line[:9] + ("0" if line[9] != "0" else "1") + line[10:]
    with pytest.raises(ValueError):
        parse_boleto_line(broken)


def test_boleto_endpoint_creates_payable(client):
    line, due = _make_boleto_line()
    formatted = (
        f"{line[0:5]}.{line[5:10]} {line[10:15]}.{line[15:21]} "
        f"{line[21:26]}.{line[26:32]} {line[32]} {line[33:]}"
    )
    res = client.post("/api/titles/boleto", json={"line": formatted})
    assert res.status_code == 201
    body = res.get_json()
    assert body["type"] == "payable"
    assert body["amount"] == 12345
    assert body["due_date"] == due.isoformat()
    assert body["boleto"]["bank_code"] == "001"

    bad = client.post("/api/titles/boleto", json={"line": "123"})
    assert bad.status_code == 400


# ---------- cartão ----------

def _card_setup(client):
    bank = client.post("/api/accounts", json={
        "name": "BANCO", "type": "bank", "initial_balance": 1000000,
    }).get_json()
    card = client.post("/api/accounts", json={
        "name": "CARTAO", "type": "credit", "credit_limit": 500000,
        "closing_day": 10, "due_day": 20,
    }).get_json()
    return bank, card


def test_card_cycles_and_due_business_day():
    start, end = cycle_for(date(2026, 12, 5), 10)
    assert (start, end) == (date(2026, 11, 11), date(2026, 12, 10))
    start, end = cycle_for(date(2026, 12, 15), 10)
    assert (start, end) == (date(2026, 12, 11), date(2027, 1, 10))
    # 20/12/2026 é domingo -> vencimento rola para segunda 21/12.
    assert due_for_cycle(date(2026, 12, 10), 20) == date(2026, 12, 21)


def test_card_purchase_installments_and_invoice_payment(client):
    bank, card = _card_setup(client)
    res = client.post("/api/card-invoices/purchases", json={
        "account_id": card["id"], "date": "2026-12-05",
        "description": "TV NOVA", "amount_cents": 30000, "installments": 3,
    })
    assert res.status_code == 201
    body = res.get_json()
    assert [t["amount"] for t in body["titles"]] == [10000, 10000, 10000]
    assert [t["installment_no"] for t in body["titles"]] == [1, 2, 3]
    assert len({t["card_invoice_id"] for t in body["titles"]}) == 3
    first_invoice_id = body["titles"][0]["card_invoice_id"]
    assert body["titles"][0]["due_date"] == "2026-12-21"

    accounts = {a["id"]: a for a in client.get("/api/accounts").get_json()}
    assert accounts[card["id"]]["card_committed"] == 30000

    invoices = client.get(f"/api/card-invoices?account_id={card['id']}").get_json()
    assert len(invoices) == 3
    assert {i["status"] for i in invoices} <= {"open", "closed"}

    paid = client.post(f"/api/card-invoices/{first_invoice_id}/pay", json={
        "bank_account_id": bank["id"],
    })
    assert paid.status_code == 200
    assert paid.get_json()["status"] == "paid"

    accounts = {a["id"]: a for a in client.get("/api/accounts").get_json()}
    assert accounts[bank["id"]]["balance"] == 1000000 - 10000
    assert accounts[card["id"]]["card_committed"] == 20000


def test_card_purchase_validations(client):
    bank, card = _card_setup(client)
    res = client.post("/api/card-invoices/purchases", json={
        "account_id": bank["id"], "date": "2026-12-05",
        "description": "X", "amount_cents": 1000, "installments": 1,
    })
    assert res.status_code == 400

    plain = client.post("/api/accounts", json={
        "name": "CARTAO SEM CICLO", "type": "credit",
    }).get_json()
    res = client.post("/api/card-invoices/purchases", json={
        "account_id": plain["id"], "date": "2026-12-05",
        "description": "X", "amount_cents": 1000, "installments": 1,
    })
    assert res.status_code == 400


def test_new_account_types_and_loan_fields(client):
    loan = client.post("/api/accounts", json={
        "name": "FINANCIAMENTO", "type": "loan",
        "loan_monthly_rate": "1.99", "loan_min_payment": 50000,
        "initial_balance": -500000,
    })
    assert loan.status_code == 201
    body = loan.get_json()
    assert body["type"] == "loan"
    assert body["loan_monthly_rate"] == "1.99"
    assert body["loan_min_payment"] == 50000

    savings = client.post("/api/accounts", json={
        "name": "POUPANCA", "type": "savings",
    }).get_json()
    assert savings["type"] == "savings"
    wallet = client.post("/api/accounts", json={
        "name": "APP BANCO", "type": "wallet",
    }).get_json()
    assert wallet["type"] == "wallet"
