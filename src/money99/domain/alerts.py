"""Regras de alerta configuráveis (Advisor) — puro domínio."""

from __future__ import annotations

from dataclasses import dataclass, field


class AlertRuleType(str):
    PERCENT_BUDGET = "percent_budget"  # gasto da categoria >= limiar % do planejado
    MIN_BALANCE = "min_balance"  # saldo da conta abaixo do mínimo
    OVERDUE_TITLES = "overdue_titles"  # há títulos vencidos
    DUPLICATE_CHARGE = "duplicate_charge"  # pares prováveis de duplicidade


RULE_TYPES = (
    AlertRuleType.PERCENT_BUDGET,
    AlertRuleType.MIN_BALANCE,
    AlertRuleType.OVERDUE_TITLES,
    AlertRuleType.DUPLICATE_CHARGE,
)


@dataclass
class AlertRule:
    type: str  # percent_budget | min_balance | overdue_titles | duplicate_charge
    scope_type: str = "global"  # global | category | account
    scope_id: int | None = None
    threshold_pct: int = 80  # percent_budget
    min_balance_cents: int = 0  # min_balance
    active: bool = True
    id: int | None = field(default=None, compare=False)

    def __post_init__(self) -> None:
        if self.type not in RULE_TYPES:
            raise ValueError("tipo de alerta inválido")
        if self.scope_type not in ("global", "category", "account"):
            raise ValueError("escopo de alerta inválido")
        if self.scope_type == "global":
            self.scope_id = None
        elif self.scope_id is None:
            raise ValueError("regra com escopo exige categoria ou conta")
        self.threshold_pct = int(self.threshold_pct or 0)
        if not (1 <= self.threshold_pct <= 1000):
            raise ValueError("limiar percentual inválido (1–1000)")
        self.min_balance_cents = int(self.min_balance_cents or 0)
