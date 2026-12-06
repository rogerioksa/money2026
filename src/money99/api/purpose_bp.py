"""Blueprint do Propósito 90 dias (propósito + check-ins diários)."""

from __future__ import annotations

from datetime import date

from flask import Blueprint, jsonify, request

from money99.api._common import error, get_repo
from money99.domain.purpose import PurposeCycle, in_cycle, parse_iso, validate_slot
from money99.services.purpose import build_summary

bp = Blueprint("purpose", __name__, url_prefix="/api/purpose")


def _today() -> str:
    return date.today().isoformat()


def _payload() -> dict:
    return request.get_json(silent=True) or {}


def _summary(repo) -> dict:
    cycle = repo.get_purpose_cycle()
    if cycle is None:
        return {"cycle": None}
    return {"cycle": build_summary(cycle, repo.list_purpose_checkins(cycle.id), _today())}


def _checkin_args(payload: dict) -> tuple[str, str]:
    slot = str(payload.get("slot") or request.args.get("slot") or "")
    check_date = str(payload.get("date") or request.args.get("date") or _today())
    validate_slot(slot)
    parse_iso(check_date)
    return check_date, slot


@bp.get("")
def get_purpose():
    return jsonify(_summary(get_repo()))


@bp.put("")
def save_purpose():
    payload = _payload()
    repo = get_repo()
    try:
        cycle = PurposeCycle(
            text=str(payload.get("text", "")),
            reason=str(payload.get("reason", "") or ""),
        )
    except (ValueError, TypeError) as exc:
        return error(str(exc))

    current = repo.get_purpose_cycle()
    start_date = current.start_date if current is not None else _today()
    requested_start = payload.get("start_date")
    if requested_start:
        try:
            start_date = parse_iso(str(requested_start)).isoformat()
        except (ValueError, TypeError) as exc:
            return error(str(exc))

    repo.save_purpose_cycle(cycle.text, cycle.reason, start_date=start_date)
    return jsonify(_summary(repo))


@bp.post("/checkin")
def create_checkin():
    repo = get_repo()
    cycle = repo.get_purpose_cycle()
    if cycle is None:
        return error("defina seu propósito antes de fazer check-in")
    try:
        check_date, slot = _checkin_args(_payload())
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    if check_date > _today():
        return error("não é possível fazer check-in em data futura")
    if not in_cycle(cycle.start_date, check_date):
        return error("data fora do ciclo de 90 dias")
    repo.add_purpose_checkin(cycle.id, check_date, slot)
    return jsonify(_summary(repo))


@bp.delete("/checkin")
def delete_checkin():
    repo = get_repo()
    cycle = repo.get_purpose_cycle()
    if cycle is None:
        return error("defina seu propósito antes de fazer check-in")
    try:
        check_date, slot = _checkin_args(_payload())
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    if not in_cycle(cycle.start_date, check_date):
        return error("data fora do ciclo de 90 dias")
    repo.delete_purpose_checkin(cycle.id, check_date, slot)
    return jsonify(_summary(repo))


@bp.post("/restart")
def restart_purpose():
    repo = get_repo()
    try:
        repo.restart_purpose_cycle()
    except LookupError as exc:
        return error(str(exc))
    return jsonify(_summary(repo))
