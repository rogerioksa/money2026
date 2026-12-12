"""Plataforma (Fase 6): Open Finance, Pix Cobrança, DDA, NFS-e, sync e LGPD.

Provedores reais são plugáveis por ambiente (mock local por padrão):
- ``MONEY99_OF_PROVIDER=http`` + ``MONEY99_OF_BASE_URL``
- ``MONEY99_PIX_PROVIDER=http`` + ``MONEY99_PIX_PSP_BASE_URL``/``_TOKEN``
- ``MONEY99_PIX_WEBHOOK_SECRET`` (HMAC-SHA256 em ``X-Money-Signature``)
- ``MONEY99_NFSE_PROVIDER=http`` + ``MONEY99_NFSE_BASE_URL``/``_CERT``/``_KEY``

Tokens de provedor ficam cifrados no cofre e nunca são serializados.
"""

from __future__ import annotations

import hashlib
import hmac
import json
import os
from datetime import datetime

from flask import Blueprint, Response, jsonify, request, session

from money99.api._common import error, get_repo
from money99.api.invoices_bp import _serialize as serialize_invoice
from money99.api.titles_bp import _serialize as serialize_title
from money99.api.transactions_bp import _serialize as serialize_transaction
from money99.db.models import TitleRow, TransactionRow
from money99.services import dda, nfse, pix_charge
from money99.services import open_finance as of_service

bp = Blueprint("platform", __name__, url_prefix="/api/platform")


def _serialize_connection(conn) -> dict:
    return {
        "id": conn.id,
        "provider": conn.provider,
        "external_account_id": conn.external_account_id,
        "account_id": conn.account_id,
        "status": conn.status,
        "scopes": conn.scopes,
        "token_expires_at": conn.token_expires_at,
        "consent_expires_at": conn.consent_expires_at,
        "created_at": conn.created_at,
        "has_access_token": bool(conn.access_token_enc),
    }


def _serialize_txn(txn) -> dict:
    data = serialize_transaction(txn)
    data["external_id"] = txn.external_id or ""
    data["updated_at"] = txn.updated_at or ""
    return data


def _serialize_title(title) -> dict:
    data = serialize_title(title)
    data["updated_at"] = title.updated_at or ""
    return data


def _provider_name(env_key: str) -> str:
    return str(os.environ.get(env_key, "mock") or "mock").lower()


@bp.get("/status")
def platform_status():
    return jsonify({
        "open_finance_provider": _provider_name("MONEY99_OF_PROVIDER"),
        "pix_provider": _provider_name("MONEY99_PIX_PROVIDER"),
        "nfse_provider": _provider_name("MONEY99_NFSE_PROVIDER"),
        "pix_webhook_secret_configured": bool(
            os.environ.get("MONEY99_PIX_WEBHOOK_SECRET")
        ),
    })


# ---------- Open Finance ----------


@bp.get("/open-finance/connections")
def list_connections():
    repo = get_repo()
    return jsonify([
        _serialize_connection(c) for c in repo.list_open_finance_connections()
    ])


@bp.post("/open-finance/connections")
def create_connection():
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        created = of_service.create_connection(repo, payload)
    except LookupError as exc:
        return error(str(exc), 404)
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify(_serialize_connection(created)), 201


@bp.post("/open-finance/connections/<int:connection_id>/sync")
def sync_connection(connection_id: int):
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        result = of_service.sync_connection(
            repo,
            connection_id,
            start=str(payload.get("start") or "") or None,
            end=str(payload.get("end") or "") or None,
        )
    except LookupError as exc:
        return error(str(exc), 404)
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify(result)


@bp.delete("/open-finance/connections/<int:connection_id>")
def revoke_connection(connection_id: int):
    repo = get_repo()
    try:
        revoked = of_service.revoke_connection(repo, connection_id)
    except LookupError as exc:
        return error(str(exc), 404)
    return jsonify(_serialize_connection(revoked))


# ---------- Pix Cobrança + webhook ----------


@bp.post("/invoices/<int:invoice_id>/pix-charge")
def create_pix_charge(invoice_id: int):
    repo = get_repo()
    try:
        return jsonify(pix_charge.create_invoice_charge(repo, invoice_id))
    except LookupError as exc:
        return error(str(exc), 404)
    except (ValueError, TypeError) as exc:
        return error(str(exc))


def _webhook_authorized(raw_body: bytes) -> bool:
    secret = os.environ.get("MONEY99_PIX_WEBHOOK_SECRET", "")
    if secret:
        signature = request.headers.get("X-Money-Signature", "")
        expected = hmac.new(
            secret.encode("utf-8"), raw_body, hashlib.sha256
        ).hexdigest()
        return hmac.compare_digest(signature, expected)
    # Sem segredo configurado, só aceita com sessão autenticada (uso local).
    return session.get("user") is not None


@bp.post("/pix/webhook")
def pix_webhook():
    raw_body = request.get_data(cache=True) or b""
    if not _webhook_authorized(raw_body):
        return error("assinatura do webhook inválida", 401)
    try:
        payload = json.loads(raw_body.decode("utf-8") or "{}")
    except (ValueError, UnicodeDecodeError):
        return error("corpo do webhook inválido")
    if not isinstance(payload, dict):
        return error("corpo do webhook inválido")
    txid = str(payload.get("txid") or "").strip()
    # O webhook pode chegar sem sessão: resolve o perfil dono da fatura.
    unscoped = get_repo(None)
    profile_id = unscoped.find_invoice_profile_id_by_pix_txid(txid)
    repo = get_repo(profile_id) if profile_id is not None else unscoped
    try:
        result = pix_charge.handle_pix_webhook(repo, payload)
    except LookupError as exc:
        return error(str(exc), 404)
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify(result)


