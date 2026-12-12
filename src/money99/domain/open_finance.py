"""Conexão Open Finance — puro domínio (tokens vivem no cofre, não aqui)."""

from __future__ import annotations

from dataclasses import dataclass, field


@dataclass
class OpenFinanceConnection:
    account_id: int
    provider: str = "mock"  # mock | http (agregador plugável)
    external_account_id: str = ""
    status: str = "active"  # active | revoked | expired
    scopes: str = "accounts,transactions"
    access_token_enc: str = ""  # cifrado pelo cofre (services/vault)
    refresh_token_enc: str = ""
    token_expires_at: str = ""
    consent_expires_at: str = ""
    created_at: str = ""
    id: int | None = field(default=None, compare=False)

    def __post_init__(self) -> None:
        if self.status not in ("active", "revoked", "expired"):
            raise ValueError("status de conexão inválido")
        if not str(self.provider or "").strip():
            raise ValueError("provedor é obrigatório")
