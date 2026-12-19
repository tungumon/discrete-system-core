"""Bounded or unbounded FIFO/LIFO/priority buffer blueprint."""

from __future__ import annotations

from des_framework import CompositeBlueprint, Queue, QueueDiscipline, RoutingPolicy


def Buffer(
    name: str,
    *,
    capacity: int | None = None,
    discipline: QueueDiscipline | None = None,
    entity_type: str | None = None,
    in_guard=None,
    out_guard=None,
    routing: RoutingPolicy | None = None,
) -> CompositeBlueprint:
    """Create a reusable buffer ``CompositeBlueprint`` wrapping a single ``Queue``."""
    bp = CompositeBlueprint(name)
    bp.add(
        Queue(
            "q",
            capacity=capacity,
            discipline=discipline,
            entity_type=entity_type,
            in_guard=in_guard,
            out_guard=out_guard,
            routing=routing,
        )
    )
    bp.expose_input("in", "q", "in", entity_type=entity_type)
    bp.expose_output("out", "q", "out", entity_type=entity_type)
    return bp
