"""Fatura de cartão de crédito (BR): ciclo, parcelas e baixa integral.

Uma compra parcelada vira títulos a pagar amarrados à fatura de cada
parcela (sem `account_id` no título: a conta do cartão fica na fatura).
A baixa da fatura paga título a título a partir de uma conta de origem,
reaproveitando `settle_title` — uma transação de débito por parcela.
"""

from __future__ import annotations

import calendar
from datetime import date, timedelta
from uuid import uuid4

from money99.db.repository import Repository
from money99.domain.account import AccountType
from money99.domain.calendar import next_business_day
from money99.domain.money import parse_iso_date
from money99.domain.title import Title
from money99.domain.transaction import Transaction
from money99.services import titles as titles_service


def _clamp_day(year: int, month: int, day: int) -> date:
    return date(year, month, min(day, calendar.monthrange(year, month)[1]))


def _add_months(value: date, months: int, *, day: int | None = None) -> date:
    total = (value.year * 12 + (value.month - 1)) + months
    year, month0 = divmod(total, 12)
    return _clamp_day(year, month0 + 1, day if day is not None else value.day)


def cycle_for(purchase: date, closing_day: int) -> tuple[date, date]:
    """(início, fechamento) do ciclo que contém a data da compra."""
    end = _clamp_day(purchase.year, purchase.month, closing_day)
    if purchase > end:
        end = _add_months(end, 1, day=closing_day)
    start = _add_months(end, -1, day=closing_day) + timedelta(days=1)
    return start, end


def due_for_cycle(cycle_end: date, due_day: int | None) -> date:
    if due_day is None:
        candidate = cycle_end + timedelta(days=10)
    else:
        candidate = _clamp_day(cycle_end.year, cycle_end.month, due_day)
        if candidate <= cycle_end:
            candidate = _add_months(cycle_end, 1, day=due_day)
    return next_business_day(candidate)


def _invoice_for_parcel(repo: Repository, account, purchase: date, index: int):
    closing_day = account.closing_day
    base_start, base_end = cycle_for(purchase, closing_day)
    cycle_end = _add_months(base_end, index, day=closing_day)
    cycle_start = base_start if index == 0 else (
        _add_months(base_end, index - 1, day=closing_day) + timedelta(days=1)
    )
    due = due_for_cycle(cycle_end, account.due_day)
    return repo.get_or_create_card_invoice(
        account.id, cycle_start.isoformat(), cycle_end.isoformat(), due.isoformat()
    )


def _remaining(title: Title) -> int:
    return max(0, title.amount - max(0, title.paid_amount or 0))


def invoice_titles(repo: Repository, card_invoice_id: int) -> list[Title]:
    return [t for t in repo.list_titles() if t.card_invoice_id == card_invoice_id]


def invoice_summary(repo: Repository, card_invoice) -> dict:
    titles = invoice_titles(repo, card_invoice.id)
    active = [t for t in titles if t.status != "cancelled"]
    total_amount = sum(t.amount for t in active)
    paid_amount = sum(max(0, t.paid_amount or 0) for t in active)
    remaining = sum(_remaining(t) for t in active if t.status in ("open", "partial"))
    today = date.today().isoformat()
    if active and remaining == 0:
        status = "paid"
    elif today > card_invoice.period_end:
        status = "closed"
    else:
        status = "open"
    return {
        "id": card_invoice.id,
        "account_id": card_invoice.account_id,
        "period_start": card_invoice.period_start,
        "period_end": card_invoice.period_end,
        "due_date": card_invoice.due_date,
        "status": status,
        "overdue": remaining > 0 and card_invoice.due_date < today,
        "total_amount": total_amount,
        "paid_amount": paid_amount,
        "remaining_amount": remaining,
        "titles": [
            {
                "id": t.id,
                "description": t.description,
                "amount": t.amount,
                "paid_amount": t.paid_amount,
                "remaining": _remaining(t),
                "due_date": t.due_date,
                "status": t.status,
                "installment_no": t.installment_no,
                "installment_total": t.installment_total,
            }
            for t in titles
        ],
    }


