"""Blueprint do catálogo de produtos/serviços (Business)."""

from __future__ import annotations

from flask import Blueprint, jsonify, request

from money99.api._common import error, get_repo
from money99.domain.business import CatalogItem, parse_qty

bp = Blueprint("catalog", __name__, url_prefix="/api/catalog")


def _serialize(item):
    return {
        "id": item.id,
        "name": item.name,
        "kind": item.kind,
        "unit_price": item.unit_price,
        "unit": item.unit,
        "description": item.description,
        "tax_code": item.tax_code,
        "stock_qty": str(item.stock_qty),
        "min_stock": str(item.min_stock),
        "low_stock": item.low_stock,
        "active": item.active,
    }


def _from_payload(payload: dict, existing: CatalogItem | None = None) -> CatalogItem:
    def pick(key, default):
        return payload[key] if key in payload else default

    base = existing
    stock = pick("stock_qty", base.stock_qty if base else "0")
    minimum = pick("min_stock", base.min_stock if base else "0")
    return CatalogItem(
        id=base.id if base else None,
        name=str(pick("name", base.name if base else "")),
        kind=str(pick("kind", base.kind if base else "product")),
        unit_price=int(pick("unit_price", base.unit_price if base else 0) or 0),
        unit=str(pick("unit", base.unit if base else "UN") or "UN"),
        description=str(pick("description", base.description if base else "") or ""),
        tax_code=str(pick("tax_code", base.tax_code if base else "") or ""),
        stock_qty=parse_qty(stock),
        min_stock=parse_qty(minimum),
        active=bool(pick("active", base.active if base else True)),
    )


@bp.get("")
def list_catalog():
    repo = get_repo()
    active_only = request.args.get("active_only") == "1"
    return jsonify([_serialize(i) for i in repo.list_catalog_items(active_only=active_only)])


@bp.post("")
def create_catalog_item():
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        created = repo.add_catalog_item(_from_payload(payload))
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify(_serialize(created)), 201


@bp.put("/<int:item_id>")
def update_catalog_item(item_id: int):
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        existing = repo.get_catalog_item(item_id)
        updated = repo.update_catalog_item(_from_payload(payload, existing))
    except LookupError as exc:
        return error(str(exc), 404)
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify(_serialize(updated))


@bp.delete("/<int:item_id>")
def delete_catalog_item(item_id: int):
    repo = get_repo()
    try:
        repo.delete_catalog_item(item_id)
    except LookupError as exc:
        return error(str(exc), 404)
    except ValueError as exc:
        return error(str(exc))
    return jsonify({"ok": True})
