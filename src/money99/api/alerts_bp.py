"""Blueprint de regras de alerta configuráveis (Advisor)."""

from __future__ import annotations

from flask import Blueprint, jsonify, request

from money99.api._common import error, get_repo
from money99.domain.alerts import AlertRule

bp = Blueprint("alerts", __name__, url_prefix="/api/alerts")


def _serialize(rule: AlertRule) -> dict:
    return {
        "id": rule.id,
        "type": rule.type,
        "scope_type": rule.scope_type,
        "scope_id": rule.scope_id,
        "threshold_pct": int(rule.threshold_pct),
        "min_balance_cents": int(rule.min_balance_cents),
        "active": rule.active,
    }


def _clean_int(value):
    if value is None or value == "":
        return None
    return int(value)


def _from_payload(payload: dict, existing: AlertRule | None = None) -> AlertRule:
    def pick(key, default):
        return payload[key] if key in payload else default

    base = existing
    return AlertRule(
        id=base.id if base else None,
        type=str(pick("type", base.type if base else "percent_budget")),
        scope_type=str(pick("scope_type", base.scope_type if base else "global")),
        scope_id=_clean_int(pick("scope_id", base.scope_id if base else None)),
        threshold_pct=int(pick("threshold_pct", base.threshold_pct if base else 80) or 80),
        min_balance_cents=int(
            pick("min_balance_cents", base.min_balance_cents if base else 0) or 0
        ),
        active=bool(pick("active", base.active if base else True)),
    )


@bp.get("")
def list_alerts():
    repo = get_repo()
    active_only = request.args.get("active_only") == "1"
    return jsonify([_serialize(r) for r in repo.list_alert_rules(active_only=active_only)])


@bp.post("")
def create_alert():
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        created = repo.add_alert_rule(_from_payload(payload))
    except LookupError as exc:
        return error(str(exc), 404)
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify(_serialize(created)), 201


@bp.put("/<int:rule_id>")
def update_alert(rule_id: int):
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        existing = repo.get_alert_rule(rule_id)
        updated = repo.update_alert_rule(_from_payload(payload, existing))
    except LookupError as exc:
        return error(str(exc), 404)
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify(_serialize(updated))


@bp.delete("/<int:rule_id>")
def delete_alert(rule_id: int):
    repo = get_repo()
    try:
        repo.delete_alert_rule(rule_id)
    except LookupError as exc:
        return error(str(exc), 404)
    return jsonify({"ok": True})
