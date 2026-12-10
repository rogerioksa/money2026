"""Relatórios do MEI: faturamento mensal/anual, despesas, lucro e limite anual.

Base: transações do perfil empresarial. Receitas = categorias `kind=income`;
despesas = categorias `kind=expense`. Transferências são ignoradas. Transações
sem categoria não entram nos totais (aparecem como pendentes de categorização).

`monthly_caderno` reproduz as seções do Caderno do MEI (Relatório Mensal das
Receitas Brutas, vendas, despesas, resumo diário e lucro do mês).
"""

from __future__ import annotations

import calendar
import csv
import io

from money99.domain.money import format_brl
from money99.services.reports import spending_by_category

MONTH_NAMES = (
    "janeiro",
    "fevereiro",
    "março",
    "abril",
    "maio",
    "junho",
    "julho",
    "agosto",
    "setembro",
    "outubro",
    "novembro",
    "dezembro",
)

ACTIVITY_LINES = {
    "comercio": {
        "label": "COMÉRCIO",
        "line1": (
            "Revenda de mercadorias com dispensa de emissão de documento "
            "fiscal (Vendas para Pessoa Física)"
        ),
        "line2": (
            "Revenda de mercadorias com documento fiscal emitido "
            "(Vendas para empresas – Pessoa Jurídica)"
        ),
        "line3": "Total das receitas com revenda de mercadorias (1 + 2)",
        "numbers": (1, 2, 3),
    },
    "industria": {
        "label": "INDÚSTRIA",
        "line1": (
            "Venda de produtos industrializados com dispensa de emissão de "
            "documento fiscal (Vendas para Pessoa Física)"
        ),
        "line2": (
            "Venda de produtos industrializados com documento fiscal emitido "
            "(Vendas para empresas – Pessoa Jurídica)"
        ),
        "line3": "Total das receitas com venda de produtos industrializados (4 + 5)",
        "numbers": (4, 5, 6),
    },
    "servicos": {
        "label": "SERVIÇOS",
        "line1": (
            "Receita com prestação de serviços com dispensa de emissão de "
            "documento fiscal (Vendas para Pessoa Física)"
        ),
        "line2": (
            "Receita com prestação de serviços com documento fiscal emitido "
            "(Vendas para empresas – Pessoa Jurídica)"
        ),
        "line3": "Total das receitas com prestação de serviços (7 + 8)",
        "numbers": (7, 8, 9),
    },
}


def _txn_amounts(repo) -> tuple[dict[str, dict[str, int]], dict[str, dict]]:
    """Retorna ({AAAAMM: {revenue, expense}}, {AAAAMM: {revenue, expense}})."""
    cat_kind: dict[int | None, str] = {}
    for cat in repo.list_categories():
        cat_kind[cat.id] = cat.kind

    months: dict[str, dict[str, int]] = {}
    for txn in repo.list_transactions():
        if txn.transfer_account_id is not None:
            continue
        key = txn.date[:7]
        bucket = months.setdefault(key, {"revenue": 0, "expense": 0})
        if txn.splits:
            for split in txn.splits:
                kind = cat_kind.get(split.category_id)
                if kind == "income":
                    bucket["revenue"] += split.amount
                elif kind == "expense":
                    bucket["expense"] += abs(split.amount)
        elif txn.category_id is not None:
            kind = cat_kind.get(txn.category_id)
            if kind == "income":
                bucket["revenue"] += txn.amount
            elif kind == "expense":
                bucket["expense"] += abs(txn.amount)
    return months, cat_kind


def _cash_flow(repo) -> dict[str, dict[str, int]]:
    """Entradas/saídas por mês de todas as transações, exceto transferências.

    Diferente de `_txn_amounts`, inclui lançamentos sem categoria: é o fluxo
    financeiro efetivo que passou pelas contas do perfil.
    """
    flow: dict[str, dict[str, int]] = {}
    for txn in repo.list_transactions():
        if txn.transfer_account_id is not None:
            continue
        bucket = flow.setdefault(txn.date[:7], {"inflow": 0, "outflow": 0})
        if txn.amount >= 0:
            bucket["inflow"] += txn.amount
        else:
            bucket["outflow"] += -txn.amount
    return flow


