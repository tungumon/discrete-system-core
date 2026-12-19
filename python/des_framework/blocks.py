"""Sealed builders for the 8 core DES flow primitives and composite instances."""

from __future__ import annotations

import copy
from typing import Any

from .availability import FailureModel, InterruptPolicy, QueueDiscipline, RoutingPolicy
from .expr import Effect, Expr, coerce_expr
from .sealed import SealedMeta, normalize_layout, reject_callable


def _port_ir(
    name: str,
    direction: str,
    *,
    entity_type: str | None = None,
    required: bool = True,
    is_exception: bool = False,
    guard: Expr | Any = None,
    routing: RoutingPolicy | None = None,
) -> dict[str, Any]:
    if guard is not None:
        reject_callable(guard, f"{name}.guard")
        guard_ir: dict[str, Any] | None = coerce_expr(guard, f"{name}.guard").to_ir()
    else:
        guard_ir = None
    routing_ir = routing.to_ir() if routing is not None else None
    return {
        "name": name,
        "direction": direction,
        "entity_type": entity_type,
        "required": required,
        "is_exception": is_exception,
        "guard": guard_ir,
        "routing": routing_ir,
    }


def _hooks_ir(
    on_enter: list[Effect] | None = None,
    on_exit: list[Effect] | None = None,
    on_complete: list[Effect] | None = None,
    on_exception: list[Effect] | None = None,
) -> dict[str, Any]:
    def encode(items: list[Effect] | None, label: str) -> list[dict[str, Any]]:
        if not items:
            return []
        result = []
        for item in items:
            reject_callable(item, label)
            result.append(item.to_ir() if isinstance(item, Effect) else copy.deepcopy(item))
        return result

    return {
        "on_enter": encode(on_enter, "on_enter"),
        "on_exit": encode(on_exit, "on_exit"),
        "on_complete": encode(on_complete, "on_complete"),
        "on_exception": encode(on_exception, "on_exception"),
    }


def _encode_attrs(attrs: dict[str, Any] | None) -> dict[str, dict[str, Any]]:
    if not attrs:
        return {}
    return {k: coerce_expr(v, f"attrs[{k!r}]").to_ir() for k, v in attrs.items()}


def _encode_failures(failures: list[FailureModel] | None) -> list[dict[str, Any]]:
    if not failures:
        return []
    out = []
    for fm in failures:
        reject_callable(fm, "failures")
        out.append(fm.to_ir() if isinstance(fm, FailureModel) else copy.deepcopy(fm))
    return out


class _BlockSpecBuilder(metaclass=SealedMeta):
    def __init__(self, spec: dict[str, Any]) -> None:
        object.__setattr__(self, "_spec", copy.deepcopy(spec))

    @property
    def id(self) -> str:
        """Unique block identifier within its owning scope."""
        return self._spec["id"]

    def to_ir(self) -> dict[str, Any]:
        """Return a deep copy of this block's ``des-ir`` JSON specification."""
        return copy.deepcopy(self._spec)


class Source(metaclass=SealedMeta):
    """Entity generator creating entities according to a compiled interarrival expression."""

    def __init__(
        self,
        block_id: str,
        *,
        entity_type: str,
        interarrival: Any,
        max_entities: int | None = None,
        attrs: dict[str, Any] | None = None,
        batch_size: int = 1,
        out_guard: Any = None,
        routing: RoutingPolicy | None = None,
        enabled: bool = True,
        layout: tuple[float, float] | dict[str, float] | None = None,
        on_enter: list[Effect] | None = None,
        on_exit: list[Effect] | None = None,
        on_complete: list[Effect] | None = None,
        on_exception: list[Effect] | None = None,
    ) -> None:
        reject_callable(interarrival, "interarrival")
        self._spec = {
            "id": block_id,
            "kind": {
                "kind": "source",
                "entity_type": entity_type,
                "interarrival": coerce_expr(interarrival, "interarrival").to_ir(),
                "max_entities": int(max_entities) if max_entities is not None else None,
                "initial_attrs": _encode_attrs(attrs),
                "batch_size": int(batch_size),
            },
            "ports": [
                _port_ir(
                    "out",
                    "output",
                    entity_type=entity_type,
                    guard=out_guard,
                    routing=routing,
                )
            ],
            "hooks": _hooks_ir(on_enter, on_exit, on_complete, on_exception),
            "enabled": bool(enabled),
            "layout": normalize_layout(layout),
        }

    @property
    def id(self) -> str:
        """Block identifier."""
        return self._spec["id"]

    def to_ir(self) -> dict[str, Any]:
        """Return the ``des-ir`` JSON specification."""
        return copy.deepcopy(self._spec)


