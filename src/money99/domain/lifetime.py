"""Planejador de longo prazo (Lifetime/FIRE) — puro domínio, sem persistência.

Trabalha em valores reais (poder de compra de hoje): a renda cresce pela
taxa real de crescimento, o patrimônio rende pelo retorno real esperado e
a inflação só converte o valor real em nominal para exibição. Dinheiro em
centavos inteiros; taxas como Decimal em % ao ano.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from decimal import ROUND_HALF_UP, Decimal


def _pct(value) -> Decimal:
    if isinstance(value, float):
        raise ValueError("taxa deve ser decimal exato, nunca float")
    return Decimal(str(value))


def _round_cents(value: Decimal) -> int:
    return int(value.quantize(Decimal("1"), rounding=ROUND_HALF_UP))


@dataclass
class LifetimeGoal:
    name: str
    target_cents: int  # em valores de hoje (reais)
    target_year: int

    def __post_init__(self) -> None:
        if not str(self.name or "").strip():
            raise ValueError("nome da meta é obrigatório")
        self.target_cents = int(self.target_cents or 0)
        if self.target_cents <= 0:
            raise ValueError("valor da meta deve ser positivo")
        self.target_year = int(self.target_year)


@dataclass
class LifetimeAssumptions:
    current_age: int
    retirement_age: int
    monthly_income_cents: int = 0
    monthly_expense_cents: int = 0
    current_wealth_cents: int = 0
    inflation_pct: object = "4.5"  # IPCA projetada (% a.a.)
    real_return_pct: object = "6"  # retorno real esperado (% a.a.)
    income_growth_pct: object = "0"  # crescimento real da renda (% a.a.)
    goals: list[LifetimeGoal] = field(default_factory=list)

    def __post_init__(self) -> None:
        self.current_age = int(self.current_age or 0)
        self.retirement_age = int(self.retirement_age or 0)
        if self.current_age <= 0 or self.current_age > 110:
            raise ValueError("idade atual inválida")
        if self.retirement_age < self.current_age or self.retirement_age > 110:
            raise ValueError("idade de aposentadoria inválida")
        self.monthly_income_cents = int(self.monthly_income_cents or 0)
        self.monthly_expense_cents = int(self.monthly_expense_cents or 0)
        if self.monthly_income_cents < 0 or self.monthly_expense_cents < 0:
            raise ValueError("renda e gastos não podem ser negativos")
        self.current_wealth_cents = int(self.current_wealth_cents or 0)
        self.inflation_pct = _pct(self.inflation_pct)
        self.real_return_pct = _pct(self.real_return_pct)
        self.income_growth_pct = _pct(self.income_growth_pct)
        if self.real_return_pct < -100 or self.inflation_pct < 0:
            raise ValueError("taxas inválidas")


def project_lifetime(assumptions: LifetimeAssumptions, *, current_year: int) -> dict:
    """Projeta ano a ano até a maior idade entre aposentadoria e metas."""
    goal_ages = [
        goal.target_year - current_year + assumptions.current_age
        for goal in assumptions.goals
    ]
    end_age = max([assumptions.retirement_age, *goal_ages, assumptions.current_age])
    end_age = min(end_age, 110)

    real_return = assumptions.real_return_pct / Decimal("100")
    growth = assumptions.income_growth_pct / Decimal("100")
    inflation = assumptions.inflation_pct / Decimal("100")

    wealth = Decimal(assumptions.current_wealth_cents)
    base_income = Decimal(assumptions.monthly_income_cents * 12)
    annual_expense = Decimal(assumptions.monthly_expense_cents * 12)

    rows: list[dict] = []
    for step in range(0, end_age - assumptions.current_age + 1):
        age = assumptions.current_age + step
        income = base_income * ((Decimal("1") + growth) ** step)
        nominal_factor = (Decimal("1") + inflation) ** step
        rows.append({
            "age": age,
            "year": current_year + step,
            "wealth_real_cents": _round_cents(wealth),
            "wealth_nominal_cents": _round_cents(wealth * nominal_factor),
            "income_real_cents": _round_cents(income),
            "expense_real_cents": _round_cents(annual_expense),
            "surplus_real_cents": _round_cents(income - annual_expense),
        })
        # Avança um ano: retorno sobre o saldo + superávit do ano.
        wealth = wealth * (Decimal("1") + real_return) + (income - annual_expense)

    def wealth_at(age: int) -> int:
        for row in rows:
            if row["age"] == age:
                return row["wealth_real_cents"]
        return rows[-1]["wealth_real_cents"] if rows else 0

    retirement_wealth = wealth_at(assumptions.retirement_age)
    annual_expense_cents = assumptions.monthly_expense_cents * 12
    coverage_years = (
        round(retirement_wealth / annual_expense_cents, 1)
        if annual_expense_cents > 0
        else None
    )

    goals_out = []
    for goal in assumptions.goals:
        reached = next(
            (row for row in rows if row["wealth_real_cents"] >= goal.target_cents),
            None,
        )
        goals_out.append({
            "name": goal.name,
            "target_cents": goal.target_cents,
            "target_year": goal.target_year,
            "reached": reached is not None,
            "year_reached": reached["year"] if reached else None,
            "age_reached": reached["age"] if reached else None,
        })

    return {
        "current_year": current_year,
        "end_age": end_age,
        "retirement_age": assumptions.retirement_age,
        "wealth_at_retirement_real_cents": retirement_wealth,
        "retirement_coverage_years": coverage_years,
        "goals": goals_out,
        "rows": rows,
    }
