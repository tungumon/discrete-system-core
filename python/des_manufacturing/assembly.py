"""AssemblyStation blueprint backed by Rust `des-manufacturing`."""

from __future__ import annotations

from typing import Any

from des_framework import CompositeBlueprint, FailureModel, InterruptPolicy
from des_framework.blocks import _encode_failures

from ._rust import _build_rust_blueprint, _duration_ir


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
    """Create a reusable multi-input ``AssemblyStation`` via Rust ``des-manufacturing``."""
    if mode == "container":
        mode_ir: dict[str, Any] = {"mode": "container"}
    else:
        mode_ir = {"mode": "transform", "output_entity_type": output_entity_type or "Assembly"}

    return _build_rust_blueprint(
        {
            "blueprint_kind": "assembly_station",
            "name": name,
            "recipe": {k: int(v) for k, v in recipe.items()},
            "duration": _duration_ir(duration, f"AssemblyStation[{name!r}].duration"),
            "mode": mode_ir,
            "capacity": int(capacity),
            "schedule": schedule,
            "failures": _encode_failures(failures),
            "interrupt_policy": interrupt_policy,
        }
    )
