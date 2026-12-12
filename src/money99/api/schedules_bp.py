"""Blueprint de transações recorrentes agendadas (Bills & Deposits)."""

from __future__ import annotations

from flask import Blueprint, jsonify, request

from money99.api._common import error, get_repo
from money99.domain.scheduled import ScheduledTransaction
from money99.services import schedules

bp = Blueprint("scheduled", __name__, url_prefix="/api/scheduled")


def _clean_int(value):
    if value is None or value == "":
        return None
    return int(value)


def _serialize(item: ScheduledTransaction) -> dict:
    return {
        "id": item.id,
        "account_id": item.account_id,
        "category_id": item.category_id,
        "cost_center_id": item.cost_center_id,
        "description": item.description,
        "amount": item.amount,
        "frequency": item.frequency,
        "next_date": item.next_date,
        "anchor_date": item.anchor_date,
        "end_date": item.end_date,
        "total_count": item.total_count,
        "generated_count": item.generated_count,
        "generate_as": item.generate_as,
        "active": item.active,
    }


def _from_payload(
    payload: dict, existing: ScheduledTransaction | None = None
) -> ScheduledTransaction:
    def pick(key, default):
        return payload[key] if key in payload else default

    base = existing
    return ScheduledTransaction(
        id=base.id if base else None,
        account_id=int(pick("account_id", base.account_id if base else 0)),
        category_id=_clean_int(pick("category_id", base.category_id if base else None)),
        cost_center_id=_clean_int(pick("cost_center_id", base.cost_center_id if base else None)),
        description=str(pick("description", base.description if base else "") or ""),
        amount=int(pick("amount", base.amount if base else 0) or 0),
        frequency=str(pick("frequency", base.frequency if base else "monthly")),
        next_date=str(pick("next_date", base.next_date if base else "")),
        anchor_date=str(pick("anchor_date", base.anchor_date if base else "") or ""),
        end_date=str(pick("end_date", base.end_date if base else "") or ""),
        total_count=int(pick("total_count", base.total_count if base else 0) or 0),
        generated_count=int(pick("generated_count", base.generated_count if base else 0) or 0),
        generate_as=str(pick("generate_as", base.generate_as if base else "transaction")),
        active=bool(pick("active", base.active if base else True)),
    )


@bp.get("")
def list_scheduled():
    repo = get_repo()
    active_only = request.args.get("active_only") == "1"
    return jsonify([_serialize(i) for i in repo.list_scheduled(active_only=active_only)])


@bp.post("")
def create_scheduled():
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        created = repo.add_scheduled(_from_payload(payload))
    except LookupError as exc:
        return error(str(exc), 404)
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify(_serialize(created)), 201


@bp.put("/<int:scheduled_id>")
def update_scheduled(scheduled_id: int):
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        existing = repo.get_scheduled(scheduled_id)
        updated = repo.update_scheduled(_from_payload(payload, existing))
    except LookupError as exc:
        return error(str(exc), 404)
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify(_serialize(updated))


@bp.delete("/<int:scheduled_id>")
def delete_scheduled(scheduled_id: int):
    repo = get_repo()
    try:
        repo.delete_scheduled(scheduled_id)
    except LookupError as exc:
        return error(str(exc), 404)
    return jsonify({"ok": True})


@bp.post("/run")
def run_due():
    repo = get_repo()
    try:
        result = schedules.materialize_due(repo)
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify(result)
