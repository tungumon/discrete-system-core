"""End-to-End Example 9: Contact Center with Shift Schedule & Caller Abandonment.

Models a customer support call center using `des_framework` and `des_manufacturing`:
- Incoming calls wait in a `Queue` with a zero-polling queue timeout; callers who
  wait longer than 30 ticks abandon via the queue's `timeout` exception port.
- Agent desk `Processor` (capacity 2) governed by a recurring `ShiftWorkforce`
  schedule (shift, lunch break) anchored to a calendar.
"""

from __future__ import annotations

from typing import Any

from des_framework import CalendarAnchor, Duration, Model, Processor, Queue, Sink, Source
from des_manufacturing import ShiftWorkforce


def build_model() -> Model:
    workforce = ShiftWorkforce(
        "agents",
        operators=2,
        shift_start_minute=8 * 60,
        shift_end_minute=20 * 60,
        break_start_minute=12 * 60,
        break_end_minute=13 * 60,
    )

    m = Model("contact_center", calendar_anchor=CalendarAnchor("2026-01-05T08:00:00Z", "minute"))
    workforce.register(m)

    m.add(Source("calls", entity_type="Call", interarrival=Duration(4), max_entities=20))
    m.add(Queue("hold_q", timeout=Duration(30)))
    m.add(Processor("agent_desk", capacity=2, duration=Duration(12), schedule=workforce.schedule.id))
    m.add(Sink("resolved"))
    m.add(Sink("abandoned"))

    m.connect("calls", "out", "hold_q", "in")
    m.connect("hold_q", "out", "agent_desk", "in")
    m.connect("hold_q", "timeout", "abandoned", "in")
    m.connect("agent_desk", "out", "resolved", "in")
    return m


def run_example(stop_tick: int = 400, seed: int = 5) -> dict[str, Any]:
    sim = build_model().build().run(until=stop_tick, seed=seed)
    return {
        "resolved": sim.sink_count("resolved") or 0,
        "abandoned": sim.sink_count("abandoned") or 0,
        "polling_events": sim.polling_events_count(),
        "kpis": sim.all_kpis(),
    }


if __name__ == "__main__":
    summary = run_example()
    print(
        f"Contact Center -> resolved={summary['resolved']}, abandoned={summary['abandoned']}, "
        f"polling_events={summary['polling_events']}"
    )
