"""Transações recorrentes agendadas (Bills & Deposits) — puro domínio."""

from __future__ import annotations

from dataclasses import dataclass, field

from money99.domain.money import parse_iso_date
from money99.domain.title import RECURRENCE_INTERVALS

FREQUENCIES = RECURRENCE_INTERVALS


@dataclass
class ScheduledTransaction:
    account_id: int
    amount: int  # centavos assinados (saída negativa)
    next_date: str  # ISO; próxima ocorrência ainda não gerada
    description: str = ""
    category_id: int | None = None
    cost_center_id: int | None = None
    frequency: str = "monthly"
    end_date: str = ""  # ISO ou "" = sem fim
    total_count: int = 0  # 0 = ilimitado
    generated_count: int = 0
    generate_as: str = "transaction"  # transaction | title
    anchor_date: str = ""  # primeira ocorrência (âncora do dia, ex.: 31)
    profile_id: int | None = None
    active: bool = True
    id: int | None = field(default=None, compare=False)

    def __post_init__(self) -> None:
        parse_iso_date(self.next_date)
        if not self.anchor_date:
            self.anchor_date = self.next_date
        else:
            parse_iso_date(self.anchor_date)
        if self.end_date:
            parse_iso_date(self.end_date)
        if self.amount == 0:
            raise ValueError("valor da recorrência não pode ser zero")
        if self.frequency not in FREQUENCIES:
            raise ValueError("frequência inválida")
        if self.generate_as not in ("transaction", "title"):
            raise ValueError("gerar como inválido (transaction|title)")
        self.total_count = int(self.total_count or 0)
        self.generated_count = int(self.generated_count or 0)
        if self.total_count < 0 or self.generated_count < 0:
            raise ValueError("contagens não podem ser negativas")
        if self.end_date and self.next_date > self.end_date and self.generated_count == 0:
            raise ValueError("próxima data posterior ao fim da recorrência")

    def has_remaining(self) -> bool:
        if not self.active:
            return False
        if self.end_date and self.next_date > self.end_date:
            return False
        return self.total_count == 0 or self.generated_count < self.total_count
