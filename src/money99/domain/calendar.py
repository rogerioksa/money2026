"""Calendário de dias úteis bancários (Brasil) — puro domínio.

Feriados nacionais fixos + variáveis computáveis (Páscoa, Carnaval,
Corpus Christi). Não inclui feriados estaduais/municipais nem ponto
facultativo facultativo; ajuste futuro pode vir de configuração do usuário.
"""

from __future__ import annotations

from datetime import date, timedelta

_FIXED_HOLIDAYS = {
    (1, 1),    # Confraternização Universal
    (4, 21),   # Tiradentes
    (5, 1),    # Dia do Trabalho
    (9, 7),    # Independência
    (10, 12),  # Nossa Senhora Aparecida
    (11, 2),   # Finados
    (11, 15),  # Proclamação da República
    (11, 20),  # Consciência Negra (nacional desde 2024)
    (12, 25),  # Natal
}


def easter_sunday(year: int) -> date:
    """Domingo de Páscoa pelo algoritmo gregoriano (Anonymous)."""
    a = year % 19
    b, c = divmod(year, 100)
    d, e = divmod(b, 4)
    f = (b + 8) // 25
    g = (b - f + 1) // 3
    h = (19 * a + b - d - g + 15) % 30
    i, k = divmod(c, 4)
    weekday = (32 + 2 * e + 2 * i - h - k) % 7
    correction = (a + 11 * h + 22 * weekday) // 451
    month = (h + weekday - 7 * correction + 114) // 31
    day = ((h + weekday - 7 * correction + 114) % 31) + 1
    return date(year, month, day)


def national_holidays(year: int) -> set[date]:
    easter = easter_sunday(year)
    holidays = {date(year, month, day) for month, day in _FIXED_HOLIDAYS}
    holidays.add(easter - timedelta(days=48))  # Segunda-feira de Carnaval
    holidays.add(easter - timedelta(days=47))  # Terça-feira de Carnaval
    holidays.add(easter - timedelta(days=2))   # Sexta-feira Santa
    holidays.add(easter + timedelta(days=60))  # Corpus Christi
    return holidays


def is_business_day(value: date, holidays: set[date] | None = None) -> bool:
    """Dia útil bancário: seg–sex, exceto feriado nacional."""
    if value.weekday() >= 5:
        return False
    return value not in (holidays if holidays is not None else national_holidays(value.year))


def next_business_day(value: date, holidays: set[date] | None = None) -> date:
    """Primeiro dia útil bancário a partir de `value` (inclusive)."""
    current = value
    known = holidays
    while not is_business_day(current, known):
        current += timedelta(days=1)
        if (
            known is not None
            and current.year != value.year
            and current.month == 1
            and current.day == 1
        ):
            known = national_holidays(current.year)
    return current
