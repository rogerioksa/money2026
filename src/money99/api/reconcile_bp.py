"""Blueprint de conciliação: sugestões de pares e sessões formais por extrato."""

from __future__ import annotations

from flask import Blueprint, jsonify, request

from money99.api._common import error, get_repo
from money99.services import reconcile as reconcile_service
from money99.services.reconcile import suggest_matches

bp = Blueprint("reconcile", __name__, url_prefix="/api/reconcile")


def _serialize_session(summary: dict) -> dict:
    return summary


@bp.get("/suggestions")
def suggestions():
    account_id = request.args.get("account_id", type=int)
    if not account_id:
        return error("account_id obrigatório", 400)
    repo = get_repo()
    return jsonify(suggest_matches(repo, account_id))


@bp.get("/sessions")
def list_sessions():
    repo = get_repo()
    account_id = request.args.get("account_id", type=int)
    sessions = repo.list_reconcile_sessions(account_id=account_id)
    return jsonify([
        reconcile_service.session_summary(repo, session_obj)
        for session_obj in sessions
    ])


@bp.post("/sessions")
def start_session():
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        account_id = int(payload.get("account_id"))
        created = reconcile_service.start_session(
            repo,
            account_id,
            str(payload.get("statement_date") or ""),
            int(payload.get("statement_balance") or 0),
        )
    except LookupError as exc:
        return error(str(exc), 404)
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify(reconcile_service.session_summary(repo, created)), 201


@bp.post("/sessions/<int:session_id>/reconcile")
def reconcile_up_to(session_id: int):
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    ids = payload.get("transaction_ids")
    try:
        summary = reconcile_service.reconcile_up_to(
            repo, session_id, ids if isinstance(ids, list) else None
        )
    except LookupError as exc:
        return error(str(exc), 404)
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify(summary)


@bp.post("/sessions/<int:session_id>/close")
def close_session(session_id: int):
    repo = get_repo()
    try:
        return jsonify(reconcile_service.close_session(repo, session_id))
    except LookupError as exc:
        return error(str(exc), 404)
    except (ValueError, TypeError) as exc:
        return error(str(exc))


@bp.post("/sessions/<int:session_id>/reopen")
def reopen_session(session_id: int):
    repo = get_repo()
    try:
        return jsonify(reconcile_service.reopen_session(repo, session_id))
    except LookupError as exc:
        return error(str(exc), 404)
    except (ValueError, TypeError) as exc:
        return error(str(exc))
