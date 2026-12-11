"""Blueprint de títulos a pagar/receber (CAR/CAP)."""

from __future__ import annotations

from datetime import date
from uuid import uuid4

from flask import Blueprint, jsonify, request

from money99.api._common import error, get_repo
from money99.domain.title import Title, TitleStatus, build_series
from money99.domain.transaction import Transaction
from money99.services import titles as titles_service

bp = Blueprint("titles", __name__, url_prefix="/api/titles")


def _serialize(title):
    return {
        "id": title.id,
        "type": title.type,
        "description": title.description,
        "amount": title.amount,
        "due_date": title.due_date,
        "status": title.status,
        "account_id": title.account_id,
        "category_id": title.category_id,
        "cost_center_id": title.cost_center_id,
        "favorecido": title.favorecido,
        "favorecido_id": title.favorecido_id,
        "invoice_id": title.invoice_id,
        "card_invoice_id": title.card_invoice_id,
        "notes": title.notes,
        "paid_date": title.paid_date,
        "paid_amount": title.paid_amount,
        "recurrence_id": title.recurrence_id,
        "recurrence_kind": title.recurrence_kind,
        "recurrence_interval": title.recurrence_interval,
        "installment_no": title.installment_no,
        "installment_total": title.installment_total,
    }


def _clean_int(value) -> int | None:
    if value is None or value == "":
        return None
    return int(value)


def _title_from_payload(payload: dict, repo, existing: Title | None = None) -> Title:
    """Monta e valida um título a partir do payload, resolvendo vínculos."""
    base = existing

    def pick(key, default):
        return payload[key] if key in payload else default

    title = Title(
        id=base.id if base else None,
        type=str(pick("type", base.type if base else "payable")),
        description=str(pick("description", base.description if base else "")),
        amount=int(pick("amount", base.amount if base else 0)),
        due_date=str(pick("due_date", base.due_date if base else "")),
        status=str(pick("status", base.status if base else TitleStatus.OPEN)),
        account_id=_clean_int(pick("account_id", base.account_id if base else None)),
        category_id=_clean_int(pick("category_id", base.category_id if base else None)),
        cost_center_id=_clean_int(
            pick("cost_center_id", base.cost_center_id if base else None)
        ),
        favorecido=str(pick("favorecido", base.favorecido if base else "") or ""),
        favorecido_id=_clean_int(pick("favorecido_id", base.favorecido_id if base else None)),
        notes=str(pick("notes", base.notes if base else "") or ""),
        paid_date=str(pick("paid_date", base.paid_date if base else "") or ""),
        paid_amount=int(pick("paid_amount", base.paid_amount if base else 0) or 0),
        recurrence_id=base.recurrence_id if base else "",
        recurrence_kind=base.recurrence_kind if base else "",
        recurrence_interval=base.recurrence_interval if base else "",
        installment_no=base.installment_no if base else 1,
        installment_total=base.installment_total if base else 1,
        invoice_id=base.invoice_id if base else None,
        card_invoice_id=base.card_invoice_id if base else None,
    )

    if title.account_id is not None:
        repo.get_account(title.account_id)
    if title.category_id is not None:
        repo.get_category(title.category_id)
    if title.cost_center_id is not None:
        repo.get_cost_center(title.cost_center_id)
    if title.favorecido_id is not None:
        repo.get_favorecido(title.favorecido_id)
    return title


@bp.get("")
def list_titles():
    repo = get_repo()
    type_filter = request.args.get("type")
    status_filter = request.args.get("status")
    titles = repo.list_titles(type=type_filter, status=status_filter)
    return jsonify([_serialize(t) for t in titles])


@bp.get("/descriptions")
def list_title_descriptions():
    repo = get_repo()
    return jsonify(repo.list_title_descriptions(
        query=request.args.get("q", ""),
        limit=request.args.get("limit", 0, type=int),
    ))


@bp.get("/suggest-link")
def suggest_title_link():
    description = request.args.get("description", "")
    repo = get_repo()
    return jsonify(repo.suggest_title_link(description))


