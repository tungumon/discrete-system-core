"""Workstation blueprint composing an input queue, processor, and optional resource hold."""

from __future__ import annotations

from typing import Any

from des_framework import (
    CompositeBlueprint,
    Duration,
    FailureModel,
    InterruptPolicy,
    Processor,
    Queue,
    QueueDiscipline,
    Release,
    Seize,
)


def Workstation(
    name: str,
    *,
    duration: Any,
    queue_capacity: int | None = None,
    processor_capacity: int = 1,
    discipline: QueueDiscipline | None = None,
    schedule: str | None = None,
    failures: list[FailureModel] | None = None,
    interrupt_policy: str = InterruptPolicy.PAUSE_AND_RESUME,
    operator_pool: str | None = None,
    operator_units: int = 1,
    exception_port: bool = False,
    entity_type: str | None = None,
) -> CompositeBlueprint:
    """Create a reusable ``Workstation`` blueprint via composition only.

    Internal primitive IDs are ``q`` (input buffer), ``proc`` (processor), and
    optionally ``seize_op`` / ``release_op`` when ``operator_pool`` is provided.
    """
    bp = CompositeBlueprint(name)
    for fm in failures or []:
        mp = fm.to_ir().get("maintenance_pool")
        if mp:
            bp.import_pool(mp)
    proc_dur = Duration(duration) if isinstance(duration, int) and not isinstance(duration, bool) else duration

    bp.add(
        Queue(
            "q",
            capacity=queue_capacity,
            discipline=discipline,
            entity_type=entity_type,
        )
    )
    bp.add(
        Processor(
            "proc",
            duration=proc_dur,
            capacity=processor_capacity,
            schedule=schedule,
            failures=failures,
            interrupt_policy=interrupt_policy,
            exception_port=exception_port,
            entity_type=entity_type,
        )
    )

    if operator_pool is not None:
        bp.import_pool(operator_pool)
        bp.add(Seize("seize_op", pool=operator_pool, units=operator_units, entity_type=entity_type))
        bp.add(Release("release_op", pool=operator_pool, units=operator_units, entity_type=entity_type))
        bp.connect("q", "out", "seize_op", "in")
        bp.connect("seize_op", "out", "proc", "in")
        bp.connect("proc", "out", "release_op", "in")
        bp.expose_input("in", "q", "in", entity_type=entity_type)
        bp.expose_output("out", "release_op", "out", entity_type=entity_type)
    else:
        bp.connect("q", "out", "proc", "in")
        bp.expose_input("in", "q", "in", entity_type=entity_type)
        bp.expose_output("out", "proc", "out", entity_type=entity_type)

    if exception_port:
        bp.expose_output("exception", "proc", "exception", entity_type=entity_type, required=False, is_exception=True)

    return bp
