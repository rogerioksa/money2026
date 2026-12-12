"""Blueprint de faturas (Business) e demonstrativo por cliente."""

from __future__ import annotations

from flask import Blueprint, jsonify, request

from money99.api._common import error, get_repo
from money99.services import invoicing
from money99.services.invoicing import effective_status

bp = Blueprint("invoices", __name__, url_prefix="/api/invoices")


def _serialize(repo, invoice):
    title = invoicing.get_invoice_title(repo, invoice)
    return {
        "id": invoice.id,
        "favorecido_id": invoice.favorecido_id,
        "issue_date": invoice.issue_date,
        "due_date": invoice.due_date,
        "status": effective_status(repo, invoice),
        "stored_status": invoice.status,
        "account_id": invoice.account_id,
        "category_id": invoice.category_id,
        "cost_center_id": invoice.cost_center_id,
        "notes": invoice.notes,
        "pix_key": invoice.pix_key,
        "pix_txid": invoice.pix_txid or "",
        "pix_status": invoice.pix_status or "",
        "nfse_protocol": invoice.nfse_protocol or "",
        "nfse_status": invoice.nfse_status or "",
        "pix_payload": invoicing.pix_payload_for_invoice(repo, invoice),
        "discount_amount": invoice.discount_amount,
        "subtotal_amount": invoice.subtotal_amount,
        "total_amount": invoice.total_amount,
        "title_id": title.id if title else None,
        "items": [
            {
                "id": item.id,
                "catalog_item_id": item.catalog_item_id,
                "time_entry_id": item.time_entry_id,
                "description": item.description,
                "kind": item.kind,
                "qty": str(item.qty),
                "unit_price": item.unit_price,
                "line_total": item.line_total,
                "tax_code": item.tax_code,
            }
            for item in invoice.items
        ],
    }


@bp.get("")
def list_invoices():
    repo = get_repo()
    favorecido_id = request.args.get("favorecido_id", type=int)
    invoices = repo.list_invoices(favorecido_id=favorecido_id)
    return jsonify([_serialize(repo, inv) for inv in invoices])


@bp.get("/<int:invoice_id>")
def get_invoice(invoice_id: int):
    repo = get_repo()
    try:
        return jsonify(_serialize(repo, repo.get_invoice(invoice_id)))
    except LookupError as exc:
        return error(str(exc), 404)


@bp.post("")
def create_invoice():
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        created = invoicing.create_invoice(repo, payload)
    except LookupError as exc:
        return error(str(exc), 404)
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify(_serialize(repo, created)), 201


@bp.put("/<int:invoice_id>")
def update_invoice(invoice_id: int):
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        updated = invoicing.update_invoice_header(repo, invoice_id, payload)
    except LookupError as exc:
        return error(str(exc), 404)
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify(_serialize(repo, updated))


@bp.post("/<int:invoice_id>/emit")
def emit_invoice(invoice_id: int):
    repo = get_repo()
    try:
        emitted = invoicing.emit_invoice(repo, invoice_id)
    except LookupError as exc:
        return error(str(exc), 404)
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify(_serialize(repo, emitted))


@bp.post("/<int:invoice_id>/cancel")
def cancel_invoice(invoice_id: int):
    repo = get_repo()
    try:
        cancelled = invoicing.cancel_invoice(repo, invoice_id)
    except LookupError as exc:
        return error(str(exc), 404)
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify(_serialize(repo, cancelled))


@bp.delete("/<int:invoice_id>")
def delete_invoice(invoice_id: int):
    repo = get_repo()
    try:
        invoicing.delete_invoice(repo, invoice_id)
    except LookupError as exc:
        return error(str(exc), 404)
    except ValueError as exc:
        return error(str(exc))
    return jsonify({"ok": True})


@bp.get("/statement/<int:favorecido_id>")
def customer_statement(favorecido_id: int):
    repo = get_repo()
    try:
        statement = invoicing.customer_statement(repo, favorecido_id)
    except LookupError as exc:
        return error(str(exc), 404)
    fav = statement["favorecido"]
    return jsonify({
        "favorecido": {
            "id": fav.id,
            "name": fav.name,
            "kind": fav.kind,
            "document": fav.document,
            "phone": fav.phone,
            "email": fav.email,
            "payment_terms_days": fav.payment_terms_days,
            "credit_limit": fav.credit_limit,
        },
        "titles": [
            {
                "id": t.id,
                "type": t.type,
                "description": t.description,
                "amount": t.amount,
                "paid_amount": t.paid_amount,
                "remaining": max(0, t.amount - max(0, t.paid_amount or 0)),
                "due_date": t.due_date,
                "status": t.status,
                "invoice_id": t.invoice_id,
            }
            for t in statement["titles"]
        ],
        "invoices": [_serialize(repo, inv) for inv in statement["invoices"]],
        "totals": statement["totals"],
    })