class Queue(metaclass=SealedMeta):
    """Bounded or unbounded waiting buffer with pluggable ``QueueDiscipline``."""

    def __init__(
        self,
        block_id: str,
        *,
        capacity: int | None = None,
        discipline: QueueDiscipline | None = None,
        timeout: Any = None,
        entity_type: str | None = None,
        in_guard: Any = None,
        out_guard: Any = None,
        routing: RoutingPolicy | None = None,
        enabled: bool = True,
        layout: tuple[float, float] | dict[str, float] | None = None,
        on_enter: list[Effect] | None = None,
        on_exit: list[Effect] | None = None,
        on_complete: list[Effect] | None = None,
        on_exception: list[Effect] | None = None,
    ) -> None:
        disc_ir = discipline.to_ir() if discipline is not None else QueueDiscipline.fifo().to_ir()
        timeout_ir = coerce_expr(timeout, "timeout").to_ir() if timeout is not None else None
        ports = [
            _port_ir("in", "input", entity_type=entity_type, guard=in_guard),
            _port_ir("out", "output", entity_type=entity_type, guard=out_guard, routing=routing),
        ]
        if timeout_ir is not None:
            ports.append(
                _port_ir("timeout", "output", entity_type=entity_type, required=False, is_exception=True)
            )
        self._spec = {
            "id": block_id,
            "kind": {
                "kind": "queue",
                "capacity": int(capacity) if capacity is not None else None,
                "discipline": disc_ir,
                "timeout": timeout_ir,
            },
            "ports": ports,
            "hooks": _hooks_ir(on_enter, on_exit, on_complete, on_exception),
            "enabled": bool(enabled),
            "layout": normalize_layout(layout),
        }

    @property
    def id(self) -> str:
        """Block identifier."""
        return self._spec["id"]

    def to_ir(self) -> dict[str, Any]:
        """Return the ``des-ir`` JSON specification."""
        return copy.deepcopy(self._spec)


class Processor(metaclass=SealedMeta):
    """Time-advancing work block with concurrency, schedule, failure models, and interrupts."""

    def __init__(
        self,
        block_id: str,
        *,
        duration: Any,
        capacity: int = 1,
        schedule: str | None = None,
        failures: list[FailureModel] | None = None,
        interrupt_policy: str = InterruptPolicy.PAUSE_AND_RESUME,
        entity_type: str | None = None,
        in_guard: Any = None,
        out_guard: Any = None,
        routing: RoutingPolicy | None = None,
        exception_port: bool = False,
        enabled: bool = True,
        layout: tuple[float, float] | dict[str, float] | None = None,
        on_enter: list[Effect] | None = None,
        on_exit: list[Effect] | None = None,
        on_complete: list[Effect] | None = None,
        on_exception: list[Effect] | None = None,
    ) -> None:
        reject_callable(duration, "duration")
        ports = [
            _port_ir("in", "input", entity_type=entity_type, guard=in_guard),
            _port_ir("out", "output", entity_type=entity_type, guard=out_guard, routing=routing),
        ]
        if exception_port:
            ports.append(
                _port_ir("exception", "output", entity_type=entity_type, required=False, is_exception=True)
            )
        self._spec = {
            "id": block_id,
            "kind": {
                "kind": "processor",
                "capacity": int(capacity),
                "duration": coerce_expr(duration, "duration").to_ir(),
                "schedule": schedule,
                "failures": _encode_failures(failures),
                "interrupt_policy": interrupt_policy,
            },
            "ports": ports,
            "hooks": _hooks_ir(on_enter, on_exit, on_complete, on_exception),
            "enabled": bool(enabled),
            "layout": normalize_layout(layout),
        }

    @property
    def id(self) -> str:
        """Block identifier."""
        return self._spec["id"]

    def to_ir(self) -> dict[str, Any]:
        """Return the ``des-ir`` JSON specification."""
        return copy.deepcopy(self._spec)


class Sink(metaclass=SealedMeta):
    """Terminal block recording exiting entities and lifecycle latency metrics."""

    def __init__(
        self,
        block_id: str,
        *,
        entity_type: str | None = None,
        in_guard: Any = None,
        enabled: bool = True,
        layout: tuple[float, float] | dict[str, float] | None = None,
        on_enter: list[Effect] | None = None,
        on_exit: list[Effect] | None = None,
        on_complete: list[Effect] | None = None,
        on_exception: list[Effect] | None = None,
    ) -> None:
        self._spec = {
            "id": block_id,
            "kind": {"kind": "sink"},
            "ports": [_port_ir("in", "input", entity_type=entity_type, guard=in_guard)],
            "hooks": _hooks_ir(on_enter, on_exit, on_complete, on_exception),
            "enabled": bool(enabled),
            "layout": normalize_layout(layout),
        }

    @property
    def id(self) -> str:
        """Block identifier."""
        return self._spec["id"]

    def to_ir(self) -> dict[str, Any]:
        """Return the ``des-ir`` JSON specification."""
        return copy.deepcopy(self._spec)


