"""Sessão formal de conciliação bancária — puro domínio."""

from __future__ import annotations

from dataclasses import dataclass, field

from money99.domain.money import parse_iso_date


class ReconcileSessionStatus(str):
    OPEN = "open"
    CLOSED = "closed"


@dataclass
class ReconcileSession:
    account_id: int
    statement_date: str  # data do extrato (AAAA-MM-DD)
    statement_balance: int  # centavos, saldo segundo o banco
    status: str = ReconcileSessionStatus.OPEN
    created_at: str = ""
    closed_at: str = ""
    id: int | None = field(default=None, compare=False)

    def __post_init__(self) -> None:
        parse_iso_date(self.statement_date)
        if self.status not in (ReconcileSessionStatus.OPEN, ReconcileSessionStatus.CLOSED):
            raise ValueError("status de conciliação inválido")
        self.statement_balance = int(self.statement_balance)
