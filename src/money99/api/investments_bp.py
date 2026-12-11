"""Blueprint de investimentos (B3): ativos, eventos, resumo e importação."""

from __future__ import annotations

from flask import Blueprint, jsonify, request

from money99.api._common import error, get_repo
from money99.domain.investments import InvestmentAsset
from money99.services import investments

bp = Blueprint("investments", __name__, url_prefix="/api/investments")


def _serialize_asset(asset):
    return {
        "id": asset.id,
        "ticker": asset.ticker,
        "name": asset.name,
        "asset_class": asset.asset_class,
        "indexator": asset.indexator if not asset.is_variable else "",
        "contracted_rate": str(asset.contracted_rate),
        "current_price_cents": asset.current_price_cents,
        "active": asset.active,
    }


def _serialize_event(event):
    return {
        "id": event.id,
        "asset_id": event.asset_id,
        "date": event.date,
        "type": event.type,
        "qty": str(event.qty),
        "unit_price_cents": event.unit_price_cents,
        "amount_cents": event.amount_cents,
        "external_id": event.external_id,
        "notes": event.notes,
    }


def _asset_from_payload(payload: dict, existing: InvestmentAsset | None = None) -> InvestmentAsset:
    def pick(key, default):
        return payload[key] if key in payload else default

    base = existing
    current_price = pick("current_price_cents", base.current_price_cents if base else None)
    return InvestmentAsset(
        id=base.id if base else None,
        ticker=str(pick("ticker", base.ticker if base else "")),
        asset_class=str(pick("asset_class", base.asset_class if base else "stock")),
        name=str(pick("name", base.name if base else "") or ""),
        indexator=str(pick("indexator", base.indexator if base else "prefixado")),
        contracted_rate=pick("contracted_rate", base.contracted_rate if base else "0"),
        current_price_cents=int(current_price) if current_price not in (None, "") else None,
        active=bool(pick("active", base.active if base else True)),
    )


@bp.get("/assets")
def list_assets():
    repo = get_repo()
    active_only = request.args.get("active_only") == "1"
    return jsonify([
        _serialize_asset(a)
        for a in repo.list_investment_assets(active_only=active_only)
    ])


@bp.post("/assets")
def create_asset():
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        created = repo.add_investment_asset(_asset_from_payload(payload))
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify(_serialize_asset(created)), 201


@bp.put("/assets/<int:asset_id>")
def update_asset(asset_id: int):
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        existing = repo.get_investment_asset(asset_id)
        updated = repo.update_investment_asset(_asset_from_payload(payload, existing))
    except LookupError as exc:
        return error(str(exc), 404)
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify(_serialize_asset(updated))


@bp.delete("/assets/<int:asset_id>")
def delete_asset(asset_id: int):
    repo = get_repo()
    try:
        repo.delete_investment_asset(asset_id)
    except LookupError as exc:
        return error(str(exc), 404)
    except ValueError as exc:
        return error(str(exc))
    return jsonify({"ok": True})


@bp.get("/assets/<int:asset_id>/events")
def list_events(asset_id: int):
    repo = get_repo()
    try:
        repo.get_investment_asset(asset_id)
    except LookupError as exc:
        return error(str(exc), 404)
    return jsonify([_serialize_event(e) for e in repo.list_investment_events(asset_id)])


@bp.post("/events")
def create_event():
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        event, created = investments.create_event(repo, payload)
    except LookupError as exc:
        return error(str(exc), 404)
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify(_serialize_event(event)), (201 if created else 200)


@bp.delete("/events/<int:event_id>")
def delete_event(event_id: int):
    repo = get_repo()
    try:
        repo.delete_investment_event(event_id)
    except LookupError as exc:
        return error(str(exc), 404)
    return jsonify({"ok": True})


@bp.get("/summary")
def summary():
    repo = get_repo()
    result = investments.portfolio_summary(repo, as_of=request.args.get("as_of") or None)
    return jsonify(result)


@bp.post("/import")
def import_events():
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        rows = investments.parse_import_rows(
            payload.get("content", ""), str(payload.get("filename") or "")
        )
        result = investments.import_events(repo, rows)
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify(result), 201
