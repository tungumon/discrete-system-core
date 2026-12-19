"""End-to-End Example 5: Automated Warehouse Fulfillment & Dynamic Rerouting.

Models a multi-stage logistics fulfillment center combining `des_framework` and
`des_manufacturing`:
- Incoming item orders packed 3-per-tote via `Combiner(mode="container")`.
- Automated high-speed sorter (`Workstation`) with breakdown `FailureModel`
  serviced by a shared `maintenance` `ResourcePool`.
- Lossless tote unpacking via `Splitter(mode="unpack")`.
- Dynamic topology rewiring at tick 100 (`RuntimeCommand.disconnect`/`connect`)
  shifting outbound traffic from `pack_line_a` to `pack_line_b` and resizing
  `pack_line_b/q` buffer capacity.
"""

from __future__ import annotations

from typing import Any

from des_framework import (
    Combiner,
    Duration,
    FailureModel,
    Model,
    RuntimeCommand,
    Sink,
    Source,
    Splitter,
)
from des_manufacturing import Buffer, Workstation


def build_model() -> Model:
    m = Model("warehouse_fulfillment_logistics")
    m.pool("maintenance", capacity=1)

    sorter = Workstation(
        "AutoSorter",
        duration=Duration(12),
        queue_capacity=15,
        failures=[FailureModel.busy_time("conveyor_jam", mtbf=50, mttr=10, maintenance_pool="maintenance")],
    )
    pack_a = Workstation("PackLineA", duration=Duration(6), queue_capacity=10)
    pack_b = Workstation("PackLineB", duration=Duration(6), queue_capacity=10)
    inbound_buf = Buffer("InboundBuf", capacity=30)

    m.add(
        Source(
            "order_items",
            entity_type="SkuItem",
            interarrival=Duration(5),
            max_entities=15,
            attrs={"zone": 2},
        )
    )
    m.add(inbound_buf.instantiate("inbound"))
    m.add(Combiner("tote_packer", mode="container", recipe={"in": 3}))
    m.add(sorter.instantiate("sorter"))
    m.add(Splitter("tote_unpacker", mode="unpack"))
    m.add(pack_a.instantiate("pack_line_a"))
    m.add(pack_b.instantiate("pack_line_b"))
    m.add(Sink("dispatched"))

    m.connect("order_items", "out", "inbound", "in")
    m.connect("inbound", "out", "tote_packer", "in")
    m.connect("tote_packer", "out", "sorter", "in")
    m.connect("sorter", "out", "tote_unpacker", "in")
    m.connect("tote_unpacker", "out", "pack_line_a", "in")
    m.connect("tote_unpacker", "out", "pack_line_b", "in", active=False)
    m.connect("pack_line_a", "out", "dispatched", "in")
    m.connect("pack_line_b", "out", "dispatched", "in")

    # Dynamically shift packing from Line A to Line B at tick 70.
    m.schedule_command(70, RuntimeCommand.disconnect("tote_unpacker", "out", "pack_line_a", "in"))
    m.schedule_command(70, RuntimeCommand.connect("tote_unpacker", "out", "pack_line_b", "in"))
    m.schedule_command(70, RuntimeCommand.set_capacity("pack_line_b/q", 20))
    return m


def run_example(stop_tick: int = 300, seed: int = 31) -> dict[str, Any]:
    sim = build_model().build().run(until=stop_tick, seed=seed)
    return {
        "dispatched": sim.sink_count("dispatched") or 0,
        "pack_a_exits": sim.block_kpis("pack_line_a/proc")["exits"],
        "pack_b_exits": sim.block_kpis("pack_line_b/proc")["exits"],
        "rejected_commands": sim.rejected_commands(),
        "polling_events": sim.polling_events_count(),
        "kpis": sim.all_kpis(),
    }


if __name__ == "__main__":
    summary = run_example()
    print(
        f"Warehouse Fulfillment -> dispatched={summary['dispatched']}, "
        f"pack_a={summary['pack_a_exits']}, pack_b={summary['pack_b_exits']}, "
        f"polling_events={summary['polling_events']}"
    )
