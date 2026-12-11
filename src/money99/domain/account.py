"""Contas financeiras (puro domínio)."""

from __future__ import annotations

from dataclasses import dataclass, field
from decimal import Decimal, InvalidOperation
from enum import StrEnum


class AccountType(StrEnum):
    BANK = "bank"
    CREDIT = "credit"
    CASH = "cash"
    ASSET = "asset"
    INVESTMENT = "investment"
    SAVINGS = "savings"
    WALLET = "wallet"
    LOAN = "loan"


@dataclass
class Account:
    name: str
    type: AccountType
    initial_balance: int = 0  # centavos
    active: bool = True
    credit_limit: int = 0  # centavos; 0 = sem limite informado
    closing_day: int | None = None  # cartão: dia de fechamento (1–31)
    due_day: int | None = None  # cartão: dia de vencimento (1–31)
    loan_monthly_rate: Decimal = Decimal("0")  # empréstimo: taxa % a.m. (texto exato)
    loan_min_payment: int = 0  # empréstimo: parcela mínima (centavos)
    id: int | None = field(default=None, compare=False)

    def __post_init__(self) -> None:
        if not self.name.strip():
            raise ValueError("nome da conta é obrigatório")
        self.type = AccountType(self.type)
        if self.credit_limit is None:
            self.credit_limit = 0
        if self.credit_limit < 0:
            raise ValueError("limite de crédito não pode ser negativo")
        for label, day in (("fechamento", self.closing_day), ("vencimento", self.due_day)):
            if day is not None and not (1 <= int(day) <= 31):
                raise ValueError(f"dia de {label} inválido")
        if self.closing_day is not None:
            self.closing_day = int(self.closing_day)
        if self.due_day is not None:
            self.due_day = int(self.due_day)
        if isinstance(self.loan_monthly_rate, float):
            raise ValueError("taxa do empréstimo deve ser decimal exato, nunca float")
        try:
            self.loan_monthly_rate = Decimal(str(self.loan_monthly_rate))
        except (InvalidOperation, ValueError):
            raise ValueError("taxa do empréstimo inválida") from None
        if self.loan_monthly_rate < 0:
            raise ValueError("taxa do empréstimo não pode ser negativa")
        self.loan_min_payment = int(self.loan_min_payment or 0)
        if self.loan_min_payment < 0:
            raise ValueError("parcela mínima não pode ser negativa")
