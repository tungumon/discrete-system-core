"""Composition-only general process and business workflow blueprints."""

from __future__ import annotations

from typing import Any

from des_framework import (
    Combiner,
    CompositeBlueprint,
    Effect,
    Processor,
    Queue,
    QueueDiscipline,
    Release,
    RoutingPolicy,
    Seize,
    Splitter,
    bernoulli,
    entity,
)


def HumanTask(
    name: str,
    *,
    duration: Any,
    queue_capacity: int | None = None,
    concurrency: int = 1,
    discipline: QueueDiscipline | None = None,
    role_pool: str | None = None,
    role_units: int = 1,
    schedule: str | None = None,
    entity_type: str | None = None,
) -> CompositeBlueprint:
    """Create a reusable ``HumanTask`` blueprint (inbox -> optional role seize -> work -> release)."""
    bp = CompositeBlueprint(name)
    bp.add(
        Queue(
            "inbox",
            capacity=queue_capacity,
            discipline=discipline or QueueDiscipline.fifo(),
            entity_type=entity_type,
        )
    )
    bp.add(
        Processor(
            "work",
            duration=duration,
            capacity=max(1, int(concurrency)),
            schedule=schedule,
            entity_type=entity_type,
        )
    )
    if role_pool is not None:
        bp.import_pool(role_pool)
        bp.add(Seize("seize", pool=role_pool, units=max(1, int(role_units)), entity_type=entity_type))
        bp.add(Release("release", pool=role_pool, units=max(1, int(role_units)), entity_type=entity_type))
        bp.connect("inbox", "out", "seize", "in")
        bp.connect("seize", "out", "work", "in")
        bp.connect("work", "out", "release", "in")
        exit_block = "release"
    else:
        bp.connect("inbox", "out", "work", "in")
        exit_block = "work"

    bp.expose_input("in", "inbox", "in", entity_type=entity_type)
    bp.expose_output("out", exit_block, "out", entity_type=entity_type)
    return bp


def ApprovalGate(
    name: str,
    *,
    reject_prob: float = 0.0,
    review_duration: Any = 1,
    concurrency: int = 1,
    reviewer_pool: str | None = None,
    entity_type: str | None = None,
) -> CompositeBlueprint:
    """Create a reusable ``ApprovalGate`` blueprint exposing ``in``, ``approved``, and optional ``rejected``."""
    bp = CompositeBlueprint(name)
    bp.add(Queue("inbox", entity_type=entity_type))

    routing = RoutingPolicy.conditional(
        [(entity("is_rejected") == True, 1)],  # noqa: E712
        fallback=0,
    )
    on_complete = [Effect.set_entity_attr("is_rejected", bernoulli(float(reject_prob)))]

    if reviewer_pool is not None:
        bp.import_pool(reviewer_pool)
        bp.add(Seize("seize", pool=reviewer_pool, units=1, entity_type=entity_type))
        bp.add(
            Processor(
                "review",
                duration=review_duration,
                capacity=max(1, int(concurrency)),
                on_complete=on_complete,
                entity_type=entity_type,
            )
        )
        bp.add(Release("release", pool=reviewer_pool, units=1, routing=routing, entity_type=entity_type))
        bp.connect("inbox", "out", "seize", "in")
        bp.connect("seize", "out", "review", "in")
        bp.connect("review", "out", "release", "in")
        router = "release"
    else:
        bp.add(
            Processor(
                "review",
                duration=review_duration,
                capacity=max(1, int(concurrency)),
                on_complete=on_complete,
                routing=routing,
                entity_type=entity_type,
            )
        )
        bp.connect("inbox", "out", "review", "in")
        router = "review"

    bp.add(Queue("approved_q", entity_type=entity_type))
    bp.add(Queue("rejected_q", entity_type=entity_type))
    bp.connect(router, "out", "approved_q", "in")
    bp.connect(router, "out", "rejected_q", "in")

    bp.expose_input("in", "inbox", "in", entity_type=entity_type)
    bp.expose_output("approved", "approved_q", "out", entity_type=entity_type, required=True)
    bp.expose_output("rejected", "rejected_q", "out", entity_type=entity_type, required=False)
    return bp


def BatchStep(
    name: str,
    *,
    batch_size: int,
    duration: Any,
    concurrency: int = 1,
) -> CompositeBlueprint:
    """Create a reusable ``BatchStep`` blueprint (Combiner -> Processor -> Splitter unpack)."""
    bp = CompositeBlueprint(name)
    bp.add(Combiner("batch", recipe={"in": max(1, int(batch_size))}, mode="container"))
    bp.add(Processor("proc", duration=duration, capacity=max(1, int(concurrency))))
    bp.add(Splitter("unpack", mode="unpack"))
    bp.connect("batch", "out", "proc", "in")
    bp.connect("proc", "out", "unpack", "in")
    bp.expose_input("in", "batch", "in")
    bp.expose_output("out", "unpack", "out")
    return bp


def PriorityTriage(
    name: str,
    *,
    triage_duration: Any = 1,
    urgent_attr: str = "urgent",
    entity_type: str | None = None,
) -> CompositeBlueprint:
    """Create a reusable ``PriorityTriage`` blueprint routing ``urgent_attr == True`` to ``expedite``."""
    bp = CompositeBlueprint(name)
    routing = RoutingPolicy.conditional(
        [(entity(urgent_attr) == True, 0)],  # noqa: E712
        fallback=1,
    )
    bp.add(
        Processor(
            "triage",
            duration=triage_duration,
            capacity=1,
            routing=routing,
            entity_type=entity_type,
        )
    )
    bp.add(Queue("expedite_q", entity_type=entity_type))
    bp.add(Queue("standard_q", entity_type=entity_type))
    bp.connect("triage", "out", "expedite_q", "in")
    bp.connect("triage", "out", "standard_q", "in")
    bp.expose_input("in", "triage", "in", entity_type=entity_type)
    bp.expose_output("expedite", "expedite_q", "out", entity_type=entity_type)
    bp.expose_output("standard", "standard_q", "out", entity_type=entity_type)
    return bp


__all__ = ["HumanTask", "ApprovalGate", "BatchStep", "PriorityTriage"]
