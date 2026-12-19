"""End-to-End Example 4: Hospital Emergency Department Triage & Diagnostics.

Models a healthcare service operation using core `des_framework` primitives:
- Two arrival streams (standard patients with severity=1 and critical trauma
  patients with severity=3) feeding a priority `Queue` (highest severity first).
- Shared `doctors` `ResourcePool` seized before examination and released upon
  completion, with exam duration computed via compiled `if_` Expression AST.
- Conditional `RoutingPolicy` sending critical patients (`severity >= 3`) to
  an MRI diagnostics station (`Seize("mri")` -> `Processor` with equipment
  `FailureModel` -> `Release("mri")`) and standard patients to fast-track care.
- Dynamic staffing scale-up at tick 120 via `RuntimeCommand.set_capacity(..., is_pool=True)`.
"""

from __future__ import annotations

from typing import Any

from des_framework import (
    Duration,
    FailureModel,
    Model,
    Processor,
    Queue,
    QueueDiscipline,
    Release,
    RoutingPolicy,
    RuntimeCommand,
    Seize,
    Sink,
    Source,
    entity,
    if_,
)


def build_model() -> Model:
    m = Model("hospital_emergency_department")
    m.pool("doctors", capacity=2)
    m.pool("mri_scanners", capacity=1)
    m.pool("biomed_techs", capacity=1)

    m.add(
        Source(
            "walkin_patients",
            entity_type="Patient",
            interarrival=Duration(15),
            max_entities=8,
            attrs={"severity": 1},
        )
    )
    m.add(
        Source(
            "ambulance_patients",
            entity_type="Patient",
            interarrival=Duration(35),
            max_entities=4,
            attrs={"severity": 3},
        )
    )
    m.add(
        Queue(
            "triage_q",
            discipline=QueueDiscipline.priority("severity", ascending=False),
        )
    )
    m.add(Seize("seize_doctor", pool="doctors", units=1))
    m.add(
        Processor(
            "exam",
            capacity=4,
            duration=if_(entity.attr("severity") >= 3, Duration(25), Duration(12)),
            routing=RoutingPolicy.conditional(
                [(entity.attr("severity") >= 3, 0)],
                fallback=1,
            ),
        )
    )
    m.add(Seize("seize_mri", pool="mri_scanners", units=1))
    m.add(
        Processor(
            "mri_scan",
            capacity=1,
            duration=Duration(20),
            failures=[FailureModel.busy_time("coil_recal", mtbf=60, mttr=10, maintenance_pool="biomed_techs")],
        )
    )
    m.add(Release("release_mri", pool="mri_scanners", units=1))
    m.add(Processor("fast_track", capacity=4, duration=Duration(5)))
    m.add(Release("release_doctor", pool="doctors", units=1))
    m.add(Sink("discharged"))

    m.connect("walkin_patients", "out", "triage_q", "in")
    m.connect("ambulance_patients", "out", "triage_q", "in")
    m.connect("triage_q", "out", "seize_doctor", "in")
    m.connect("seize_doctor", "out", "exam", "in")
    m.connect("exam", "out", "seize_mri", "in")
    m.connect("exam", "out", "fast_track", "in")
    m.connect("seize_mri", "out", "mri_scan", "in")
    m.connect("mri_scan", "out", "release_mri", "in")
    m.connect("release_mri", "out", "release_doctor", "in")
    m.connect("fast_track", "out", "release_doctor", "in")
    m.connect("release_doctor", "out", "discharged", "in")

    # Bring an extra attending physician on shift at tick 120.
    m.schedule_command(120, RuntimeCommand.set_capacity("doctors", 3, is_pool=True))
    return m


def run_example(stop_tick: int = 400, seed: int = 19) -> dict[str, Any]:
    sim = build_model().build().run(until=stop_tick, seed=seed)
    return {
        "discharged": sim.sink_count("discharged") or 0,
        "mri_scans": sim.block_kpis("mri_scan")["exits"],
        "fast_track": sim.block_kpis("fast_track")["exits"],
        "rejected_commands": sim.rejected_commands(),
        "polling_events": sim.polling_events_count(),
        "kpis": sim.all_kpis(),
    }


if __name__ == "__main__":
    summary = run_example()
    print(
        f"Hospital ED -> discharged={summary['discharged']}, "
        f"mri_scans={summary['mri_scans']}, fast_track={summary['fast_track']}, "
        f"polling_events={summary['polling_events']}"
    )
