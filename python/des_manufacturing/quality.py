"""QualityGate blueprint backed by Rust `des-manufacturing`."""

from __future__ import annotations

from typing import Any

from des_framework import CompositeBlueprint

from ._rust import _build_rust_blueprint, _duration_ir


def QualityGate(
    name: str,
    *,
    defect_prob: float = 0.0,
    inspection_duration: Any = 1,
    pass_capacity: int | None = None,
    rework_capacity: int | None = None,
    entity_type: str | None = None,
) -> CompositeBlueprint:
    """Create a reusable ``QualityGate`` blueprint via Rust ``des-manufacturing``."""
    return _build_rust_blueprint(
        {
            "blueprint_kind": "quality_gate",
            "name": name,
            "defect_prob": float(defect_prob),
            "inspection_duration": _duration_ir(
                inspection_duration, f"QualityGate[{name!r}].inspection_duration"
            ),
            "pass_capacity": int(pass_capacity) if pass_capacity is not None else None,
            "rework_capacity": int(rework_capacity) if rework_capacity is not None else None,
            "entity_type": entity_type,
        }
    )
