"""Blueprint fiscal BR: DAS-MEI informativo e Carnê-Leão mensal estimado."""

from __future__ import annotations

from decimal import Decimal

from flask import Blueprint, jsonify, request

from money99.api._common import error, get_repo
from money99.services import tax_tables

bp = Blueprint("tax", __name__, url_prefix="/api/tax")


def _decimal(value) -> Decimal:
    if isinstance(value, Decimal):
        return value
    return Decimal(str(value))


@bp.get("/das-mei")
def das_mei():
    repo = get_repo()
    year_raw = request.args.get("year")
    if not year_raw or not str(year_raw).isdigit():
        return error("year é obrigatório")
    year = int(year_raw)
    activities = request.args.get("activities")
    if activities:
        acts = [a.strip().lower() for a in str(activities).split(",") if a.strip()]
    else:
        acts = []
        if repo.profile_id:
            profile = repo.get_profile(repo.profile_id)
            raw = profile.activity
            values = raw if isinstance(raw, (list, tuple)) else [raw]
            acts = [str(getattr(a, "value", a)).strip().lower() for a in values]
    result = tax_tables.das_mei(year, acts)
    result["activities"] = acts
    return jsonify(result)


@bp.post("/carna-leao/simulate")
def carna_leao_simulate():
    payload = request.get_json(silent=True) or {}
    try:
        year = int(payload.get("year") or 0)
        if year <= 0:
            raise ValueError("year é obrigatório")
        income = int(payload.get("monthly_income_cents") or 0)
        deductions = int(payload.get("deductions_cents") or 0)
        if income < 0 or deductions < 0:
            raise ValueError("valores não podem ser negativos")
        result = tax_tables.carna_leao_tax(max(0, income - deductions), year=year)
        result["monthly_income_cents"] = income
        result["deductions_cents"] = deductions
        return jsonify(result)
    except (ValueError, TypeError, ArithmeticError) as exc:
        return error(str(exc))


@bp.get("/tables")
def tables():
    return jsonify({
        "minimum_wage_cents": {
            str(year): cents for year, cents in tax_tables.MINIMUM_WAGE_CENTS.items()
        },
        "das_components_cents": {
            "icms": tax_tables.DAS_ICMS_CENTS,
            "iss": tax_tables.DAS_ISS_CENTS,
            "inss_pct_of_minimum_wage": "5",
        },
        "carna_leao_years": sorted(tax_tables.CARNA_LEAO_BRACKETS.keys()),
    })
