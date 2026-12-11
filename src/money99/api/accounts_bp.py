"""Blueprint de contas."""

from __future__ import annotations

from flask import Blueprint, jsonify, request

from money99.api._common import error, get_repo
from money99.domain.account import Account, AccountType

bp = Blueprint("accounts", __name__, url_prefix="/api/accounts")


def _serialize(repo, account: Account) -> dict:
    balances = repo.account_balances(account.id)
    committed = 0
    if account.type == AccountType.CREDIT:
        from money99.services.cards import committed_for_account

        committed = committed_for_account(repo, account.id)
    return {
        "id": account.id,
        "name": account.name,
        "type": account.type.value,
        "initial_balance": account.initial_balance,
        "active": account.active,
        "credit_limit": account.credit_limit,
        "closing_day": account.closing_day,
        "due_day": account.due_day,
        "loan_monthly_rate": str(account.loan_monthly_rate),
        "loan_min_payment": account.loan_min_payment,
        "card_committed": committed,
        "balance": balances["balance"],
        "future": balances["future"],
    }


def _clean_day(payload: dict, key: str, default=None):
    value = payload.get(key, default)
    if value is None or value == "":
        return None
    return int(value)


def _account_from_payload(payload: dict, current: Account | None = None) -> Account:
    def pick(key, default):
        return payload[key] if key in payload else default

    return Account(
        id=current.id if current else None,
        name=str(pick("name", current.name if current else "")),
        type=payload.get("type", current.type.value if current else "bank"),
        initial_balance=int(
            pick("initial_balance", current.initial_balance if current else 0) or 0
        ),
        active=bool(pick("active", current.active if current else True)),
        credit_limit=int(pick("credit_limit", current.credit_limit if current else 0) or 0),
        closing_day=_clean_day(payload, "closing_day", current.closing_day if current else None),
        due_day=_clean_day(payload, "due_day", current.due_day if current else None),
        loan_monthly_rate=pick("loan_monthly_rate", current.loan_monthly_rate if current else "0"),
        loan_min_payment=int(
            pick("loan_min_payment", current.loan_min_payment if current else 0) or 0
        ),
    )


@bp.get("")
def list_accounts():
    repo = get_repo()
    active_only = request.args.get("active") == "1"
    return jsonify([_serialize(repo, a) for a in repo.list_accounts(active_only=active_only)])


@bp.post("")
def create_account():
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        created = repo.add_account(_account_from_payload(payload))
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify(_serialize(repo, created)), 201


@bp.get("/<int:account_id>")
def get_account(account_id: int):
    repo = get_repo()
    try:
        account = repo.get_account(account_id)
    except LookupError as exc:
        return error(str(exc), 404)
    return jsonify(_serialize(repo, account))


@bp.put("/<int:account_id>")
def update_account(account_id: int):
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        current = repo.get_account(account_id)
        updated = repo.update_account(_account_from_payload(payload, current))
    except LookupError as exc:
        return error(str(exc), 404)
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify(_serialize(repo, updated))


@bp.delete("/<int:account_id>")
def delete_account(account_id: int):
    repo = get_repo()
    try:
        repo.delete_account(account_id)
    except LookupError as exc:
        return error(str(exc), 404)
    except ValueError as exc:
        return error(str(exc))
    return jsonify({"ok": True})


@bp.get("/<int:account_id>/balance")
def account_balance(account_id: int):
    repo = get_repo()
    as_of = request.args.get("as_of") or None
    try:
        balances = repo.account_balances(account_id, as_of=as_of)
    except LookupError as exc:
        return error(str(exc), 404)
    return jsonify(balances)


@bp.get("/<int:account_id>/reconciliation")
def reconciliation(account_id: int):
    from money99.services.reconcile import reconciliation_summary

    repo = get_repo()
    try:
        repo.get_account(account_id)
    except LookupError as exc:
        return error(str(exc), 404)
    return jsonify(reconciliation_summary(repo, account_id))


def _account_type_ok(value: str) -> bool:
    return value in {t.value for t in AccountType}
