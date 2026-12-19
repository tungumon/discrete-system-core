"""End-to-End Example 8: Airport Security & Baggage Screening Terminal.

Models an airport checkpoint using `des_framework` and `des_manufacturing`:
- Passenger arrivals carrying `bags` count, routed across 3 parallel X-ray
  screening lanes (`ParallelStation` with `ShortestQueue` routing).
- Mid-run dynamic routing policy swap via `RuntimeCommand.swap_routing` switching
  the `ParallelStation` internal queue from `ShortestQueue` to `RoundRobin`.
- Stochastic customs screening `Processor` using compiled `uniform` / `triangular`
  Expression AST durations and probabilistic secondary-inspection routing.
"""

from __future__ import annotations

from typing import Any

from des_framework import (
    Duration,
    Model,
    Processor,
    RoutingPolicy,
    RuntimeCommand,
    Sink,
    Source,
    entity,
    triangular,
    uniform,
)
from des_manufacturing import ParallelStation


def build_model() -> Model:
    m = Model("airport_baggage_security")

    xray = ParallelStation(
        "XrayCheckpoint",
        lanes=3,
        duration=Duration(8) + entity.attr("bags") * 2,
        queue_capacity=30,
        routing=RoutingPolicy.shortest_queue(),
    )

    m.add(
        Source(
            "passengers",
            entity_type="Passenger",
            interarrival=uniform(3.0, 7.0),
            max_entities=16,
            attrs={"bags": 2},
        )
    )
    m.add(xray.instantiate("xray"))
    m.add(
        Processor(
            "customs",
            capacity=2,
            duration=triangular(3.0, 5.0, 9.0),
            routing=RoutingPolicy.weighted([0.85, 0.15]),
        )
    )
    m.add(Processor("secondary_check", capacity=1, duration=Duration(12)))
    m.add(Sink("cleared"))
    m.add(Sink("secondary_cleared"))

    m.connect("passengers", "out", "xray", "in")
    m.connect("xray", "out", "customs", "in")
    m.connect("customs", "out", "cleared", "in")
    m.connect("customs", "out", "secondary_check", "in")
    m.connect("secondary_check", "out", "secondary_cleared", "in")

    # Dynamically switch X-ray lane routing from ShortestQueue to RoundRobin at tick 50.
    m.schedule_command(50, RuntimeCommand.swap_routing("xray/q", "out", RoutingPolicy.round_robin()))
    return m


def run_example(stop_tick: int = 300, seed: int = 101) -> dict[str, Any]:
    sim = build_model().build().run(until=stop_tick, seed=seed)
    return {
        "cleared": sim.sink_count("cleared") or 0,
        "secondary_cleared": sim.sink_count("secondary_cleared") or 0,
        "rejected_commands": sim.rejected_commands(),
        "polling_events": sim.polling_events_count(),
        "kpis": sim.all_kpis(),
    }


if __name__ == "__main__":
    summary = run_example()
    print(
        f"Airport Security -> cleared={summary['cleared']}, "
        f"secondary_cleared={summary['secondary_cleared']}, "
        f"polling_events={summary['polling_events']}"
    )
