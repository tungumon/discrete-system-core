"""Bounded or unbounded Buffer blueprint backed by Rust `des-manufacturing`."""

from __future__ import annotations

from des_framework import CompositeBlueprint, QueueDiscipline, RoutingPolicy
from des_framework.expr import coerce_expr

from ._rust import _build_rust_blueprint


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
    """Create a reusable buffer ``CompositeBlueprint`` via Rust ``des-manufacturing``."""
    return _build_rust_blueprint(
        {
            "blueprint_kind": "buffer",
            "name": name,
            "capacity": int(capacity) if capacity is not None else None,
            "discipline": (discipline or QueueDiscipline.fifo()).to_ir(),
            "entity_type": entity_type,
            "in_guard": coerce_expr(in_guard, f"Buffer[{name!r}].in_guard").to_ir() if in_guard is not None else None,
            "out_guard": coerce_expr(out_guard, f"Buffer[{name!r}].out_guard").to_ir() if out_guard is not None else None,
            "routing": routing.to_ir() if routing is not None else None,
        }
    )
