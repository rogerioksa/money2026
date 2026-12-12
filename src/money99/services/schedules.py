"""Transações recorrentes agendadas: materialização e projeção.

Na abertura do app, as ocorrências devidas de cada template ativo viram
lançamentos (ou títulos) reais, avançando `next_date` a partir da data
âncora (dia preservado, ex.: 31/01 -> 28/02 -> 31/03). A projeção de
fluxo soma as ocorrências futuras ainda não materializadas.
"""

from __future__ import annotations

from datetime import date

from money99.db.repository import Repository
from money99.domain.scheduled import ScheduledTransaction
from money99.domain.title import Title, add_interval
from money99.domain.transaction import Transaction

MAX_OCCURRENCES_PER_RUN = 120


def occurrence_dates(
    template: ScheduledTransaction, from_date: str, to_date: str
) -> list[str]:
    """Ocorrências (ISO) entre from_date e to_date, respeitando fim/contagem."""
    anchor = template.anchor_date or template.next_date
    result: list[str] = []
    index = template.generated_count
    while len(result) <= MAX_OCCURRENCES_PER_RUN:
        if template.total_count and index >= template.total_count:
            break
        current = add_interval(anchor, template.frequency, index)
        if current > to_date:
            break
        if template.end_date and current > template.end_date:
            break
        if current >= from_date:
            result.append(current)
        index += 1
    return result


def _next_after(template: ScheduledTransaction) -> str:
    return add_interval(
        template.anchor_date or template.next_date,
        template.frequency,
        template.generated_count,
    )


def materialize_due(repo: Repository, today: date | None = None) -> dict:
    """Gera as ocorrências devidas de todos os templates ativos."""
    reference = today or date.today()
    today_iso = reference.isoformat()
    templates = repo.list_scheduled(active_only=True)
    created_transactions = 0
    created_titles = 0
    touched = 0
    for template in templates:
        scoped = repo
        if repo.profile_id is not None and template.profile_id != repo.profile_id:
            scoped = Repository(repo.session, template.profile_id)
        elif repo.profile_id is None and template.profile_id is not None:
            scoped = Repository(repo.session, template.profile_id)
        occurrences = occurrence_dates(template, template.next_date, today_iso)
        if not occurrences:
            if not template.has_remaining():
                template.active = False
                scoped.update_scheduled(template)
            continue
        touched += 1
        for occurrence in occurrences[:MAX_OCCURRENCES_PER_RUN]:
            if template.generate_as == "title":
                scoped.add_title(Title(
                    type="payable" if template.amount < 0 else "receivable",
                    description=template.description or "Recorrência agendada",
                    amount=abs(template.amount),
                    due_date=occurrence,
                    account_id=template.account_id,
                    category_id=template.category_id,
                    cost_center_id=template.cost_center_id,
                ))
                created_titles += 1
            else:
                scoped.add_transaction(Transaction(
                    date=occurrence,
                    description=template.description,
                    account_id=template.account_id,
                    amount=template.amount,
                    category_id=template.category_id,
                    cost_center_id=template.cost_center_id,
                ))
                created_transactions += 1
            template.generated_count += 1
        template.next_date = _next_after(template)
        if not template.has_remaining():
            template.active = False
        scoped.update_scheduled(template)
    return {
        "created_transactions": created_transactions,
        "created_titles": created_titles,
        "templates_touched": touched,
    }


def forecast_amounts_by_month(
    repo: Repository, start_iso: str, end_iso: str
) -> dict[str, dict[str, int]]:
    """Entradas/saídas mensais projetadas dos templates (ainda não gerados)."""
    result: dict[str, dict[str, int]] = {}
    for template in repo.list_scheduled(active_only=True):
        from_date = max(template.next_date, start_iso)
        for occurrence in occurrence_dates(template, from_date, end_iso):
            bucket = result.setdefault(occurrence[:7], {"inflow": 0, "outflow": 0})
            if template.amount >= 0:
                bucket["inflow"] += template.amount
            else:
                bucket["outflow"] += abs(template.amount)
    return result
