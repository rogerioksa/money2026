"""Simulador de dívidas — puro domínio (sem persistência).

 suporta SAC e Price para uma dívida e quitação acelerada multi-dívidas
(avalanche = maior taxa primeiro; bola de neve = menor saldo primeiro).
Valores monetários em centavos inteiros; taxas como Decimal em % ao mês.
Juros mensais são arredondados HALF_UP para centavos inteiros.
"""

from __future__ import annotations

from dataclasses import dataclass
from decimal import ROUND_HALF_UP, Decimal, InvalidOperation

MAX_MONTHS = 600


def _rate(value) -> Decimal:
    if isinstance(value, float):
        raise ValueError("taxa deve ser decimal exato, nunca float")
    try:
        rate = Decimal(str(value))
    except (InvalidOperation, ValueError):
        raise ValueError("taxa inválida") from None
    if rate < 0:
        raise ValueError("taxa não pode ser negativa")
    return rate


def _round_cents(value: Decimal) -> int:
    return int(value.quantize(Decimal("1"), rounding=ROUND_HALF_UP))


@dataclass
class LoanTerms:
    principal_cents: int
    monthly_rate_pct: Decimal | str = "0"
    months: int = 12

    def __post_init__(self) -> None:
        self.principal_cents = int(self.principal_cents or 0)
        if self.principal_cents <= 0:
            raise ValueError("principal deve ser positivo")
        self.months = int(self.months or 0)
        if not (1 <= self.months <= MAX_MONTHS):
            raise ValueError("prazo inválido")
        self.monthly_rate_pct = _rate(self.monthly_rate_pct)

    @property
    def monthly_rate(self) -> Decimal:
        return self.monthly_rate_pct / Decimal("100")


def price_payment_cents(principal_cents: int, monthly_rate: Decimal, months: int) -> int:
    """Parcela fixa Price (centavos inteiros, HALF_UP)."""
    if monthly_rate == 0:
        return _round_cents(Decimal(principal_cents) / Decimal(months))
    factor = (Decimal(1) + monthly_rate) ** months
    payment = Decimal(principal_cents) * monthly_rate * factor / (factor - Decimal(1))
    return _round_cents(payment)


def loan_schedule(system: str, terms: LoanTerms) -> list[dict]:
    """Tabela de amortização SAC ou Price (só simulação, sem persistir)."""
    system = str(system or "").lower()
    if system not in ("sac", "price"):
        raise ValueError("sistema inválido (sac|price)")
    rate = terms.monthly_rate
    if system == "price":
        fixed_payment = price_payment_cents(terms.principal_cents, rate, terms.months)
    balance = terms.principal_cents
    rows: list[dict] = []
    for month in range(1, terms.months + 1):
        interest = _round_cents(Decimal(balance) * rate)
        if system == "sac":
            amortization = terms.principal_cents // terms.months
            if month == terms.months:
                amortization = balance
            payment = amortization + interest
        else:
            payment = fixed_payment if month < terms.months else balance + interest
            amortization = payment - interest
        balance -= amortization
        rows.append({
            "month": month,
            "payment": payment,
            "interest": interest,
            "amortization": amortization,
            "balance": max(0, balance),
        })
    return rows


def loan_summary(system: str, terms: LoanTerms) -> dict:
    rows = loan_schedule(system, terms)
    return {
        "system": str(system).lower(),
        "months": terms.months,
        "first_payment": rows[0]["payment"] if rows else 0,
        "last_payment": rows[-1]["payment"] if rows else 0,
        "total_interest": sum(r["interest"] for r in rows),
        "total_paid": sum(r["payment"] for r in rows),
        "schedule": rows,
    }


@dataclass
class DebtInput:
    name: str
    balance_cents: int
    monthly_rate_pct: Decimal | str = "0"
    min_payment_cents: int = 0

    def __post_init__(self) -> None:
        if not self.name.strip():
            raise ValueError("nome da dívida é obrigatório")
        self.balance_cents = int(self.balance_cents or 0)
        if self.balance_cents < 0:
            raise ValueError("saldo da dívida não pode ser negativo")
        self.monthly_rate_pct = _rate(self.monthly_rate_pct)
        self.min_payment_cents = int(self.min_payment_cents or 0)
        if self.min_payment_cents < 0:
            raise ValueError("pagamento mínimo não pode ser negativo")

    @property
    def monthly_rate(self) -> Decimal:
        return self.monthly_rate_pct / Decimal("100")


@dataclass
class _DebtState:
    debt: DebtInput
    balance: int
    payoff_month: int | None = None
    interest_total: int = 0


def _run_payoff(debts: list[DebtInput], extra_cents: int, strategy: str) -> tuple[dict, int]:
    states = [_DebtState(debt=d, balance=d.balance_cents) for d in debts]
    total_interest = 0
    month = 0
    while any(s.balance > 0 for s in states):
        month += 1
        if month > MAX_MONTHS:
            raise ValueError(
                "pagamentos não cobrem os juros ou prazo de simulação excedido"
            )
        pool = extra_cents
        active = [s for s in states if s.balance > 0]
        for state in active:
            interest = _round_cents(Decimal(state.balance) * state.debt.monthly_rate)
            state.balance += interest
            state.interest_total += interest
            total_interest += interest
        # Reavalia quem continua devendo após os juros do mês.
        active = [s for s in states if s.balance > 0]
        for state in active:
            pay = min(state.balance, state.debt.min_payment_cents)
            state.balance -= pay
            pool += state.debt.min_payment_cents - pay  # mínimo não usado (quitada)
        active = [s for s in states if s.balance > 0]
        if strategy == "avalanche":
            active.sort(key=lambda s: s.debt.monthly_rate, reverse=True)
        else:  # snowball
            active.sort(key=lambda s: s.balance)
        for state in active:
            if pool <= 0:
                break
            pay = min(state.balance, pool)
            state.balance -= pay
            pool -= pay
        for state in states:
            if state.balance == 0 and state.payoff_month is None and state.debt.balance_cents > 0:
                state.payoff_month = month
    summary = {
        "strategy": strategy,
        "months": month,
        "total_interest": total_interest,
        "debts": [
            {
                "name": s.debt.name,
                "payoff_month": s.payoff_month,
                "interest": s.interest_total,
            }
            for s in states
        ],
    }
    return summary, total_interest


def simulate_payoff(
    debts: list[DebtInput], *, extra_monthly_cents: int = 0, strategy: str = "avalanche"
) -> dict:
    """Quitação acelerada multi-dívidas vs. pagar só o mínimo."""
    strategy = str(strategy or "avalanche").lower()
    if strategy not in ("avalanche", "snowball"):
        raise ValueError("estratégia inválida (avalanche|snowball)")
    if not debts:
        raise ValueError("informe ao menos uma dívida")
    extra = int(extra_monthly_cents or 0)
    if extra < 0:
        raise ValueError("aporte extra não pode ser negativo")
    baseline, baseline_interest = _run_payoff(debts, 0, strategy)
    summary, interest = _run_payoff(debts, extra, strategy)
    summary["baseline_months"] = baseline["months"]
    summary["baseline_interest"] = baseline_interest
    summary["interest_saved"] = max(0, baseline_interest - interest)
    summary["months_saved"] = max(0, baseline["months"] - summary["months"])
    summary["extra_monthly_cents"] = extra
    return summary
