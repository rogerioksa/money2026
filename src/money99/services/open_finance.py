"""Open Finance (Fase 6): adapter plugável + sync idempotente.

O provedor real é configurável por ambiente (`MONEY99_OF_PROVIDER=http` +
`MONEY99_OF_BASE_URL`); sem credenciais, o provedor `mock` determinístico
serve para homologação local. Tokens ficam cifrados no cofre
(`services/vault.py`) e nunca são serializados pela API.
"""

from __future__ import annotations

import json
import os
import urllib.parse
import urllib.request
from dataclasses import dataclass
from datetime import date, timedelta
from decimal import Decimal

from money99.db.repository import Repository
from money99.domain.open_finance import OpenFinanceConnection
from money99.domain.transaction import Transaction
from money99.services import vault


@dataclass
class ExternalTransaction:
    external_id: str
    date: str
    amount_cents: int
    description: str = ""


class MockOpenFinanceProvider:
    """Provedor simulado determinístico para homologação local."""

    name = "mock"

    def fetch_transactions(
        self, external_account_id: str, access_token: str, start: str, end: str
    ) -> list[ExternalTransaction]:
        end_date = date.fromisoformat(end)
        items = []
        samples = [
            (2, -5000, "COMPRA SIMULADA 1"),
            (1, 50000, "PIX RECEBIDO SIMULADO"),
            (0, -12000, "CONTA SIMULADA"),
        ]
        for days_ago, amount, description in samples:
            day = (end_date - timedelta(days=days_ago)).isoformat()
            if day < start:
                continue
            items.append(ExternalTransaction(
                external_id=f"mock-{external_account_id}-{day}-{amount}",
                date=day,
                amount_cents=amount,
                description=description,
            ))
        return items


class HttpOpenFinanceProvider:
    """Adapter HTTP genérico para agregador homologado (contrato da casa).

    Espera `GET {base}/accounts/{id}/transactions?dataInicial&dataFinal`
    com `Authorization: Bearer <token>` devolvendo lista de objetos com
    id/date/amount(cents ou decimal)/description em chaves flexíveis.
    """

    name = "http"

    def __init__(self, base_url: str, *, timeout: float = 30.0):
        self.base_url = str(base_url or "").rstrip("/")
        if not self.base_url:
            raise ValueError("MONEY99_OF_BASE_URL não configurada")
        self.timeout = timeout

    def fetch_transactions(
        self, external_account_id: str, access_token: str, start: str, end: str
    ) -> list[ExternalTransaction]:
        query = urllib.parse.urlencode({"dataInicial": start, "dataFinal": end})
        account_path = urllib.parse.quote(external_account_id)
        url = f"{self.base_url}/accounts/{account_path}/transactions?{query}"
        request = urllib.request.Request(
            url,
            headers={
                "Authorization": f"Bearer {access_token}",
                "Accept": "application/json",
                "User-Agent": "Money2026-OpenFinance",
            },
        )
        with urllib.request.urlopen(request, timeout=self.timeout) as response:
            raw = json.loads(response.read().decode("utf-8"))
        items = raw if isinstance(raw, list) else raw.get("transactions") or raw.get("items") or []
        result: list[ExternalTransaction] = []
        for item in items:
            if not isinstance(item, dict):
                continue
            amount_raw = item.get("amount_cents", item.get("amount", item.get("valor")))
            if amount_raw is None:
                continue
            if "amount_cents" in item:
                amount_cents = int(amount_raw)
            else:
                amount_cents = int(
                    (Decimal(str(amount_raw)) * 100).quantize(Decimal("1"))
                )
            result.append(ExternalTransaction(
                external_id=str(item.get("id") or item.get("external_id") or ""),
                date=str(item.get("date") or item.get("data") or "")[:10],
                amount_cents=amount_cents,
                description=str(item.get("description") or item.get("historico") or ""),
            ))
        return result


def get_provider(name: str | None = None):
    provider_name = str(name or os.environ.get("MONEY99_OF_PROVIDER", "mock")).lower()
    if provider_name == "http":
        return HttpOpenFinanceProvider(os.environ.get("MONEY99_OF_BASE_URL", ""))
    if provider_name == "mock":
        return MockOpenFinanceProvider()
    raise ValueError(f"provedor Open Finance inválido: {provider_name}")


def create_connection(repo: Repository, payload: dict) -> OpenFinanceConnection:
    account_id = int(payload.get("account_id") or 0)
    repo.get_account(account_id)
    provider_name = str(payload.get("provider") or "mock").lower()
    get_provider(provider_name)  # valida configuração conhecida
    access = str(payload.get("access_token") or "mock-token")
    refresh = str(payload.get("refresh_token") or "")
    return repo.add_open_finance_connection(OpenFinanceConnection(
        provider=provider_name,
        external_account_id=str(payload.get("external_account_id") or "").strip(),
        account_id=account_id,
        status="active",
        scopes=str(payload.get("scopes") or "accounts,transactions"),
        access_token_enc=vault.encrypt_token(access),
        refresh_token_enc=vault.encrypt_token(refresh) if refresh else "",
        token_expires_at=str(payload.get("token_expires_at") or ""),
        consent_expires_at=str(payload.get("consent_expires_at") or ""),
    ))


def revoke_connection(repo: Repository, connection_id: int) -> OpenFinanceConnection:
    connection = repo.get_open_finance_connection(connection_id)
    connection.status = "revoked"
    connection.access_token_enc = ""
    connection.refresh_token_enc = ""
    return repo.update_open_finance_connection(connection)


def sync_connection(
    repo: Repository,
    connection_id: int,
    *,
    start: str | None = None,
    end: str | None = None,
    provider=None,
) -> dict:
    connection = repo.get_open_finance_connection(connection_id)
    if connection.status != "active":
        raise ValueError("conexão Open Finance não está ativa")
    end_date = end or date.today().isoformat()
    start_date = start or (date.fromisoformat(end_date) - timedelta(days=90)).isoformat()
    token = vault.decrypt_token(connection.access_token_enc) if connection.access_token_enc else ""
    active_provider = provider or get_provider(connection.provider)
    fetched = active_provider.fetch_transactions(
        connection.external_account_id, token, start_date, end_date
    )
    imported = 0
    skipped = 0
    for item in fetched:
        if item.external_id and repo.get_transaction_by_external_id(
            connection.account_id, item.external_id
        ) is not None:
            skipped += 1
            continue
        link = repo.suggest_link(item.description)
        repo.add_transaction(Transaction(
            date=item.date,
            description=item.description or "Lançamento Open Finance",
            account_id=connection.account_id,
            amount=item.amount_cents,
            category_id=link.get("category_id"),
            cost_center_id=link.get("cost_center_id"),
            external_id=item.external_id or "",
        ))
        imported += 1
    return {
        "connection_id": connection.id,
        "fetched": len(fetched),
        "imported": imported,
        "skipped_duplicates": skipped,
    }