class Combiner(metaclass=SealedMeta):
    """Zero-time multi-input block combining entities by recipe (container or transform)."""

    def __init__(
        self,
        block_id: str,
        *,
        mode: str = "container",
        recipe: dict[str, int] | None = None,
        output_entity_type: str | None = None,
        merge_attrs: bool = False,
        input_entity_types: dict[str, str] | None = None,
        input_guards: dict[str, Any] | None = None,
        out_guard: Any = None,
        routing: RoutingPolicy | None = None,
        enabled: bool = True,
        layout: tuple[float, float] | dict[str, float] | None = None,
        on_enter: list[Effect] | None = None,
        on_exit: list[Effect] | None = None,
        on_complete: list[Effect] | None = None,
        on_exception: list[Effect] | None = None,
    ) -> None:
        recipe_map = {str(k): int(v) for k, v in (recipe or {"in": 1}).items()}
        if mode == "container":
            mode_ir: dict[str, Any] = {"mode": "container"}
            out_type = output_entity_type
        elif mode == "transform":
            if not output_entity_type:
                raise ValueError("Combiner in 'transform' mode requires output_entity_type")
            mode_ir = {
                "mode": "transform",
                "output_entity_type": output_entity_type,
                "merge_attrs": bool(merge_attrs),
            }
            out_type = output_entity_type
        else:
            raise ValueError(f"Combiner mode must be 'container' or 'transform', got {mode!r}")
        guards = input_guards or {}
        in_types = input_entity_types or {}
        ports = [
            _port_ir(port_name, "input", entity_type=in_types.get(port_name), guard=guards.get(port_name))
            for port_name in recipe_map
        ]
        ports.append(_port_ir("out", "output", entity_type=out_type, guard=out_guard, routing=routing))
        self._spec = {
            "id": block_id,
            "kind": {"kind": "combiner", "mode": mode_ir, "recipe": recipe_map},
            "ports": ports,
            "hooks": _hooks_ir(on_enter, on_exit, on_complete, on_exception),
            "enabled": bool(enabled),
            "layout": normalize_layout(layout),
        }

    @property
    def id(self) -> str:
        """Block identifier."""
        return self._spec["id"]

    def to_ir(self) -> dict[str, Any]:
        """Return the ``des-ir`` JSON specification."""
        return copy.deepcopy(self._spec)


class Splitter(metaclass=SealedMeta):
    """Zero-time block unpacking container entities or disassembling into multiple outputs."""

    def __init__(
        self,
        block_id: str,
        *,
        mode: str = "unpack",
        outputs: list[dict[str, Any]] | None = None,
        preserve_attrs: bool = False,
        in_guard: Any = None,
        out_guard: Any = None,
        routing: RoutingPolicy | None = None,
        enabled: bool = True,
        layout: tuple[float, float] | dict[str, float] | None = None,
        on_enter: list[Effect] | None = None,
        on_exit: list[Effect] | None = None,
        on_complete: list[Effect] | None = None,
        on_exception: list[Effect] | None = None,
    ) -> None:
        ports = [_port_ir("in", "input", guard=in_guard)]
        if mode == "unpack":
            mode_ir: dict[str, Any] = {"mode": "unpack"}
            ports.append(_port_ir("out", "output", guard=out_guard, routing=routing))
        elif mode == "disassemble":
            if not outputs:
                raise ValueError("Splitter in 'disassemble' mode requires non-empty outputs")
            spec_outputs = [
                {
                    "port": str(o["port"]),
                    "entity_type": str(o["entity_type"]),
                    "count": int(o.get("count", 1)),
                }
                for o in outputs
            ]
            mode_ir = {
                "mode": "disassemble",
                "outputs": spec_outputs,
                "preserve_attrs": bool(preserve_attrs),
            }
            seen: set[str] = set()
            for o in spec_outputs:
                if o["port"] not in seen:
                    seen.add(o["port"])
                    ports.append(
                        _port_ir(o["port"], "output", entity_type=o["entity_type"], guard=out_guard, routing=routing)
                    )
        else:
            raise ValueError(f"Splitter mode must be 'unpack' or 'disassemble', got {mode!r}")

        self._spec = {
            "id": block_id,
            "kind": {"kind": "splitter", "mode": mode_ir},
            "ports": ports,
            "hooks": _hooks_ir(on_enter, on_exit, on_complete, on_exception),
            "enabled": bool(enabled),
            "layout": normalize_layout(layout),
        }

    @property
    def id(self) -> str:
        """Block identifier."""
        return self._spec["id"]

    def to_ir(self) -> dict[str, Any]:
        """Return the ``des-ir`` JSON specification."""
        return copy.deepcopy(self._spec)


