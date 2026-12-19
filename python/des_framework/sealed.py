"""Sealing metaclasses and callback rejection guards enforcing composition-only authoring."""

from __future__ import annotations

from typing import Any


class SealedMeta(type):
    """Metaclass that forbids subclassing any class declared with ``metaclass=SealedMeta``.

    Domain extensions must compose blocks via :class:`des_framework.CompositeBlueprint`
    rather than subclassing core framework types.
    """

    def __new__(
        mcs,
        name: str,
        bases: tuple[type, ...],
        namespace: dict[str, Any],
        **kwargs: Any,
    ) -> SealedMeta:
        for base in bases:
            if getattr(base, "__des_sealed__", False):
                raise TypeError(
                    f"{base.__name__} cannot be subclassed (attempted {name}); "
                    "use CompositeBlueprint to compose domain blocks."
                )
        cls = super().__new__(mcs, name, bases, namespace, **kwargs)
        cls.__des_sealed__ = True
        return cls


def reject_callable(value: Any, field_name: str) -> None:
    """Raise ``TypeError`` if ``value`` is a Python callable instead of Expression DSL data."""
    if callable(value):
        raise TypeError(
            f"Raw Python callable passed for '{field_name}' is not allowed; "
            "use the compiled Expression DSL (des_framework.Expr, Duration, local, global_, entity, pool)."
        )


def normalize_layout(layout: tuple[float, float] | dict[str, float] | None) -> dict[str, float] | None:
    """Normalize an optional 2D layout hint into ``{'x': float, 'y': float}``."""
    if layout is None:
        return None
    if isinstance(layout, dict):
        return {"x": float(layout["x"]), "y": float(layout["y"])}
    if isinstance(layout, (tuple, list)) and len(layout) == 2:
        return {"x": float(layout[0]), "y": float(layout[1])}
    raise TypeError(f"layout must be a (x, y) tuple, dict with x/y, or None; got {type(layout).__name__}")
