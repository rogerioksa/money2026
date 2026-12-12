"""Exportações estruturadas anuais: IRPF (CSV) e TXF (GnuCash/TurboTax)."""

from __future__ import annotations

import csv
import io

from money99.db.repository import Repository
from money99.domain.money import format_brl
from money99.services.mei import _csv_safe
from money99.services.reports import net_worth, spending_by_category


def export_irpf_csv(repo: Repository, year: int) -> str:
    """CSV anual de apoio à DIRPF: rendimentos, despesas por categoria e
    saldos das contas em 31/12 (valores em reais pt-BR, delimitador ';')."""
    start = f"{year}-01-01"
    end = f"{year}-12-31"
    incomes = spending_by_category(repo, start, end, kind="income")
    expenses = spending_by_category(repo, start, end, kind="expense")
    worth = net_worth(repo, as_of=end)

    output = io.StringIO()
    writer = csv.writer(output, delimiter=";", lineterminator="\r\n")

    def money(cents: int) -> str:
        return format_brl(cents)

    writer.writerow(["Money 2026 - exportacao anual IRPF (apoio, revisar dedutibilidade)"])
    writer.writerow(["ano", year])
    writer.writerow([])
    writer.writerow(["rendimentos_por_categoria"])
    writer.writerow(["categoria", "total"])
    for row in incomes:
        writer.writerow([_csv_safe(str(row["category"])), money(row["total"])])
    writer.writerow([])
    writer.writerow(["despesas_por_categoria"])
    writer.writerow(["categoria", "total"])
    for row in expenses:
        writer.writerow([_csv_safe(str(row["category"])), money(row["total"])])
    writer.writerow([])
    writer.writerow(["saldos_contas_31_12"])
    writer.writerow(["conta", "saldo"])
    for account in worth["accounts"]:
        writer.writerow([_csv_safe(str(account["name"])), money(account["balance"])])
    writer.writerow(["patrimonio_liquido", money(worth["total"])])
    return output.getvalue()


def _txf_amount(cents: int) -> str:
    sign = "-" if cents < 0 else ""
    absolute = abs(int(cents))
    return f"{sign}{absolute // 100}.{absolute % 100:02d}"


def _txf_account_name(category, categories_by_id: dict[int, object]) -> str:
    parts = []
    seen: set[int] = set()
    current = category
    while current is not None and current.id not in seen:
        seen.add(current.id)
        parts.append(str(current.name or "").strip())
        parent_id = getattr(current, "parent_id", None)
        current = categories_by_id.get(parent_id) if parent_id else None
    parts.reverse()
    return ":".join(part for part in parts if part) or "Uncategorized"


def export_txf(repo: Repository, year: int) -> str:
    """TXF (subconjunto GnuCash/TurboTax) das transações do ano.

    Categorias viram contas `Cat` (Inc/Exp com hierarquia por `:`); cada
    transação não-transferência vira um `Trans` com splits por categoria
    quando existentes. Sem categoria entra como `Uncategorized`.
    """
    start = f"{year}-01-01"
    end = f"{year}-12-31"
    categories = repo.list_categories()
    by_id = {cat.id: cat for cat in categories}

    lines: list[str] = ["!Type:Cat"]
    for cat in categories:
        lines.append("^Account")
        lines.append(f"N{_txf_account_name(cat, by_id)}")
        lines.append(f"E{'Inc' if cat.kind == 'income' else 'Exp'}")
        lines.append("D581")  # categoria genérica/deduções diversas (aproximação)
        lines.append("^EndCat")
    lines.append("^Account")
    lines.append("NUncategorized")
    lines.append("EExp")
    lines.append("^EndCat")

    for txn in repo.list_transactions(start=start, end=end):
        if txn.transfer_account_id is not None:
            continue
        lines.append("!Type:Trans")
        year_part, month_part, day_part = txn.date.split("-")
        lines.append(f"D{month_part}/{day_part}/{year_part}")
        lines.append(f"T{_txf_amount(txn.amount)}")
        payee = " ".join(str(txn.description or "").split())
        if payee:
            lines.append(f"P{payee}")
        if txn.splits:
            for split in txn.splits:
                lines.append(f"S{_txf_amount(split.amount)}")
                cat = by_id.get(split.category_id)
                lines.append(f"L{_txf_account_name(cat, by_id) if cat else 'Uncategorized'}")
        elif txn.category_id is not None and txn.category_id in by_id:
            lines.append(f"L{_txf_account_name(by_id[txn.category_id], by_id)}")
        else:
            lines.append("LUncategorized")
        if str(txn.notes or "").strip():
            lines.append(f"M{' '.join(str(txn.notes).split())}")
        lines.append("^EndTrans")
    return "\r\n".join(lines) + "\r\n"
