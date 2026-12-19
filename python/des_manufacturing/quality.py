"""QualityGate blueprint routing entities probabilistically or by attribute to pass/rework."""

from __future__ import annotations

from typing import Any

from des_framework import (
    CompositeBlueprint,
    Duration,
    Effect,
    Processor,
    Queue,
    RoutingPolicy,
    bernoulli,
    entity,
)


def QualityGate(
    name: str,
    *,
    defect_prob: float = 0.0,
    inspection_duration: Any = 1,
    pass_capacity: int | None = None,
    rework_capacity: int | None = None,
    entity_type: str | None = None,
) -> CompositeBlueprint:
    """Create a reusable ``QualityGate`` blueprint exposing ``in``, ``pass``, and ``rework`` ports."""
    bp = CompositeBlueprint(name)
    dur = (
        Duration(inspection_duration)
        if isinstance(inspection_duration, int) and not isinstance(inspection_duration, bool)
        else inspection_duration
    )

    routing = RoutingPolicy.conditional(
        routes=[(entity.attr("is_defect") == True, 1)],  # noqa: E712
        fallback=0,
    )
    bp.add(
        Processor(
            "insp",
            duration=dur,
            entity_type=entity_type,
            routing=routing,
            on_complete=[Effect.set_entity_attr("is_defect", bernoulli(float(defect_prob)))],
        )
    )
    bp.add(Queue("pass_q", capacity=pass_capacity, entity_type=entity_type))
    bp.add(Queue("rework_q", capacity=rework_capacity, entity_type=entity_type))
    bp.connect("insp", "out", "pass_q", "in")
    bp.connect("insp", "out", "rework_q", "in")
    bp.expose_input("in", "insp", "in", entity_type=entity_type)
    bp.expose_output("pass", "pass_q", "out", entity_type=entity_type)
    bp.expose_output("rework", "rework_q", "out", entity_type=entity_type, required=False)
    return bp
