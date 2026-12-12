"""Blueprint do planejador de longo prazo (Lifetime/FIRE) — simulação pura."""

from __future__ import annotations

from datetime import date

from flask import Blueprint, jsonify, request

from money99.api._common import error, get_repo
from money99.domain.lifetime import LifetimeAssumptions, LifetimeGoal, project_lifetime
from money99.services.reports import net_worth

bp = Blueprint("lifetime", __name__, url_prefix="/api/lifetime")


@bp.post("/projection")
def projection():
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        wealth = payload.get("current_wealth_cents")
        if wealth is None:
            wealth = net_worth(repo)["total"]
        goals = [
            LifetimeGoal(
                name=str(item.get("name") or "Meta"),
                target_cents=int(item.get("target_cents") or 0),
                target_year=int(item.get("target_year") or 0),
            )
            for item in (payload.get("goals") or [])
            if isinstance(item, dict)
        ]
        assumptions = LifetimeAssumptions(
            current_age=int(payload.get("current_age") or 0),
            retirement_age=int(payload.get("retirement_age") or 0),
            monthly_income_cents=int(payload.get("monthly_income_cents") or 0),
            monthly_expense_cents=int(payload.get("monthly_expense_cents") or 0),
            current_wealth_cents=int(wealth or 0),
            inflation_pct=payload.get("inflation_pct", "4.5"),
            real_return_pct=payload.get("real_return_pct", "6"),
            income_growth_pct=payload.get("income_growth_pct", "0"),
            goals=goals,
        )
        result = project_lifetime(assumptions, current_year=date.today().year)
        result["assumptions"] = {
            "current_age": assumptions.current_age,
            "retirement_age": assumptions.retirement_age,
            "monthly_income_cents": assumptions.monthly_income_cents,
            "monthly_expense_cents": assumptions.monthly_expense_cents,
            "current_wealth_cents": assumptions.current_wealth_cents,
            "inflation_pct": str(assumptions.inflation_pct),
            "real_return_pct": str(assumptions.real_return_pct),
            "income_growth_pct": str(assumptions.income_growth_pct),
        }
        return jsonify(result)
    except (ValueError, TypeError, ArithmeticError) as exc:
        return error(str(exc))
