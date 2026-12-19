"""Internal bridge invoking canonical Rust `des-manufacturing` blueprint builders via PyO3."""

from __future__ import annotations

import json
from typing import Any

from des_framework import CompositeBlueprint, Duration, _native
from des_framework.expr import coerce_expr


def _duration_ir(value: Any, context: str) -> dict[str, Any]:
    if isinstance(value, int) and not isinstance(value, bool):
        return Duration(value).to_ir()
    return coerce_expr(value, context).to_ir()


def _build_rust_blueprint(payload: dict[str, Any]) -> CompositeBlueprint:
    raw = _native.build_manufacturing_blueprint_json(json.dumps(payload))
    return CompositeBlueprint.from_ir(json.loads(raw))