@bp.post("")
def create_title():
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        title = _title_from_payload(payload, repo)
    except LookupError as exc:
        return error(str(exc), 404)
    except (TypeError, ValueError) as exc:
        return error(str(exc))
    created = repo.add_title(title)
    return jsonify(_serialize(created)), 201


@bp.post("/boleto")
def create_from_boleto():
    """Captura um boleto pela linha digitável e cria o título a pagar."""
    from money99.domain.boleto import parse_boleto_line

    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        parsed = parse_boleto_line(str(payload.get("line") or ""))
        account_id = _clean_int(payload.get("account_id"))
        if account_id is not None:
            repo.get_account(account_id)
        category_id = _clean_int(payload.get("category_id"))
        if category_id is not None:
            repo.get_category(category_id)
        description = str(payload.get("description") or "").strip() or (
            f"Boleto {parsed['bank_code']} …{parsed['barcode'][-4:]}"
        )
        created = repo.add_title(Title(
            type="payable",
            description=description,
            amount=parsed["amount_cents"],
            due_date=parsed["due_date"],
            account_id=account_id,
            category_id=category_id,
            notes=f"Linha digitável: {parsed['linha_digitavel']}",
        ))
    except LookupError as exc:
        return error(str(exc), 404)
    except (TypeError, ValueError) as exc:
        return error(str(exc))
    return jsonify({**_serialize(created), "boleto": parsed}), 201


@bp.post("/series")
def create_title_series():
    """Cria uma série de parcelas (consórcio, financiamento, assinatura etc.)."""
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        base = _title_from_payload(payload, repo)
        interval = str(
            payload.get("interval") or payload.get("recurrence_interval") or ""
        )
        count = int(payload.get("installments") or payload.get("count") or 0)
        kind = str(payload.get("recurrence_kind") or payload.get("kind") or "")
        items = build_series(
            base,
            interval=interval,
            count=count,
            recurrence_id=uuid4().hex,
            kind=kind,
        )
    except LookupError as exc:
        return error(str(exc), 404)
    except (TypeError, ValueError) as exc:
        return error(str(exc))

    created = [repo.add_title(item) for item in items]
    return jsonify({
        "recurrence_id": created[0].recurrence_id,
        "items": [_serialize(t) for t in created],
    }), 201


@bp.put("/<int:title_id>")
def update_title(title_id: int):
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        existing = repo.get_title(title_id)
        title = _title_from_payload(payload, repo, existing)
        updated = repo.update_title(title)
    except LookupError as exc:
        return error(str(exc), 404)
    except (TypeError, ValueError) as exc:
        return error(str(exc))
    return jsonify(_serialize(updated))


@bp.post("/batch-edit")
def batch_edit_titles():
    """Edita vários títulos em aberto/parciais de uma só vez (parcelas em lote)."""
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        updated = titles_service.batch_edit_titles(
            repo, payload.get("ids"), payload.get("changes") or {}
        )
    except LookupError as exc:
        return error(str(exc), 404)
    except (TypeError, ValueError) as exc:
        return error(str(exc))
    return jsonify({
        "updated": len(updated),
        "items": [_serialize(t) for t in updated],
    })


@bp.get("/candidates")
def title_candidates():
    """Títulos em aberto/parciais compatíveis com uma transação.

    Usado na conciliação: a transação importada abate o título sem duplicar
    lançamento. Títulos com valor exato e vencimento próximo vêm primeiro.
    """
    repo = get_repo()
    account_id = request.args.get("account_id", type=int)
    amount = request.args.get("amount", type=int)
    reference = request.args.get("date", "")
    wanted_type = None
    if amount:
        wanted_type = "payable" if amount < 0 else "receivable"

    def due_distance(due: str) -> int:
        try:
            return abs((date.fromisoformat(due) - date.fromisoformat(reference)).days)
        except (TypeError, ValueError):
            return 9999

    candidates = []
    for title in repo.list_titles():
        if title.status not in (TitleStatus.OPEN, TitleStatus.PARTIAL):
            continue
        if wanted_type and title.type != wanted_type:
            continue
        if account_id is not None and title.account_id not in (None, account_id):
            continue
        pending = titles_service.remaining_amount(title)
        if pending <= 0:
            continue
        exact = amount is not None and pending == abs(amount)
        candidates.append((
            not exact,
            due_distance(title.due_date),
            title.due_date,
            title.id,
            title,
            pending,
        ))
    candidates.sort(key=lambda item: item[:4])
    return jsonify([
        {**_serialize(title), "remaining": pending}
        for _, _, _, _, title, pending in candidates[:50]
    ])


