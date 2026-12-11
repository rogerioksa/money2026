"""Blueprint de favorecidos (clientes/fornecedores — Business)."""

from __future__ import annotations

from flask import Blueprint, jsonify, request

from money99.api._common import error, get_repo
from money99.domain.favorecido import Favorecido

bp = Blueprint("favorecidos", __name__, url_prefix="/api/favorecidos")


def _serialize(fav):
    return {
        "id": fav.id,
        "name": fav.name,
        "kind": fav.kind,
        "document": fav.document,
        "phone": fav.phone,
        "email": fav.email,
        "notes": fav.notes,
        "active": fav.active,
        "payment_terms_days": fav.payment_terms_days,
        "credit_limit": fav.credit_limit,
    }


def _from_payload(payload: dict, existing: Favorecido | None = None) -> Favorecido:
    def pick(key, default):
        return payload[key] if key in payload else default

    base = existing
    return Favorecido(
        id=base.id if base else None,
        name=str(pick("name", base.name if base else "")),
        kind=str(pick("kind", base.kind if base else "supplier")),
        document=str(pick("document", base.document if base else "") or ""),
        phone=str(pick("phone", base.phone if base else "") or ""),
        email=str(pick("email", base.email if base else "") or ""),
        notes=str(pick("notes", base.notes if base else "") or ""),
        active=bool(pick("active", base.active if base else True)),
        payment_terms_days=int(
            pick("payment_terms_days", base.payment_terms_days if base else 0) or 0
        ),
        credit_limit=int(pick("credit_limit", base.credit_limit if base else 0) or 0),
    )


@bp.get("")
def list_favorecidos():
    repo = get_repo()
    active_only = request.args.get("active_only") == "1"
    kind = request.args.get("kind")
    favs = repo.list_favorecidos(active_only=active_only)
    if kind:
        favs = [f for f in favs if f.kind == kind]
    return jsonify([_serialize(f) for f in favs])


@bp.get("/<int:favorecido_id>")
def get_favorecido(favorecido_id: int):
    repo = get_repo()
    try:
        return jsonify(_serialize(repo.get_favorecido(favorecido_id)))
    except LookupError as exc:
        return error(str(exc), 404)


@bp.post("")
def create_favorecido():
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        created = repo.add_favorecido(_from_payload(payload))
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify(_serialize(created)), 201


@bp.put("/<int:favorecido_id>")
def update_favorecido(favorecido_id: int):
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        existing = repo.get_favorecido(favorecido_id)
        updated = repo.update_favorecido(_from_payload(payload, existing))
    except LookupError as exc:
        return error(str(exc), 404)
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify(_serialize(updated))


@bp.delete("/<int:favorecido_id>")
def delete_favorecido(favorecido_id: int):
    repo = get_repo()
    try:
        repo.delete_favorecido(favorecido_id)
    except LookupError as exc:
        return error(str(exc), 404)
    except ValueError as exc:
        return error(str(exc))
    return jsonify({"ok": True})