class Seize(metaclass=SealedMeta):
    """Zero-time block acquiring units from a scoped ``ResourcePool``."""

    def __init__(
        self,
        block_id: str,
        *,
        pool: str,
        units: int = 1,
        priority: int = 100,
        entity_type: str | None = None,
        in_guard: Any = None,
        out_guard: Any = None,
        routing: RoutingPolicy | None = None,
        enabled: bool = True,
        layout: tuple[float, float] | dict[str, float] | None = None,
        on_enter: list[Effect] | None = None,
        on_exit: list[Effect] | None = None,
        on_complete: list[Effect] | None = None,
        on_exception: list[Effect] | None = None,
    ) -> None:
        self._spec = {
            "id": block_id,
            "kind": {
                "kind": "seize",
                "pool": pool,
                "units": int(units),
                "priority": int(priority),
            },
            "ports": [
                _port_ir("in", "input", entity_type=entity_type, guard=in_guard),
                _port_ir("out", "output", entity_type=entity_type, guard=out_guard, routing=routing),
            ],
            "hooks": _hooks_ir(on_enter, on_exit, on_complete, on_exception),
            "enabled": bool(enabled),
            "layout": normalize_layout(layout),
        }

    @property
    def id(self) -> str:
        """Block identifier."""
        return self._spec["id"]

    def to_ir(self) -> dict[str, Any]:
        """Return the ``des-ir`` JSON specification."""
        return copy.deepcopy(self._spec)


class Release(metaclass=SealedMeta):
    """Zero-time block releasing units back to a scoped ``ResourcePool``."""

    def __init__(
        self,
        block_id: str,
        *,
        pool: str,
        units: int = 1,
        entity_type: str | None = None,
        in_guard: Any = None,
        out_guard: Any = None,
        routing: RoutingPolicy | None = None,
        enabled: bool = True,
        layout: tuple[float, float] | dict[str, float] | None = None,
        on_enter: list[Effect] | None = None,
        on_exit: list[Effect] | None = None,
        on_complete: list[Effect] | None = None,
        on_exception: list[Effect] | None = None,
    ) -> None:
        self._spec = {
            "id": block_id,
            "kind": {"kind": "release", "pool": pool, "units": int(units)},
            "ports": [
                _port_ir("in", "input", entity_type=entity_type, guard=in_guard),
                _port_ir("out", "output", entity_type=entity_type, guard=out_guard, routing=routing),
            ],
            "hooks": _hooks_ir(on_enter, on_exit, on_complete, on_exception),
            "enabled": bool(enabled),
            "layout": normalize_layout(layout),
        }

    @property
    def id(self) -> str:
        """Block identifier."""
        return self._spec["id"]

    def to_ir(self) -> dict[str, Any]:
        """Return the ``des-ir`` JSON specification."""
        return copy.deepcopy(self._spec)


class CompositeInstance(metaclass=SealedMeta):
    """Instantiated reference to a ``CompositeBlueprint`` placed inside a model or parent."""

    def __init__(
        self,
        instance_id: str,
        blueprint: Any,
        *,
        enabled: bool = True,
        layout: tuple[float, float] | dict[str, float] | None = None,
    ) -> None:
        self._blueprint = blueprint
        self._spec = {
            "id": instance_id,
            "kind": {"kind": "composite", "blueprint": blueprint.name},
            "ports": copy.deepcopy(blueprint.external_ports_ir()),
            "hooks": _hooks_ir(),
            "enabled": bool(enabled),
            "layout": normalize_layout(layout),
        }

    @property
    def id(self) -> str:
        """Instance block identifier."""
        return self._spec["id"]

    @property
    def blueprint(self) -> Any:
        """Underlying ``CompositeBlueprint`` definition."""
        return self._blueprint

    def to_ir(self) -> dict[str, Any]:
        """Return the ``des-ir`` JSON specification."""
        return copy.deepcopy(self._spec)