@bp.post("/<int:title_id>/pay")
def pay_title(title_id: int):
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        title = repo.get_title(title_id)
    except LookupError as exc:
        return error(str(exc), 404)
    if title.status == "paid":
        return jsonify(_serialize(title))
    paid_date = str(payload.get("paid_date") or date.today().isoformat())
    pay_amount = payload.get("amount", title.amount - title.paid_amount)
    try:
        pay_amount = int(pay_amount)
    except (TypeError, ValueError):
        return error("valor pago inválido")
    if pay_amount <= 0:
        return error("valor pago deve ser positivo")
    remaining = title.amount - title.paid_amount
    if pay_amount > remaining:
        pay_amount = remaining
    account_id = payload.get("account_id", title.account_id)
    if account_id is not None:
        account_id = int(account_id)
        try:
            repo.get_account(account_id)
        except LookupError as exc:
            return error(str(exc), 404)
    try:
        if account_id is not None:
            amount = pay_amount if title.type == "receivable" else -pay_amount
            if title.installment_total > 1:
                description = (
                    f"{title.description} "
                    f"(parcela {title.installment_no}/{title.installment_total})"
                )
            else:
                description = f"{title.description} (título)"
            created = repo.add_transaction(Transaction(
                date=paid_date,
                description=description,
                account_id=account_id,
                amount=amount,
                category_id=title.category_id,
                cost_center_id=title.cost_center_id,
            ))
            # A baixa usa o mesmo caminho da conciliação: transação + vínculo.
            updated, _ = titles_service.settle_title(repo, title_id, created.id)
        else:
            paid = title.paid_amount + pay_amount
            title.paid_amount = min(title.amount, paid)
            title.paid_date = paid_date
            title.status = (
                TitleStatus.PAID if title.paid_amount >= title.amount
                else TitleStatus.PARTIAL
            )
            updated = repo.update_title(title)
    except (ValueError, TypeError, LookupError) as exc:
        repo.session.rollback()
        return error(str(exc))
    return jsonify(_serialize(updated))


@bp.get("/alerts")
def title_alerts():
    repo = get_repo()
    today = date.today().isoformat()
    overdue = []
    upcoming = []
    for title in repo.list_titles(status="open"):
        if title.due_date < today:
            overdue.append(_serialize(title))
        elif title.due_date <= _add_days(today, 7):
            upcoming.append(_serialize(title))
    return jsonify({"overdue": overdue, "upcoming": upcoming})


def _add_days(iso: str, days: int) -> str:
    from datetime import date, timedelta

    y, m, d = (int(x) for x in iso.split("-"))
    return (date(y, m, d) + timedelta(days=days)).isoformat()


@bp.delete("/series/<recurrence_id>")
def delete_title_series(recurrence_id: str):
    repo = get_repo()
    try:
        result = repo.delete_title_series(recurrence_id)
    except LookupError as exc:
        return error(str(exc), 404)
    except ValueError as exc:
        return error(str(exc))
    return jsonify({"ok": True, **result})


@bp.delete("/<int:title_id>")
def delete_title(title_id: int):
    repo = get_repo()
    try:
        repo.delete_title(title_id)
    except LookupError as exc:
        return error(str(exc), 404)
    return jsonify({"ok": True})
