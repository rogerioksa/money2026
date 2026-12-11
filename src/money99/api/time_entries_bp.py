"""Blueprint de apontamento de horas (Time & Billing)."""

from __future__ import annotations

from flask import Blueprint, jsonify, request

from money99.api._common import error, get_repo
from money99.domain.business import TimeEntry, parse_qty

bp = Blueprint("time_entries", __name__, url_prefix="/api/time-entries")


def _serialize(entry):
    return {
        "id": entry.id,
        "favorecido_id": entry.favorecido_id,
        "cost_center_id": entry.cost_center_id,
        "description": entry.description,
        "work_date": entry.work_date,
        "hours": str(entry.hours),
        "hourly_rate": entry.hourly_rate,
        "amount": entry.amount,
        "invoice_id": entry.invoice_id,
    }


def _clean_int(value):
    if value is None or value == "":
        return None
    return int(value)


def _from_payload(payload: dict, existing: TimeEntry | None = None) -> TimeEntry:
    def pick(key, default):
        return payload[key] if key in payload else default

    base = existing
    return TimeEntry(
        id=base.id if base else None,
        favorecido_id=_clean_int(pick("favorecido_id", base.favorecido_id if base else None)),
        cost_center_id=_clean_int(pick("cost_center_id", base.cost_center_id if base else None)),
        description=str(pick("description", base.description if base else "")),
        work_date=str(pick("work_date", base.work_date if base else "")),
        hours=parse_qty(pick("hours", base.hours if base else 1)),
        hourly_rate=int(pick("hourly_rate", base.hourly_rate if base else 0) or 0),
        invoice_id=base.invoice_id if base else None,
    )


def _validate_refs(repo, entry: TimeEntry) -> None:
    if entry.favorecido_id is not None:
        repo.get_favorecido(entry.favorecido_id)
    if entry.cost_center_id is not None:
        repo.get_cost_center(entry.cost_center_id)


@bp.get("")
def list_time_entries():
    repo = get_repo()
    favorecido_id = request.args.get("favorecido_id", type=int)
    only_unbilled = request.args.get("unbilled") == "1"
    entries = repo.list_time_entries(
        favorecido_id=favorecido_id, only_unbilled=only_unbilled
    )
    return jsonify([_serialize(e) for e in entries])


@bp.post("")
def create_time_entry():
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        entry = _from_payload(payload)
        _validate_refs(repo, entry)
        created = repo.add_time_entry(entry)
    except LookupError as exc:
        return error(str(exc), 404)
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify(_serialize(created)), 201


@bp.put("/<int:entry_id>")
def update_time_entry(entry_id: int):
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        existing = repo.get_time_entry(entry_id)
        if existing.invoice_id is not None:
            return error("apontamento já faturado não pode ser alterado")
        entry = _from_payload(payload, existing)
        _validate_refs(repo, entry)
        updated = repo.update_time_entry(entry)
    except LookupError as exc:
        return error(str(exc), 404)
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify(_serialize(updated))


@bp.delete("/<int:entry_id>")
def delete_time_entry(entry_id: int):
    repo = get_repo()
    try:
        repo.delete_time_entry(entry_id)
    except LookupError as exc:
        return error(str(exc), 404)
    except ValueError as exc:
        return error(str(exc))
    return jsonify({"ok": True})
