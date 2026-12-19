"""100% compiled Expression AST DSL and deterministic lifecycle Effects."""

from __future__ import annotations

import copy
from typing import Any

from .sealed import SealedMeta, reject_callable


def _value_to_ir(value: Any, field_name: str = "value") -> dict[str, Any]:
    reject_callable(value, field_name)
    if isinstance(value, bool):
        return {"type": "bool", "value": value}
    if isinstance(value, int):
        return {"type": "int", "value": value}
    if isinstance(value, float):
        return {"type": "float", "value": value}
    if isinstance(value, str):
        return {"type": "str", "value": value}
    raise TypeError(f"Unsupported literal value type for '{field_name}': {type(value).__name__}")


def coerce_expr(value: Any, field_name: str = "expr") -> Expr:
    """Coerce an ``Expr`` or scalar literal into an ``Expr``, rejecting Python callables."""
    reject_callable(value, field_name)
    if isinstance(value, Expr):
        return value
    return Expr({"op": "lit", "value": _value_to_ir(value, field_name)})


def _validate_scope(scope: str) -> str:
    if scope not in ("local", "global"):
        raise ValueError(f"scope must be 'local' or 'global', got {scope!r}")
    return scope


class Expr(metaclass=SealedMeta):
    """Immutable compiled Expression AST node serialized directly into ``ModelIR`` JSON."""

    def __init__(self, node: dict[str, Any]) -> None:
        object.__setattr__(self, "_node", copy.deepcopy(node))

    def __setattr__(self, name: str, value: Any) -> None:
        raise AttributeError("Expr nodes are immutable")

    def to_ir(self) -> dict[str, Any]:
        """Return a deep copy of this expression's ``des-ir`` JSON dictionary."""
        return copy.deepcopy(self._node)

    def __bool__(self) -> bool:
        raise TypeError(
            "Expr cannot be coerced to a Python bool; use '&', '|', '~', or if_(cond, then, else_)."
        )

    def _bin(self, op: str, other: Any) -> Expr:
        rhs = coerce_expr(other, field_name=op)
        return Expr(
            {
                "op": "binary",
                "binary_op": op,
                "left": self.to_ir(),
                "right": rhs.to_ir(),
            }
        )

    def _rbin(self, op: str, other: Any) -> Expr:
        lhs = coerce_expr(other, field_name=op)
        return Expr(
            {
                "op": "binary",
                "binary_op": op,
                "left": lhs.to_ir(),
                "right": self.to_ir(),
            }
        )

    def _unary(self, op: str) -> Expr:
        return Expr({"op": "unary", "unary_op": op, "expr": self.to_ir()})

    def __add__(self, other: Any) -> Expr:
        return self._bin("add", other)

    def __radd__(self, other: Any) -> Expr:
        return self._rbin("add", other)

    def __sub__(self, other: Any) -> Expr:
        return self._bin("sub", other)

    def __rsub__(self, other: Any) -> Expr:
        return self._rbin("sub", other)

    def __mul__(self, other: Any) -> Expr:
        return self._bin("mul", other)

    def __rmul__(self, other: Any) -> Expr:
        return self._rbin("mul", other)

    def __truediv__(self, other: Any) -> Expr:
        return self._bin("div", other)

    def __rtruediv__(self, other: Any) -> Expr:
        return self._rbin("div", other)

    def __mod__(self, other: Any) -> Expr:
        return self._bin("mod", other)

    def __rmod__(self, other: Any) -> Expr:
        return self._rbin("mod", other)

    def __eq__(self, other: Any) -> Expr:  # type: ignore[override]
        return self._bin("eq", other)

    def __ne__(self, other: Any) -> Expr:  # type: ignore[override]
        return self._bin("ne", other)

    def __lt__(self, other: Any) -> Expr:
        return self._bin("lt", other)

    def __le__(self, other: Any) -> Expr:
        return self._bin("le", other)

    def __gt__(self, other: Any) -> Expr:
        return self._bin("gt", other)

    def __ge__(self, other: Any) -> Expr:
        return self._bin("ge", other)

    def __and__(self, other: Any) -> Expr:
        return self._bin("and", other)

    def __rand__(self, other: Any) -> Expr:
        return self._rbin("and", other)

    def __or__(self, other: Any) -> Expr:
        return self._bin("or", other)

    def __ror__(self, other: Any) -> Expr:
        return self._rbin("or", other)

    def __neg__(self) -> Expr:
        return self._unary("neg")

    def __invert__(self) -> Expr:
        return self._unary("not")

    def __abs__(self) -> Expr:
        return self._unary("abs")

    def floor(self) -> Expr:
        """Apply mathematical floor."""
        return self._unary("floor")

    def ceil(self) -> Expr:
        """Apply mathematical ceiling."""
        return self._unary("ceil")

    def round(self) -> Expr:
        """Round to nearest integer."""
        return self._unary("round")

    def clamp(self, min_val: Any, max_val: Any) -> Expr:
        """Clamp this expression to ``[min_val, max_val]``."""
        return clamp(self, min_val, max_val)

    def __repr__(self) -> str:
        return f"Expr({self._node!r})"


