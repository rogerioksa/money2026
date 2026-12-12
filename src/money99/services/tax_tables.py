"""Tabelas fiscais BR parametrizáveis (DAS-MEI e Carnê-Leão/IRPF mensal).

Valores em centavos. Tabelas oficiais conhecidas por ano; para anos sem
tabela própria usa-se a mais recente conhecida e sinaliza-se
`estimated=True` na resposta — nunca inventar alíquota silenciosamente.
Atualizar aqui quando sair a tabela do ano vigente.
"""

from __future__ import annotations

from decimal import ROUND_HALF_UP, Decimal

# Salário mínimo anual (centavos) — base do INSS do MEI (5%).
MINIMUM_WAGE_CENTS: dict[int, int] = {
    2024: 141_200,
    2025: 151_800,
}

# Componentes fixos do DAS-MEI (centavos): ICMS (comércio/indústria) e ISS (serviços).
DAS_ICMS_CENTS = 100
DAS_ISS_CENTS = 500


def das_mei(year: int, activities) -> dict:
    """DAS-MEI mensal estimado por atividade(s) do perfil.

    `activities` aceita itens comercio/industria/servicos (como no perfil MEI).
    """
    table_year = max((y for y in MINIMUM_WAGE_CENTS if y <= year), default=min(MINIMUM_WAGE_CENTS))
    estimated = table_year != year
    wage = MINIMUM_WAGE_CENTS[table_year]
    inss = int((Decimal(wage) * Decimal("0.05")).quantize(Decimal("1"), rounding=ROUND_HALF_UP))
    acts = {str(a).strip().lower() for a in (activities or [])}
    components = {"inss": inss}
    total = inss
    if acts & {"comercio", "industria"}:
        components["icms"] = DAS_ICMS_CENTS
        total += DAS_ICMS_CENTS
    if "servicos" in acts:
        components["iss"] = DAS_ISS_CENTS
        total += DAS_ISS_CENTS
    return {
        "year": year,
        "table_year": table_year,
        "estimated": estimated,
        "minimum_wage_cents": wage,
        "components_cents": components,
        "monthly_total_cents": total,
        "annual_estimate_cents": total * 12,
        "note": "Estimativa informativa; o valor oficial é emitido no PGMEI.",
    }


# Tabela progressiva mensal IRPF/Carnê-Leão 2024 (base em centavos):
# (limite superior da base, alíquota %, parcela a deduzir em centavos)
CARNA_LEAO_BRACKETS: dict[int, tuple[tuple[int, Decimal, int], ...]] = {
    2024: (
        (211_200, Decimal("0"), 0),
        (282_665, Decimal("7.5"), 15_840),
        (375_105, Decimal("15"), 37_040),
        (466_468, Decimal("22.5"), 65_173),
        (10**15, Decimal("27.5"), 88_496),
    ),
}


def carna_leao_brackets(year: int) -> tuple[int, bool, tuple]:
    table_year = max(
        (y for y in CARNA_LEAO_BRACKETS if y <= year),
        default=min(CARNA_LEAO_BRACKETS),
    )
    return table_year, table_year != year, CARNA_LEAO_BRACKETS[table_year]


def carna_leao_tax(taxable_cents: int, *, year: int) -> dict:
    """Imposto mensal estimado sobre a base tributável (após deduções)."""
    base = max(0, int(taxable_cents or 0))
    table_year, estimated, brackets = carna_leao_brackets(year)
    for limit, rate_pct, deduction in brackets:
        if base <= limit:
            tax = Decimal(base) * rate_pct / Decimal("100") - Decimal(deduction)
            return {
                "year": year,
                "table_year": table_year,
                "estimated": estimated,
                "taxable_cents": base,
                "rate_pct": str(rate_pct),
                "deduction_cents": deduction,
                "tax_cents": max(0, int(tax.quantize(Decimal("1"), rounding=ROUND_HALF_UP))),
            }
    raise AssertionError("faixa final da tabela deve ser aberta")  # pragma: no cover
