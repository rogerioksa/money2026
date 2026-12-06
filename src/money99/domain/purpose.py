"""Propósito 90 dias — regras puras (sem Flask/SQLAlchemy).

Um ciclo começa em `start_date` e dura 90 dias corridos, inclusive o dia
inicial (`start_date + 89 dias`). Cada dia tem dois turnos de leitura:
`morning` (manhã) e `evening` (noite).
"""

from __future__ import annotations

from dataclasses import dataclass, field
from datetime import date, timedelta

CYCLE_DAYS = 90
SLOTS = ("morning", "evening")
SLOT_LABELS = {"morning": "manhã", "evening": "noite"}


def parse_iso(value: str) -> date:
    """Converte uma data ISO (AAAA-MM-DD) em `date`, validando o formato."""
    if not isinstance(value, str) or len(value) != 10:
        raise ValueError("data inválida (use AAAA-MM-DD)")
    return date.fromisoformat(value)


def cycle_end(start_date: str) -> str:
    """Data do 90º dia (inclusive)."""
    return (parse_iso(start_date) + timedelta(days=CYCLE_DAYS - 1)).isoformat()


def day_number(start_date: str, today: str) -> int:
    """Dia do ciclo (1..90). Retorna <= 0 antes do início e > 90 após o fim."""
    return (parse_iso(today) - parse_iso(start_date)).days + 1


def in_cycle(start_date: str, target: str) -> bool:
    return start_date <= target <= cycle_end(start_date)


def validate_slot(slot: str) -> str:
    if slot not in SLOTS:
        raise ValueError("turno inválido (use morning ou evening)")
    return slot


@dataclass
class PurposeCycle:
    text: str
    reason: str = ""
    start_date: str = ""
    id: int | None = field(default=None, compare=False)

    def __post_init__(self) -> None:
        self.text = str(self.text or "").strip()
        self.reason = str(self.reason or "").strip()
        if not self.text:
            raise ValueError("escreva seu propósito")
        if len(self.text) > 500:
            raise ValueError("o propósito deve ter no máximo 500 caracteres")
        if len(self.reason) > 500:
            raise ValueError("o porquê deve ter no máximo 500 caracteres")
        if not self.start_date:
            self.start_date = date.today().isoformat()
        parse_iso(self.start_date)


@dataclass
class PurposeCheckin:
    check_date: str
    slot: str
    cycle_id: int | None = None
    id: int | None = field(default=None, compare=False)

    def __post_init__(self) -> None:
        parse_iso(self.check_date)
        validate_slot(self.slot)


def summarize(start_date: str, checkins, today: str) -> dict:
    """Resumo do ciclo a partir dos check-ins `(data, turno)`.

    - `streak`: dias consecutivos com os dois turnos, terminando hoje (ou ontem
      quando o dia de hoje ainda não foi completado).
    - `complete_days`: dias com manhã e noite marcadas.
    - `checkins`: mapa `AAAA-MM-DD -> ["morning", "evening"]`.
    """
    start = parse_iso(start_date)
    today_d = parse_iso(today)
    end = start + timedelta(days=CYCLE_DAYS - 1)

    raw_day = (today_d - start).days + 1
    day = max(0, min(CYCLE_DAYS, raw_day))
    days_left = CYCLE_DAYS - day if day >= 1 else CYCLE_DAYS
    if raw_day > CYCLE_DAYS:
        days_left = 0

    checkins_map: dict[str, list[str]] = {}
    for check_date, slot in checkins:
        if slot not in SLOTS or check_date < start_date or check_date > end.isoformat():
            continue
        slots = checkins_map.setdefault(check_date, [])
        if slot not in slots:
            slots.append(slot)
    for slots in checkins_map.values():
        slots.sort(key=SLOTS.index)

    complete = {d for d, slots in checkins_map.items() if len(slots) == len(SLOTS)}
    complete_days = len(complete)
    total_checkins = sum(len(slots) for slots in checkins_map.values())

    cursor = today_d if today_d <= end else end
    if cursor.isoformat() not in complete:
        cursor -= timedelta(days=1)
    streak = 0
    while cursor >= start and cursor.isoformat() in complete:
        streak += 1
        cursor -= timedelta(days=1)

    return {
        "start_date": start_date,
        "end_date": end.isoformat(),
        "today": today,
        "day": day,
        "days_left": days_left,
        "completed": today_d > end,
        "complete_days": complete_days,
        "total_checkins": total_checkins,
        "streak": streak,
        "checkins": checkins_map,
        "today_slots": checkins_map.get(today, []),
        "cycle_days": CYCLE_DAYS,
        "slots": list(SLOTS),
    }