def monthly_report(repo, year: int) -> dict:
    """Relatório MEI do ano: linhas mensais, fluxo de caixa e limite anual.

    `revenue`/`expense` seguem apenas categorias de receita/despesa (base do
    MEI). `inflow`/`outflow`/`net` mostram o fluxo financeiro real do mês,
    incluindo lançamentos ainda sem categoria.
    """
    months, _ = _txn_amounts(repo)
    cash = _cash_flow(repo)
    lines = []
    revenue_total = 0
    expense_total = 0
    inflow_total = 0
    outflow_total = 0
    cumulative = 0
    for month in range(1, 13):
        key = f"{year}-{month:02d}"
        bucket = months.get(key, {"revenue": 0, "expense": 0})
        cash_bucket = cash.get(key, {"inflow": 0, "outflow": 0})
        revenue = bucket["revenue"]
        expense = bucket["expense"]
        inflow = cash_bucket["inflow"]
        outflow = cash_bucket["outflow"]
        net = inflow - outflow
        revenue_total += revenue
        expense_total += expense
        inflow_total += inflow
        outflow_total += outflow
        cumulative += net
        lines.append({
            "month": month,
            "key": key,
            "revenue": revenue,
            "expense": expense,
            "result": revenue - expense,
            "inflow": inflow,
            "outflow": outflow,
            "net": net,
            "cumulative": cumulative,
        })

    profile = repo.get_profile(repo.profile_id) if repo.profile_id else None
    annual_limit = profile.annual_limit if profile else 0
    used_pct = (revenue_total * 100) // annual_limit if annual_limit else 0
    return {
        "year": year,
        "months": lines,
        "revenue_total": revenue_total,
        "expense_total": expense_total,
        "result_total": revenue_total - expense_total,
        "inflow_total": inflow_total,
        "outflow_total": outflow_total,
        "net_total": inflow_total - outflow_total,
        "annual_limit": annual_limit,
        "limit_used_pct": used_pct,
        "limit_remaining": annual_limit - revenue_total,
        "limit_exceeded": annual_limit > 0 and revenue_total > annual_limit,
    }


def monthly_caderno(repo, year: int, month: int) -> dict:
    """Dados do mês no formato do Caderno do MEI (páginas de controle + DASN)."""
    if not 1 <= month <= 12:
        raise ValueError("mês inválido")

    profile = repo.get_profile(repo.profile_id) if repo.profile_id else None
    raw_activities = getattr(profile, "activity", None)
    if isinstance(raw_activities, str):
        raw_activities = [x.strip() for x in raw_activities.split(",") if x.strip()]
    if not isinstance(raw_activities, (list, tuple)):
        raw_activities = [raw_activities]
    activities = []
    for item in (raw_activities or ["servicos"]):
        value = getattr(item, "value", item) or "servicos"
        if value in ACTIVITY_LINES and value not in activities:
            activities.append(value)
    if not activities:
        activities = ["servicos"]

    cat_kind: dict[int | None, str] = {}
    for cat in repo.list_categories():
        cat_kind[cat.id] = cat.kind

    key = f"{year}-{month:02d}"
    last_day = calendar.monthrange(year, month)[1]
    daily = [
        {"day": day, "sales": 0, "expenses": 0}
        for day in range(1, last_day + 1)
    ]
    sales: list[dict] = []
    expenses: list[dict] = []

    for txn in repo.list_transactions(
        start=f"{key}-01", end=f"{key}-{last_day:02d}"
    ):
        if txn.transfer_account_id is not None:
            continue
        income = 0
        expense = 0
        if txn.splits:
            for split in txn.splits:
                kind = cat_kind.get(split.category_id)
                if kind == "income":
                    income += split.amount
                elif kind == "expense":
                    expense += abs(split.amount)
        elif txn.category_id is not None:
            kind = cat_kind.get(txn.category_id)
            if kind == "income":
                income = txn.amount
            elif kind == "expense":
                expense = abs(txn.amount)

        try:
            day = int(txn.date[8:10])
        except ValueError:
            day = 0
        if income:
            sales.append({
                "date": txn.date,
                "description": txn.description,
                "amount": income,
                "doc_issued": bool(txn.doc_issued),
            })
            if 1 <= day <= last_day:
                daily[day - 1]["sales"] += income
        if expense:
            expenses.append({
                "date": txn.date,
                "description": txn.description,
                "amount": expense,
            })
            if 1 <= day <= last_day:
                daily[day - 1]["expenses"] += expense

    sales.sort(key=lambda item: (item["date"], item["description"]))
    expenses.sort(key=lambda item: (item["date"], item["description"]))

    sales_total = sum(item["amount"] for item in sales)
    with_doc = sum(item["amount"] for item in sales if item["doc_issued"])
    without_doc = sales_total - with_doc
    expenses_total = sum(item["amount"] for item in expenses)

    lines = []
    activity_labels = []
    for activity in activities:
        spec = ACTIVITY_LINES[activity]
        activity_labels.append(spec["label"])
        n1, n2, n3 = spec["numbers"]
        lines.extend([
            {"number": n1, "label": spec["line1"], "amount": without_doc},
            {"number": n2, "label": spec["line2"], "amount": with_doc},
            {
                "number": n3,
                "label": spec["line3"],
                "amount": sales_total,
                "total": True,
            },
        ])

    return {
        "year": year,
        "month": month,
        "month_key": key,
        "month_name": MONTH_NAMES[month - 1],
        "period_label": f"01/{month:02d}/{year} a {last_day:02d}/{month:02d}/{year}",
        "activity": activities[0],
        "activities": activities,
        "activity_label": " / ".join(activity_labels),
        "activity_labels": activity_labels,
        "lines": lines,
        "sales": sales,
        "expenses": expenses,
        "sales_total": sales_total,
        "sales_with_doc": with_doc,
        "sales_without_doc": without_doc,
        "expenses_total": expenses_total,
        "profit": sales_total - expenses_total,
        "daily": daily,
        "daily_sales": sum(item["sales"] for item in daily),
        "daily_expenses": sum(item["expenses"] for item in daily),
    }