def Duration(ticks: int) -> Expr:
    """Create a constant integer-tick ``Duration`` literal expression."""
    reject_callable(ticks, "ticks")
    if isinstance(ticks, bool) or not isinstance(ticks, int):
        raise TypeError(f"Duration ticks must be a non-negative int, got {type(ticks).__name__}")
    if ticks < 0:
        raise ValueError(f"Duration ticks must be non-negative, got {ticks}")
    return Expr({"op": "lit", "value": {"type": "duration", "value": ticks}})


def lit(value: Any) -> Expr:
    """Wrap a scalar Python literal (``int``, ``float``, ``bool``, ``str``) as an ``Expr``."""
    return coerce_expr(value, field_name="lit")


def now() -> Expr:
    """Return an expression evaluating to the current integer simulation clock tick."""
    return Expr({"op": "now"})


def if_(cond: Any, then_expr: Any, else_expr: Any) -> Expr:
    """Build a conditional ternary Expression AST node."""
    return Expr(
        {
            "op": "if",
            "cond": coerce_expr(cond, "cond").to_ir(),
            "then_expr": coerce_expr(then_expr, "then_expr").to_ir(),
            "else_expr": coerce_expr(else_expr, "else_expr").to_ir(),
        }
    )


def min_(left: Any, right: Any) -> Expr:
    """Return the minimum of two numeric expressions."""
    return Expr(
        {
            "op": "min",
            "left": coerce_expr(left, "left").to_ir(),
            "right": coerce_expr(right, "right").to_ir(),
        }
    )


def max_(left: Any, right: Any) -> Expr:
    """Return the maximum of two numeric expressions."""
    return Expr(
        {
            "op": "max",
            "left": coerce_expr(left, "left").to_ir(),
            "right": coerce_expr(right, "right").to_ir(),
        }
    )


def clamp(value: Any, min_val: Any, max_val: Any) -> Expr:
    """Clamp ``value`` to the inclusive interval ``[min_val, max_val]``."""
    return Expr(
        {
            "op": "clamp",
            "value": coerce_expr(value, "value").to_ir(),
            "min": coerce_expr(min_val, "min").to_ir(),
            "max": coerce_expr(max_val, "max").to_ir(),
        }
    )


def uniform(min_val: Any, max_val: Any) -> Expr:
    """Sample uniformly from ``[min_val, max_val)`` using the block's seeded RNG stream."""
    return Expr(
        {
            "op": "uniform",
            "min": coerce_expr(min_val, "min").to_ir(),
            "max": coerce_expr(max_val, "max").to_ir(),
        }
    )


def normal(mean: Any, std_dev: Any) -> Expr:
    """Sample from a Normal distribution parameterized by ``mean`` and ``std_dev``."""
    return Expr(
        {
            "op": "normal",
            "mean": coerce_expr(mean, "mean").to_ir(),
            "std_dev": coerce_expr(std_dev, "std_dev").to_ir(),
        }
    )


def exponential(mean: Any) -> Expr:
    """Sample from an Exponential distribution with the given ``mean``."""
    return Expr({"op": "exponential", "mean": coerce_expr(mean, "mean").to_ir()})


def triangular(min_val: Any, mode: Any, max_val: Any) -> Expr:
    """Sample from a Triangular distribution over ``[min_val, mode, max_val]``."""
    return Expr(
        {
            "op": "triangular",
            "min": coerce_expr(min_val, "min").to_ir(),
            "mode": coerce_expr(mode, "mode").to_ir(),
            "max": coerce_expr(max_val, "max").to_ir(),
        }
    )


