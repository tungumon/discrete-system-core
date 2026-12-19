"""ParallelStation (Pattern A) blueprint backed by Rust `des-manufacturing`."""

from __future__ import annotations

from typing import Any

from des_framework import (
    CompositeBlueprint,
    FailureModel,
    InterruptPolicy,
    QueueDiscipline,
    RoutingPolicy,
)
from des_framework.blocks import _encode_failures

from ._rust import _build_rust_blueprint, _duration_ir


def ParallelStation(
    name: str,
    *,
    lanes: int | list[dict[str, Any]] = 2,
    duration: Any | None = None,
    queue_capacity: int | None = None,
    discipline: QueueDiscipline | None = None,
    routing: RoutingPolicy | None = None,
    schedule: str | None = None,
    failures: list[FailureModel] | None = None,
    interrupt_policy: str = InterruptPolicy.PAUSE_AND_RESUME,
    operator_pool: str | None = None,
    operator_units: int = 1,
    exception_port: bool = False,
    entity_type: str | None = None,
) -> CompositeBlueprint:
    """Create a Pattern A ``ParallelStation`` blueprint via Rust ``des-manufacturing``.

    Routes each incoming entity from a shared input queue to one of ``N`` parallel
    workstation lanes using ``routing`` (default ``ShortestQueue``) and merges all
    lane outputs to a single ``out`` port (plus optional ``exception`` port).
    """
    lane_cfgs: list[dict[str, Any]] = []
    if isinstance(lanes, int):
        if duration is None:
            raise ValueError("ParallelStation requires `duration` when `lanes` is an integer count")
        dur_ir = _duration_ir(duration, f"ParallelStation[{name!r}].duration")
        fail_ir = _encode_failures(failures)
        for _ in range(lanes):
            lane_cfgs.append(
                {
                    "duration": dur_ir,
                    "capacity": 1,
                    "schedule": schedule,
                    "failures": fail_ir,
                    "interrupt_policy": interrupt_policy,
                    "operator_pool": operator_pool,
                    "operator_units": int(operator_units),
                }
            )
    else:
        for idx, spec in enumerate(lanes):
            lane_cfgs.append(
                {
                    "duration": _duration_ir(spec["duration"], f"ParallelStation[{name!r}].lanes[{idx}].duration"),
                    "capacity": int(spec.get("capacity", 1)),
                    "schedule": spec.get("schedule", schedule),
                    "failures": _encode_failures(spec.get("failures", failures)),
                    "interrupt_policy": spec.get("interrupt_policy", interrupt_policy),
                    "operator_pool": spec.get("operator_pool", operator_pool),
                    "operator_units": int(spec.get("operator_units", operator_units)),
                }
            )

    payload: dict[str, Any] = {
        "blueprint_kind": "parallel_station",
        "name": name,
        "lanes": lane_cfgs,
        "queue_capacity": int(queue_capacity) if queue_capacity is not None else None,
        "discipline": (discipline or QueueDiscipline.fifo()).to_ir(),
        "routing": (routing or RoutingPolicy.shortest_queue()).to_ir(),
        "exception_port": bool(exception_port),
        "entity_type": entity_type,
    }
    return _build_rust_blueprint(payload)
