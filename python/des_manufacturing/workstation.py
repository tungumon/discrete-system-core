"""Workstation blueprint backed by canonical Rust `des-manufacturing`."""

from __future__ import annotations

from typing import Any

from des_framework import CompositeBlueprint, FailureModel, InterruptPolicy, QueueDiscipline
from des_framework.blocks import _encode_failures

from ._rust import _build_rust_blueprint, _duration_ir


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
    """Create a reusable ``Workstation`` blueprint via Rust ``des-manufacturing``."""
    return _build_rust_blueprint(
        {
            "blueprint_kind": "workstation",
            "name": name,
            "duration": _duration_ir(duration, f"Workstation[{name!r}].duration"),
            "queue_capacity": int(queue_capacity) if queue_capacity is not None else None,
            "processor_capacity": int(processor_capacity),
            "discipline": (discipline or QueueDiscipline.fifo()).to_ir(),
            "schedule": schedule,
            "failures": _encode_failures(failures),
            "interrupt_policy": interrupt_policy,
            "operator_pool": operator_pool,
            "operator_units": int(operator_units),
            "exception_port": bool(exception_port),
            "entity_type": entity_type,
        }
    )