def list_card_invoices(repo: Repository, account_id: int | None = None) -> list[dict]:
    return [
        invoice_summary(repo, inv)
        for inv in repo.list_card_invoices(account_id=account_id)
    ]


def committed_for_account(repo: Repository, account_id: int) -> int:
    """Limite comprometido: saldo em aberto das parcelas de todas as faturas."""
    invoice_ids = {
        inv.id for inv in repo.list_card_invoices(account_id=account_id)
    }
    if not invoice_ids:
        return 0
    return sum(
        _remaining(t)
        for t in repo.list_titles()
        if t.card_invoice_id in invoice_ids and t.status in ("open", "partial")
    )


def create_card_purchase(repo: Repository, payload: dict) -> dict:
    account_id = payload.get("account_id")
    if account_id is None or account_id == "":
        raise ValueError("informe a conta do cartão")
    account = repo.get_account(int(account_id))
    if account.type != AccountType.CREDIT:
        raise ValueError("a conta não é um cartão de crédito")
    if account.closing_day is None:
        raise ValueError("defina o dia de fechamento do cartão na conta")
    purchase_raw = str(payload.get("date") or "")
    parsed = parse_iso_date(purchase_raw)  # valida ISO
    purchase = date(int(parsed[0]), int(parsed[1]), int(parsed[2]))
    total_cents = int(payload.get("amount_cents") or 0)
    if total_cents <= 0:
        raise ValueError("valor da compra deve ser positivo")
    installments = int(payload.get("installments") or 1)
    if not (1 <= installments <= 60):
        raise ValueError("parcelas deve estar entre 1 e 60")
    category_id = payload.get("category_id") or None
    if category_id is not None:
        category_id = int(category_id)
        repo.get_category(category_id)
    description = str(payload.get("description") or "Compra no cartão").strip()
    if not description:
        raise ValueError("descrição é obrigatória")

    recurrence_id = uuid4().hex if installments > 1 else ""
    base = total_cents // installments
    remainder = total_cents % installments
    titles: list[Title] = []
    invoices = {}
    for index in range(installments):
        amount = base + (1 if index < remainder else 0)
        invoice = _invoice_for_parcel(repo, account, purchase, index)
        invoices[invoice.id] = invoice
        suffix = f" ({index + 1}/{installments})" if installments > 1 else ""
        titles.append(repo.add_title(Title(
            type="payable",
            description=f"{description}{suffix}"[:240],
            amount=amount,
            due_date=invoice.due_date,
            account_id=None,
            category_id=category_id,
            card_invoice_id=invoice.id,
            recurrence_id=recurrence_id,
            recurrence_kind="other" if installments > 1 else "",
            recurrence_interval="monthly" if installments > 1 else "",
            installment_no=index + 1,
            installment_total=installments,
        )))
    return {
        "titles": titles,
        "invoices": [invoice_summary(repo, inv) for inv in invoices.values()],
    }


def pay_card_invoice(
    repo: Repository, card_invoice_id: int, bank_account_id, paid_date: str = ""
) -> dict:
    """Baixa integral da fatura: um débito por parcela na conta de origem."""
    invoice = repo.get_card_invoice(card_invoice_id)
    if bank_account_id is None or bank_account_id == "":
        raise ValueError("informe a conta de origem do pagamento")
    bank = repo.get_account(int(bank_account_id))
    if bank.id == invoice.account_id:
        raise ValueError("a conta de origem não pode ser o próprio cartão")
    paid_on = str(paid_date or date.today().isoformat())
    parse_iso_date(paid_on)
    card = repo.get_account(invoice.account_id)
    for title in invoice_titles(repo, invoice.id):
        if title.status not in ("open", "partial"):
            continue
        remaining = _remaining(title)
        if remaining <= 0:
            continue
        txn = repo.add_transaction(Transaction(
            date=paid_on,
            description=f"Fatura cartão {card.name} #{invoice.id} — {title.description}"[:240],
            account_id=bank.id,
            amount=-remaining,
            category_id=title.category_id,
            cost_center_id=title.cost_center_id,
        ))
        titles_service.settle_title(repo, title.id, txn.id)
    return invoice_summary(repo, invoice)
