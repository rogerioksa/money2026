"""Blueprint de faturas de cartão de crédito (ciclo + compras parceladas)."""

from __future__ import annotations

from flask import Blueprint, jsonify, request

from money99.api._common import error, get_repo
from money99.services import cards

bp = Blueprint("card_invoices", __name__, url_prefix="/api/card-invoices")


def _serialize_title(title):
    return {
        "id": title.id,
        "description": title.description,
        "amount": title.amount,
        "due_date": title.due_date,
        "status": title.status,
        "installment_no": title.installment_no,
        "installment_total": title.installment_total,
        "card_invoice_id": title.card_invoice_id,
    }


@bp.get("")
def list_card_invoices():
    repo = get_repo()
    account_id = request.args.get("account_id", type=int)
    return jsonify(cards.list_card_invoices(repo, account_id=account_id))


@bp.post("/purchases")
def create_purchase():
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        result = cards.create_card_purchase(repo, payload)
    except LookupError as exc:
        return error(str(exc), 404)
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify({
        "titles": [_serialize_title(t) for t in result["titles"]],
        "invoices": result["invoices"],
    }), 201


@bp.post("/<int:invoice_id>/pay")
def pay_invoice(invoice_id: int):
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        summary = cards.pay_card_invoice(
            repo,
            invoice_id,
            payload.get("bank_account_id"),
            str(payload.get("paid_date") or ""),
        )
    except LookupError as exc:
        return error(str(exc), 404)
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify(summary)