# ---------- NFS-e ----------


@bp.post("/invoices/<int:invoice_id>/nfse")
def emit_nfse(invoice_id: int):
    payload = request.get_json(silent=True) or {}
    repo = get_repo()
    try:
        result = nfse.emit_invoice_nfse(
            repo,
            invoice_id,
            description=str(payload.get("description") or ""),
            tax_code=str(payload.get("tax_code") or ""),
        )
    except LookupError as exc:
        return error(str(exc), 404)
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify(result)


@bp.get("/invoices/<int:invoice_id>/nfse.xml")
def nfse_xml_preview(invoice_id: int):
    repo = get_repo()
    try:
        invoice = repo.get_invoice(invoice_id)
        if invoice.favorecido_id is None:
            return error("fatura sem cliente para a NFS-e")
        favorecido = repo.get_favorecido(invoice.favorecido_id)
        if repo.profile_id is None:
            return error("nenhum perfil ativo")
        profile = repo.get_profile(repo.profile_id)
    except LookupError as exc:
        return error(str(exc), 404)
    content = nfse.build_rps_xml(
        invoice=invoice,
        favorecido=favorecido,
        profile=profile,
    )
    return Response(
        content.encode("utf-8"),
        mimetype="application/xml; charset=utf-8",
        headers={
            "Content-Disposition": (
                f'attachment; filename="nfse-rps-{invoice.id}.xml"'
            ),
        },
    )


# ---------- DDA (lote de linhas digitáveis) ----------


@bp.post("/dda/import")
def import_dda():
    payload = request.get_json(silent=True) or {}
    lines = payload.get("lines")
    if lines is None and payload.get("text"):
        lines = str(payload["text"]).splitlines()
    if not isinstance(lines, list):
        return error("lines deve ser uma lista de linhas digitáveis")
    repo = get_repo()
    account_id = payload.get("account_id")
    try:
        result = dda.import_dda_lines(
            repo,
            lines,
            account_id=int(account_id) if account_id not in (None, "") else None,
        )
    except LookupError as exc:
        return error(str(exc), 404)
    except (ValueError, TypeError) as exc:
        return error(str(exc))
    return jsonify(result)


# ---------- Sync incremental (manifesto) ----------


@bp.get("/sync/manifest")
def sync_manifest():
    repo = get_repo()
    since = str(request.args.get("since") or "")
    account_id = request.args.get("account_id", type=int)
    transactions = repo.list_updated_since(
        model=TransactionRow, since=since, account_id=account_id
    )
    titles = repo.list_updated_since(
        model=TitleRow, since=since, account_id=account_id
    )
    return jsonify({
        "since": since,
        "generated_at": datetime.now().strftime("%Y-%m-%d %H:%M:%S"),
        "transactions": [_serialize_txn(t) for t in transactions],
        "titles": [_serialize_title(t) for t in titles],
    })


# ---------- LGPD: exportar / apagar dados do perfil ----------


@bp.get("/lgpd/export")
def lgpd_export():
    from money99.api.accounts_bp import _serialize as serialize_account
    from money99.api.catalog_bp import _serialize as serialize_catalog
    from money99.api.categories_bp import _serialize as serialize_category
    from money99.api.favorecidos_bp import _serialize as serialize_favorecido
    from money99.api.profiles_bp import _serialize as serialize_profile
    from money99.api.time_entries_bp import _serialize as serialize_time_entry

    repo = get_repo()
    profile = None
    if repo.profile_id:
        profile = serialize_profile(repo.get_profile(repo.profile_id))
    data = {
        "exported_at": datetime.now().strftime("%Y-%m-%d %H:%M:%S"),
        "profile": profile,
        "accounts": [
            serialize_account(repo, a) for a in repo.list_accounts()
        ],
        "categories": [
            serialize_category(c) for c in repo.list_categories()
        ],
        "transactions": [
            _serialize_txn(t) for t in repo.list_transactions()
        ],
        "titles": [_serialize_title(t) for t in repo.list_titles()],
        "invoices": [
            serialize_invoice(repo, inv) for inv in repo.list_invoices()
        ],
        "favorecidos": [
            serialize_favorecido(f) for f in repo.list_favorecidos()
        ],
        "catalog_items": [
            serialize_catalog(i) for i in repo.list_catalog_items()
        ],
        "time_entries": [
            serialize_time_entry(e) for e in repo.list_time_entries()
        ],
        "open_finance_connections": [
            _serialize_connection(c)
            for c in repo.list_open_finance_connections()
        ],
    }
    body = json.dumps(data, ensure_ascii=False, indent=2)
    return Response(
        body.encode("utf-8"),
        mimetype="application/json; charset=utf-8",
        headers={
            "Content-Disposition": 'attachment; filename="money2026-lgpd-export.json"',
        },
    )


@bp.post("/lgpd/delete-profile-data")
def lgpd_delete_profile_data():
    payload = request.get_json(silent=True) or {}
    if str(payload.get("confirm", "")).strip().upper() != "APAGAR":
        return error('digite "APAGAR" para confirmar')
    repo = get_repo()
    try:
        counts = repo.delete_profile_data()
    except (ValueError, LookupError) as exc:
        return error(str(exc))
    # Recria as categorias padrão para o perfil seguir utilizável.
    if repo.profile_id:
        repo.seed_default_categories(repo.profile_id)
    return jsonify({"ok": True, "deleted": counts})