def period_report(repo, start: str, end: str) -> dict:
    """Totais de receitas/despesas e fluxo de caixa num período arbitrário."""
    months, _ = _txn_amounts(repo)
    cash = _cash_flow(repo)
    revenue = 0
    expense = 0
    inflow = 0
    outflow = 0
    for key, bucket in months.items():
        first = f"{key}-01"
        last = f"{key}-31"
        if last < start or first > end:
            continue
        revenue += bucket["revenue"]
        expense += bucket["expense"]
    for key, bucket in cash.items():
        first = f"{key}-01"
        last = f"{key}-31"
        if last < start or first > end:
            continue
        inflow += bucket["inflow"]
        outflow += bucket["outflow"]
    return {
        "start": start,
        "end": end,
        "revenue": revenue,
        "expense": expense,
        "result": revenue - expense,
        "inflow": inflow,
        "outflow": outflow,
        "net": inflow - outflow,
    }


def _csv_safe(value: str) -> str:
    """Neutraliza início de célula que o Excel leria como fórmula."""
    if value and value[0] in "=+-@\t\r":
        return "'" + value
    return value


def export_year_csv(repo, year: int) -> str:
    """CSV anual do MEI (pt-BR, ';') para apoio à DASN/IRPF.

    Seções: resumo mensal (faturamento por competência), totais do ano,
    despesas por categoria e receitas por categoria. Valores em reais
    formatados pt-BR (a partir dos centavos inteiros internos).
    """

    def money(cents: int) -> str:
        return format_brl(cents)

    report = monthly_report(repo, year)
    start = f"{year}-01-01"
    end = f"{year}-12-31"
    expenses = spending_by_category(repo, start, end, kind="expense")
    revenues = spending_by_category(repo, start, end, kind="income")

    output = io.StringIO()
    writer = csv.writer(output, delimiter=";", lineterminator="\r\n")
    writer.writerow([
        "competencia",
        "receita_faturamento",
        "despesas",
        "lucro",
        "entradas_financeiras",
        "saidas_financeiras",
        "fluxo_liquido",
        "fluxo_acumulado",
    ])
    for month in report["months"]:
        writer.writerow([
            month["key"],
            money(month["revenue"]),
            money(month["expense"]),
            money(month["result"]),
            money(month["inflow"]),
            money(month["outflow"]),
            money(month["net"]),
            money(month["cumulative"]),
        ])
    writer.writerow([])
    writer.writerow(["totais"])
    writer.writerow(["receita_faturamento", money(report["revenue_total"])])
    writer.writerow(["despesas", money(report["expense_total"])])
    writer.writerow(["lucro", money(report["result_total"])])
    writer.writerow(["entradas_financeiras", money(report["inflow_total"])])
    writer.writerow(["saidas_financeiras", money(report["outflow_total"])])
    writer.writerow(["fluxo_liquido", money(report["net_total"])])
    writer.writerow(["limite_anual_mei", money(report["annual_limit"])])
    writer.writerow([])

    def category_section(title: str, rows: list[dict]) -> None:
        writer.writerow([title])
        writer.writerow(["categoria", "total"])
        for row in rows:
            writer.writerow([_csv_safe(str(row["category"])), money(row["total"])])
        writer.writerow([])

    category_section("despesas_por_categoria", expenses)
    category_section("receitas_por_categoria", revenues)
    return output.getvalue()
