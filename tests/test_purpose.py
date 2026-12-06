"""Propósito 90 dias: regras puras do ciclo e dos check-ins."""

from __future__ import annotations

import pytest

from money99.domain.purpose import (
    PurposeCheckin,
    PurposeCycle,
    cycle_end,
    day_number,
    in_cycle,
    summarize,
    validate_slot,
)


def test_cycle_is_90_days_inclusive():
    assert cycle_end("2026-01-01") == "2026-03-31"
    assert day_number("2026-01-01", "2026-01-01") == 1
    assert day_number("2026-01-01", "2026-03-31") == 90
    assert day_number("2026-01-01", "2026-04-01") == 91
    assert in_cycle("2026-01-01", "2026-03-31")
    assert not in_cycle("2026-01-01", "2026-04-01")


def test_purpose_cycle_validates_text_and_start():
    with pytest.raises(ValueError):
        PurposeCycle(text="   ")
    with pytest.raises(ValueError):
        PurposeCycle(text="META", start_date="01/01/2026")

    cycle = PurposeCycle(text="  MEU PROPÓSITO  ", reason="  PORQUE  ")
    assert cycle.text == "MEU PROPÓSITO"
    assert cycle.reason == "PORQUE"
    assert len(cycle.start_date) == 10


def test_checkin_validates_slot_and_date():
    with pytest.raises(ValueError):
        validate_slot("afternoon")
    with pytest.raises(ValueError):
        PurposeCheckin(check_date="2026-01-01", slot="afternoon")
    with pytest.raises(ValueError):
        PurposeCheckin(check_date="01/01/2026", slot="morning")


def test_summary_counts_and_streak():
    start = "2026-01-01"
    checkins = [
        ("2026-01-01", "morning"),
        ("2026-01-01", "evening"),
        ("2026-01-02", "morning"),
        ("2026-01-02", "evening"),
        ("2026-01-03", "morning"),
    ]
    data = summarize(start, checkins, "2026-01-03")
    assert data["day"] == 3
    assert data["days_left"] == 87
    assert data["complete_days"] == 2
    assert data["total_checkins"] == 5
    assert data["streak"] == 2  # hoje incompleto: sequência termina ontem
    assert data["checkins"]["2026-01-03"] == ["morning"]
    assert data["today_slots"] == ["morning"]
    assert data["completed"] is False


def test_summary_ignores_out_of_cycle_checkins():
    data = summarize(
        "2026-01-01",
        [("2025-12-31", "morning"), ("2026-04-01", "evening")],
        "2026-01-01",
    )
    assert data["checkins"] == {}
    assert data["total_checkins"] == 0


def test_summary_marks_completed_cycle():
    start = "2026-01-01"
    checkins = [(start, "morning"), (start, "evening")]
    data = summarize(start, checkins, "2026-04-01")
    assert data["day"] == 90
    assert data["days_left"] == 0
    assert data["completed"] is True
    assert data["streak"] == 0