def bernoulli(p: Any) -> Expr:
    """Return a Bernoulli boolean sample succeeding with probability ``p``."""
    return Expr({"op": "bernoulli", "p": coerce_expr(p, "p").to_ir()})


class _LocalRef(metaclass=SealedMeta):
    def var(self, name: str) -> Expr:
        return Expr({"op": "var", "scope": "local", "name": name})


class _GlobalRef(metaclass=SealedMeta):
    def var(self, name: str) -> Expr:
        return Expr({"op": "var", "scope": "global", "name": name})


class _EntityRef(metaclass=SealedMeta):
    def attr(self, name: str) -> Expr:
        return Expr({"op": "entity_attr", "name": name})


class _PoolRef(metaclass=SealedMeta):
    def available(self, pool_name: str) -> Expr:
        return Expr({"op": "pool_available", "pool": pool_name})

    def in_use(self, pool_name: str) -> Expr:
        return Expr({"op": "pool_in_use", "pool": pool_name})

    def capacity(self, pool_name: str) -> Expr:
        return Expr({"op": "pool_capacity", "pool": pool_name})


class _BlockRef(metaclass=SealedMeta):
    def occupancy(self, block_name: str) -> Expr:
        return Expr({"op": "block_occupancy", "block": block_name})

    def state_is(self, block_name: str, state: str) -> Expr:
        return Expr({"op": "block_state_is", "block": block_name, "state": state})


class _PortRef(metaclass=SealedMeta):
    def ready(self, block_name: str, port_name: str) -> Expr:
        return Expr({"op": "port_ready", "block": block_name, "port": port_name})


local = _LocalRef()
global_ = _GlobalRef()
entity = _EntityRef()
pool = _PoolRef()
block = _BlockRef()
port = _PortRef()


class Effect(metaclass=SealedMeta):
    """Immutable deterministic side effect executed on block lifecycle hooks."""

    def __init__(self, node: dict[str, Any]) -> None:
        object.__setattr__(self, "_node", copy.deepcopy(node))

    def __setattr__(self, name: str, value: Any) -> None:
        raise AttributeError("Effect nodes are immutable")

    def to_ir(self) -> dict[str, Any]:
        """Return a deep copy of this effect's ``des-ir`` JSON dictionary."""
        return copy.deepcopy(self._node)

    @staticmethod
    def set_var(scope: str, name: str, value: Any) -> Effect:
        """Assign ``value`` to variable ``name`` in ``scope``."""
        return Effect(
            {
                "action": "set_var",
                "scope": _validate_scope(scope),
                "name": name,
                "value": coerce_expr(value, "value").to_ir(),
            }
        )

    @staticmethod
    def inc_var(scope: str, name: str, delta: Any) -> Effect:
        """Increment numeric variable ``name`` in ``scope`` by ``delta``."""
        return Effect(
            {
                "action": "inc_var",
                "scope": _validate_scope(scope),
                "name": name,
                "delta": coerce_expr(delta, "delta").to_ir(),
            }
        )

    @staticmethod
    def set_entity_attr(name: str, value: Any) -> Effect:
        """Assign ``value`` to entity attribute ``name``."""
        return Effect(
            {
                "action": "set_entity_attr",
                "name": name,
                "value": coerce_expr(value, "value").to_ir(),
            }
        )

    @staticmethod
    def raise_exception(code: str, message: str) -> Effect:
        """Emit an exception signal on the owning block."""
        return Effect({"action": "raise_exception", "code": code, "message": message})

    @staticmethod
    def command(command: Any) -> Effect:
        """Enqueue an atomic dynamic runtime command between ticks."""
        cmd_ir = command.to_ir() if hasattr(command, "to_ir") else copy.deepcopy(command)
        return Effect({"action": "command", "command": cmd_ir})

    @staticmethod
    def conditional(
        cond: Any,
        then_effects: list[Effect],
        else_effects: list[Effect] | None = None,
    ) -> Effect:
        """Execute ``then_effects`` or ``else_effects`` based on compiled predicate ``cond``."""
        return Effect(
            {
                "action": "conditional",
                "cond": coerce_expr(cond, "cond").to_ir(),
                "then_effects": [e.to_ir() for e in then_effects],
                "else_effects": [e.to_ir() for e in (else_effects or [])],
            }
        )
