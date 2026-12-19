"""AssemblyStation blueprint composing a Combiner with an assembly Processor."""

from __future__ import annotations

from typing import Any

from des_framework import Combiner, CompositeBlueprint, Duration, FailureModel, InterruptPolicy, Processor


def AssemblyStation(
    name: str,
    *,
    recipe: dict[str, int],
    duration: Any,
    mode: str = "transform",
    output_entity_type: str | None = None,
    capacity: int = 1,
    schedule: str | None = None,
    failures: list[FailureModel] | None = None,
    interrupt_policy: str = InterruptPolicy.PAUSE_AND_RESUME,
) -> CompositeBlueprint:
    """Create a reusable multi-input ``AssemblyStation`` via composition only.

    Exposes one input port per key in ``recipe`` and a single ``out`` port.
    """
    bp = CompositeBlueprint(name)
    for fm in failures or []:
        mp = fm.to_ir().get("maintenance_pool")
        if mp:
            bp.import_pool(mp)
    proc_dur = Duration(duration) if isinstance(duration, int) and not isinstance(duration, bool) else duration

    bp.add(
        Combiner(
            "comb",
            mode=mode,
            recipe=recipe,
            output_entity_type=output_entity_type,
        )
    )
    bp.add(
        Processor(
            "proc",
            duration=proc_dur,
            capacity=capacity,
            schedule=schedule,
            failures=failures,
            interrupt_policy=interrupt_policy,
            entity_type=output_entity_type if mode == "transform" else None,
        )
    )
    bp.connect("comb", "out", "proc", "in")

    for port_name in recipe:
        bp.expose_input(port_name, "comb", port_name)
    bp.expose_output(
        "out",
        "proc",
        "out",
        entity_type=output_entity_type if mode == "transform" else None,
    )
    return bp
