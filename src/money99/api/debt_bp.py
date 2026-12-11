"""Blueprint do simulador de dívidas (SAC×Price e avalanche/bola de neve)."""

from __future__ import annotations

from decimal import Decimal

from flask import Blueprint, jsonify, request

from money99.api._common import error
from money99.domain.debt import DebtInput, LoanTerms, loan_summary, simulate_payoff

bp = Blueprint("debt", __name__, url_prefix="/api/debt")


def _decimal(value) -> Decimal:
    """Converte número JSON (float) para Decimal exato via texto."""
    if isinstance(value, Decimal):
        return value
    return Decimal(str(value))


@bp.post("/simulate")
def simulate():
    payload = request.get_json(silent=True) or {}
    mode = str(payload.get("mode") or "compare").lower()
    try:
        if mode == "compare":
            terms = LoanTerms(
                principal_cents=int(payload.get("principal_cents") or 0),
                monthly_rate_pct=_decimal(payload.get("monthly_rate_pct", 0)),
                months=int(payload.get("months") or 0),
            )
            return jsonify({
                "sac": loan_summary("sac", terms),
                "price": loan_summary("price", terms),
            })
        if mode == "payoff":
            debts = [
                DebtInput(
                    name=str(item.get("name") or "Dívida"),
                    balance_cents=int(item.get("balance_cents") or 0),
                    monthly_rate_pct=_decimal(item.get("monthly_rate_pct", 0)),
                    min_payment_cents=int(item.get("min_payment_cents") or 0),
                )
                for item in (payload.get("debts") or [])
                if isinstance(item, dict)
            ]
            return jsonify(simulate_payoff(
                debts,
                extra_monthly_cents=int(payload.get("extra_monthly_cents") or 0),
                strategy=str(payload.get("strategy") or "avalanche"),
            ))
        return error("mode inválido (compare|payoff)")
    except (ValueError, TypeError, ArithmeticError) as exc:
        return error(str(exc))
