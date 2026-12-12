"""Pix Cobrança (Fase 6): charge via PSP plugável + webhook de baixa.

Fase 1 (local): payload estático. Fase 6: provedor PSP real via HTTP quando
configurado (`MONEY99_PIX_PROVIDER=http`, base URL e token); o webhook
assinado (`X-Money-Signature` = HMAC-SHA256 do corpo) dá baixa no título
da fatura via `settle_title`, reaproveitando a baixa existente.
"""

from __future__ import annotations

import json
import os
import urllib.request

from money99.db.repository import Repository
from money99.domain.pix import build_pix_payload
from money99.domain.transaction import Transaction
from money99.services import invoicing
from money99.services import titles as titles_service


class MockPixProvider:
    name = "mock"

    def create_charge(self, *, txid: str, amount_cents: int, pix_key: str,
                      receiver_name: str = "", description: str = "") -> dict:
        return {
            "txid": txid,
            "status": "pending",
            "copia_cola": build_pix_payload(
                pix_key=pix_key,
                amount_cents=amount_cents,
                txid=txid,
                receiver_name=receiver_name,
            ),
        }


class HttpPixProvider:
    name = "http"

    def __init__(self, base_url: str, token: str, *, timeout: float = 30.0):
        self.base_url = str(base_url or "").rstrip("/")
        self.token = str(token or "")
        if not self.base_url or not self.token:
            raise ValueError("PSP Pix não configurado (base URL/token)")
        self.timeout = timeout

    def create_charge(self, *, txid: str, amount_cents: int, pix_key: str,
                      receiver_name: str = "", description: str = "") -> dict:
        amount = f"{amount_cents // 100}.{amount_cents % 100:02d}"
        body = json.dumps({
            "txid": txid,
            "valor": amount,
            "chave": pix_key,
            "descricao": description or "Fatura Money 2026",
        }).encode("utf-8")
        request = urllib.request.Request(
            f"{self.base_url}/charges",
            data=body,
            method="POST",
            headers={
                "Authorization": f"Bearer {self.token}",
                "Content-Type": "application/json",
                "Accept": "application/json",
            },
        )
        with urllib.request.urlopen(request, timeout=self.timeout) as response:
            raw = json.loads(response.read().decode("utf-8"))
        return {
            "txid": str(raw.get("txid") or txid),
            "status": str(raw.get("status") or "pending"),
            "copia_cola": str(raw.get("copiaCola") or raw.get("copia_cola") or ""),
        }


def get_pix_provider():
    if str(os.environ.get("MONEY99_PIX_PROVIDER", "mock")).lower() == "http":
        return HttpPixProvider(
            os.environ.get("MONEY99_PIX_PSP_BASE_URL", ""),
            os.environ.get("MONEY99_PIX_PSP_TOKEN", ""),
        )
    return MockPixProvider()


def _remaining_of_invoice_title(repo: Repository, invoice) -> int:
    title = invoicing.get_invoice_title(repo, invoice)
    if title is None:
        return invoice.total_amount
    return max(0, title.amount - max(0, title.paid_amount or 0))


def create_invoice_charge(repo: Repository, invoice_id: int, *, provider=None) -> dict:
    invoice = repo.get_invoice(invoice_id)
    title = invoicing.get_invoice_title(repo, invoice)
    if title is None:
        raise ValueError("emita a fatura antes de gerar a cobrança Pix")
    if not invoice.pix_key:
        raise ValueError("informe a chave Pix da fatura")
    remaining = _remaining_of_invoice_title(repo, invoice)
    if remaining <= 0:
        raise ValueError("fatura já está paga")
    txid = invoice.pix_txid or f"FATURA{invoice.id}"
    name = ""
    if repo.profile_id:
        profile = repo.get_profile(repo.profile_id)
        name = profile.trade_name or profile.legal_name or profile.name
    charge = (provider or get_pix_provider()).create_charge(
        txid=txid,
        amount_cents=remaining,
        pix_key=invoice.pix_key,
        receiver_name=name,
        description=f"Fatura #{invoice.id} Money 2026",
    )
    invoice.pix_txid = str(charge.get("txid") or txid)
    invoice.pix_status = str(charge.get("status") or "pending")
    repo.update_invoice(invoice)
    return {
        "invoice_id": invoice.id,
        "pix_txid": invoice.pix_txid,
        "pix_status": invoice.pix_status,
        "copia_cola": charge.get("copia_cola") or "",
        "amount_cents": remaining,
    }


def handle_pix_webhook(repo: Repository, payload: dict) -> dict:
    """Baixa automática: Pix confirmado → débito não; crédito na conta e settle."""
    txid = str(payload.get("txid") or "").strip()
    status = str(payload.get("status") or "").strip().lower()
    if not txid:
        raise ValueError("txid obrigatório no webhook")
    if status not in ("paid", "completed", "approved", "pago"):
        return {"ok": True, "ignored": True, "txid": txid}
    invoice = repo.get_invoice_by_pix_txid(txid)
    if invoice is None:
        raise LookupError(f"nenhuma fatura com Pix txid {txid}")
    title = invoicing.get_invoice_title(repo, invoice)
    if title is None:
        raise ValueError("fatura sem título vinculado")
    if title.status == "paid":
        invoice.pix_status = "paid"
        repo.update_invoice(invoice)
        return {"ok": True, "already_paid": True, "invoice_id": invoice.id}
    bank_account_id = payload.get("account_id") or invoice.account_id
    if bank_account_id in (None, ""):
        raise ValueError("informe a conta de destino do Pix (account_id)")
    bank = repo.get_account(int(bank_account_id))
    remaining = max(0, title.amount - max(0, title.paid_amount or 0))
    if remaining <= 0:
        invoice.pix_status = "paid"
        repo.update_invoice(invoice)
        return {"ok": True, "already_paid": True, "invoice_id": invoice.id}
    paid_date = str(payload.get("paid_date") or title.due_date or "")
    txn = repo.add_transaction(Transaction(
        date=paid_date,
        description=f"Pix fatura #{invoice.id} — {title.description}"[:240],
        account_id=bank.id,
        amount=remaining,
        category_id=title.category_id,
        cost_center_id=title.cost_center_id,
        notes=f"Baixa automática Pix {txid}",
    ))
    titles_service.settle_title(repo, title.id, txn.id)
    invoice.pix_status = "paid"
    repo.update_invoice(invoice)
    return {"ok": True, "invoice_id": invoice.id, "title_id": title.id}
