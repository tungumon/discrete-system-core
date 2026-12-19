"""End-to-End Example 6: Semiconductor Wafer Fab with Re-entrant Rework Loop.

Models a cleanroom wafer lithography & etch bay using `des_framework` and
`des_manufacturing`:
- `ShiftWorkforce` with recurring shift, meal break, and planned PM blackout day.
- Lithography `Workstation` -> Etch `Workstation` (with `FailureModel` + shared
  `cleanroom_techs` maintenance pool) -> Metrology `QualityGate`.
- Cyclic feedback rework loop: defective wafers route from `qc.rework` back into
  `etch` (a time-advancing `Processor` cycle, statically verified safe by
  `des-validator` stage 3 liveness).
"""

from __future__ import annotations

from typing import Any

from des_framework import CalendarAnchor, Duration, FailureModel, InterruptPolicy, Model, Sink, Source
from des_manufacturing import QualityGate, ShiftWorkforce, Workstation


def build_model() -> Model:
    workforce = ShiftWorkforce(
        "fab_shift",
        operators=4,
        shift_start_minute=6 * 60,
        shift_end_minute=18 * 60,
        break_start_minute=12 * 60,
        break_end_minute=12 * 60 + 30,
        blackout_dates=["2026-01-06"],
    )

    litho = Workstation(
        "Lithography",
        duration=Duration(15),
        queue_capacity=20,
        schedule=workforce.schedule.id,
        interrupt_policy=InterruptPolicy.PAUSE_AND_RESUME,
    )
    etch = Workstation(
        "PlasmaEtch",
        duration=Duration(12),
        queue_capacity=20,
        schedule=workforce.schedule.id,
        failures=[FailureModel.busy_time("chamber_drift", mtbf=90, mttr=15, maintenance_pool="cleanroom_techs")],
        interrupt_policy=InterruptPolicy.PAUSE_AND_RESUME,
    )
    metrology = QualityGate("MetrologyQC", defect_prob=0.20, inspection_duration=Duration(5))

    m = Model(
        "semiconductor_wafer_fab",
        calendar_anchor=CalendarAnchor("2026-01-05T06:00:00Z", "minute"),
    )
    workforce.register(m)
    m.pool("cleanroom_techs", capacity=1)

    m.add(Source("wafer_lots", entity_type="WaferLot", interarrival=Duration(20), max_entities=10))
    m.add(litho.instantiate("litho"))
    m.add(etch.instantiate("etch"))
    m.add(metrology.instantiate("qc"))
    m.add(Sink("qualified_wafers"))

    m.connect("wafer_lots", "out", "litho", "in")
    m.connect("litho", "out", "etch", "in")
    m.connect("etch", "out", "qc", "in")
    m.connect("qc", "pass", "qualified_wafers", "in")
    # Re-entrant feedback loop back to plasma etch for rework.
    m.connect("qc", "rework", "etch", "in")
    return m


def run_example(stop_tick: int = 3 * 24 * 60, seed: int = 23) -> dict[str, Any]:
    sim = build_model().build().run(until=stop_tick, seed=seed)
    return {
        "qualified": sim.sink_count("qualified_wafers") or 0,
        "etch_runs": sim.block_kpis("etch/proc")["exits"],
        "polling_events": sim.polling_events_count(),
        "kpis": sim.all_kpis(),
    }


if __name__ == "__main__":
    summary = run_example()
    print(
        f"Semiconductor Wafer Fab -> qualified={summary['qualified']}, "
        f"etch_runs={summary['etch_runs']}, polling_events={summary['polling_events']}"
    )
