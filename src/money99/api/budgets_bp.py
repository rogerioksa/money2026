"""Blueprint de orçamentos (mensal real; anual dividido em 12 como fallback)."""

from __future__ import annotations

from datetime import date

from flask import Blueprint, jsonify, request

from money99.api._common import error, get_repo
from money99.services.budget import (
    actual_by_account,
    annual_budget_report,
    budget_alerts,
    budget_report,
)

bp = Blueprint("budgets", __name__, url_prefix="/api/budgets")


@bp.get("")
def get_budget():
    repo = get_repo()
    try:
        year = request.args.get("year", type=int)
        month = request.args.get("month", type=int)
    except ValueError:
        return error("ano/mês inválidos")
    if year is None:
        return error("ano é obrigatório")
    kind = request.args.get("kind", "expense")
    if kind not in ("income", "expense"):
        return error("kind inválido")
    if month is None:
        return jsonify(annual_budget_report(repo, year, kind))
    if month < 1 or month > 12:
        return error("mês inválido")
    return jsonify(budget_report(repo, year, month, kind))


@bp.put("")
def set_budget():
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        year = int(payload.get("year"))
        category_id = int(payload.get("category_id"))
        month = payload.get("month")
        month = int(month) if month not in (None, "") else date.today().month
        planned = payload.get("planned", None)
        annual_planned = payload.get("annual_planned", None)
        planned_int = int(planned) if planned is not None else None
        annual_int = int(annual_planned) if annual_planned is not None else None
    except (TypeError, ValueError):
        return error("campos year/month/category_id inválidos")
    if not (1 <= month <= 12):
        return error("mês inválido")
    if (planned_int is not None and planned_int < 0) or (
        annual_int is not None and annual_int < 0
    ):
        return error("valor planejado deve ser positivo")
    if planned_int is None and annual_int is None:
        return error("informe planned (mensal) ou annual_planned")
    try:
        repo.get_category(category_id)
    except LookupError as exc:
        return error(str(exc), 404)
    response: dict = {"ok": True}
    if planned_int is not None:
        repo.set_budget(year, month, category_id, planned_int)
        response["planned"] = planned_int
        response["month"] = month
    if annual_int is not None:
        repo.set_annual_budget(year, category_id, annual_int)
        response["annual_planned"] = annual_int
    return jsonify(response)


@bp.get("/accounts")
def get_budget_accounts():
    repo = get_repo()
    try:
        year = request.args.get("year", type=int)
        month = request.args.get("month", type=int)
    except ValueError:
        return error("ano/mês inválidos")
    if year is None:
        return error("ano é obrigatório")
    return jsonify(actual_by_account(repo, year, month))


@bp.get("/alerts")
def get_budget_alerts():
    repo = get_repo()
    try:
        year = request.args.get("year", type=int)
        month = request.args.get("month", type=int)
    except ValueError:
        return error("ano/mês inválidos")
    if year is None or month is None:
        return error("ano e mês são obrigatórios")
    return jsonify(budget_alerts(repo, year, month))
