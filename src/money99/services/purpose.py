"""Propósito 90 dias: resumo do ciclo a partir dos check-ins."""

from __future__ import annotations

from money99.domain.purpose import PurposeCheckin, PurposeCycle, summarize


def build_summary(
    cycle: PurposeCycle,
    checkins: list[PurposeCheckin],
    today: str,
) -> dict:
    """Monta o payload consumido pela tela e pelo card do painel."""
    data = summarize(
        cycle.start_date,
        [(item.check_date, item.slot) for item in checkins],
        today,
    )
    return {
        "id": cycle.id,
        "text": cycle.text,
        "reason": cycle.reason,
        **data,
    }
