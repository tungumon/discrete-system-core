"""End-to-End Example 1: EV Battery Pack Takt Assembly Factory.

Models a multi-stage manufacturing plant using `des_manufacturing`:
- Cell-module pre-assembly across 3 parallel workstation lanes (`ParallelStation`).
- A 3-station pulsed `TaktLine` in `push_through` mode with a PERT `TaskGraph`
  (hard precedence + geometric access-lock with teardown penalty) and an
  `EndOfLineReworkBay` hospital bay.
- Final `QualityGate` separating shipped packs from rework, all governed by a
  recurring `ShiftWorkforce` schedule.
"""

from __future__ import annotations

from typing import Any

from des_framework import CalendarAnchor, Duration, Model, Sink, Source
from des_manufacturing import (
    CarryoverPolicy,
    EndOfLineReworkBay,
    ParallelStation,
    QualityGate,
    ShiftWorkforce,
    TaktLine,
    TaskGraph,
    ViolationPolicy,
)


def build_model() -> Model:
    workforce = ShiftWorkforce(
        "assembly_shift",
        operators=6,
        shift_start_minute=8 * 60,
        shift_end_minute=16 * 60,
        break_start_minute=12 * 60,
        break_end_minute=12 * 60 + 30,
    )

    cell_prep = ParallelStation(
        "CellPrep",
        lanes=3,
        duration=Duration(18),
        queue_capacity=20,
        schedule=workforce.schedule.id,
    )

    # PERT task graph:
    # - s1: install_bms (12 min) -> must finish before seal_enclosure (hard precedence)
    # - s2: wire_harness (14 min) -> exceeds 10-min takt, travels to EOL rework bay
    # - s3: seal_enclosure (8 min) -> closing the enclosure before wire_harness incurs
    #       a 5-min teardown penalty at the EOL rework bay.
    graph = (
        TaskGraph()
        .task("install_bms", station="s1", duration=Duration(8), can_do_at_eol=True)
        .task("wire_harness", station="s2", duration=Duration(14), can_do_at_eol=True)
        .task("seal_enclosure", station="s3", duration=Duration(8), can_do_at_eol=True)
        .hard_precedence("install_bms", "seal_enclosure")
        .blocks_access(
            "seal_enclosure",
            "wire_harness",
            on_violation=ViolationPolicy.teardown_penalty(Duration(5)),
        )
    )

    takt_line = TaktLine(
        "EvPackLine",
        takt_time=10,
        stations=["s1", "s2", "s3"],
        mode="push_through",
        carryover=CarryoverPolicy.END_OF_LINE_ONLY,
        task_graph=graph,
        eol_rework=EndOfLineReworkBay(capacity=2),
        exception_port=True,
    )

    final_qc = QualityGate("FinalQC", defect_prob=0.15, inspection_duration=Duration(4))

    m = Model(
        "ev_battery_takt_factory",
        calendar_anchor=CalendarAnchor("2026-01-05T08:00:00Z", "minute"),
    )
    workforce.register(m)

    m.add(Source("cell_arrivals", entity_type="BatteryPack", interarrival=Duration(10), max_entities=8))
    m.add(cell_prep.instantiate("cell_prep"))
    m.add(takt_line.instantiate("takt"))
    m.add(final_qc.instantiate("qc"))
    m.add(Sink("shipped"))
    m.add(Sink("rework"))
    m.add(Sink("scrap"))

    m.connect("cell_arrivals", "out", "cell_prep", "in")
    m.connect("cell_prep", "out", "takt", "in")
    m.connect("takt", "out", "qc", "in")
    m.connect("takt", "exception", "scrap", "in")
    m.connect("qc", "pass", "shipped", "in")
    m.connect("qc", "rework", "rework", "in")
    return m


def run_example(stop_tick: int = 400, seed: int = 42) -> dict[str, Any]:
    sim = build_model().build().run(until=stop_tick, seed=seed)
    return {
        "shipped": sim.sink_count("shipped") or 0,
        "rework": sim.sink_count("rework") or 0,
        "scrap": sim.sink_count("scrap") or 0,
        "polling_events": sim.polling_events_count(),
        "kpis": sim.all_kpis(),
    }


if __name__ == "__main__":
    summary = run_example()
    print(
        f"EV Battery Takt Factory -> shipped={summary['shipped']}, "
        f"rework={summary['rework']}, scrap={summary['scrap']}, "
        f"polling_events={summary['polling_events']}"
    )
