"""Composition-only CompositeBlueprint builder for domain libraries and subsystems."""

from __future__ import annotations

import copy
from typing import Any

from .availability import FailureModel, RoutingPolicy, Schedule, TransitionPolicy
from .blocks import CompositeInstance, _encode_failures, _port_ir
from .expr import _value_to_ir
from .sealed import SealedMeta


class CompositeBlueprint(metaclass=SealedMeta):
    """Reusable composition-only subsystem blueprint with lexically scoped state.

    Every block added via :meth:`add` owns private state inside each instantiated
    module. Access to model-root global variables or pools requires explicit opt-in
    via :meth:`import_global` or :meth:`import_pool`.
    """

    def __init__(self, name: str) -> None:
        self.name = name
        self._global_imports: list[str] = []
        self._pool_imports: list[str] = []
        self._variables: list[dict[str, Any]] = []
        self._pools: list[dict[str, Any]] = []
        self._schedules: list[dict[str, Any]] = []
        self._blocks: list[dict[str, Any]] = []
        self._edges: list[dict[str, Any]] = []
        self._external_ports: list[dict[str, Any]] = []
        self._input_mappings: list[dict[str, Any]] = []
        self._output_mappings: list[dict[str, Any]] = []
        self._nested_blueprints: dict[str, CompositeBlueprint] = {}

    def import_global(self, name: str) -> CompositeBlueprint:
        """Explicitly declare read/write access to a model-root global variable."""
        if name not in self._global_imports:
            self._global_imports.append(name)
        return self

    def import_pool(self, name: str) -> CompositeBlueprint:
        """Explicitly declare access to a model-root global resource pool."""
        if name not in self._pool_imports:
            self._pool_imports.append(name)
        return self

    def variable(self, name: str, var_type: str, initial: Any) -> CompositeBlueprint:
        """Declare a module-local typed variable isolated per blueprint instance."""
        self._variables.append(
            {
                "name": name,
                "var_type": var_type,
                "initial": _value_to_ir(initial, f"variable[{name!r}].initial"),
            }
        )
        return self

    def pool(
        self,
        name: str,
        capacity: int,
        *,
        schedule: str | None = None,
        failures: list[FailureModel] | None = None,
        transition_policy: str = TransitionPolicy.DRAIN,
    ) -> CompositeBlueprint:
        """Declare a module-local resource pool isolated per blueprint instance."""
        self._pools.append(
            {
                "name": name,
                "capacity": int(capacity),
                "schedule": schedule,
                "failures": _encode_failures(failures),
                "transition_policy": transition_policy,
            }
        )
        return self

    def schedule(self, schedule: Schedule) -> CompositeBlueprint:
        """Declare a module-local availability schedule."""
        self._schedules.append(schedule.to_ir())
        return self

    def add(self, block: Any) -> CompositeBlueprint:
        """Add an internal primitive or nested ``CompositeInstance`` to this blueprint."""
        if isinstance(block, CompositeInstance):
            bp = block.blueprint
            self._nested_blueprints[bp.name] = bp
            for k, nested in bp.nested_blueprints().items():
                self._nested_blueprints[k] = nested
        self._blocks.append(block.to_ir())
        return self

    def connect(
        self,
        from_block: str,
        from_port: str,
        to_block: str,
        to_port: str,
        *,
        active: bool = True,
    ) -> CompositeBlueprint:
        """Connect two internal child blocks inside this blueprint."""
        self._edges.append(
            {
                "from_block": from_block,
                "from_port": from_port,
                "to_block": to_block,
                "to_port": to_port,
                "active": bool(active),
            }
        )
        return self

    def expose_input(
        self,
        external_port: str,
        internal_block: str,
        internal_port: str,
        *,
        entity_type: str | None = None,
        required: bool = True,
        guard: Any = None,
    ) -> CompositeBlueprint:
        """Expose an external input port mapped to an internal child input port."""
        self._external_ports.append(
            _port_ir(
                external_port,
                "input",
                entity_type=entity_type,
                required=required,
                guard=guard,
            )
        )
        self._input_mappings.append(
            {
                "external_port": external_port,
                "internal_block": internal_block,
                "internal_port": internal_port,
            }
        )
        return self

    def expose_output(
        self,
        external_port: str,
        internal_block: str,
        internal_port: str,
        *,
        entity_type: str | None = None,
        required: bool = True,
        is_exception: bool = False,
        guard: Any = None,
        routing: RoutingPolicy | None = None,
    ) -> CompositeBlueprint:
        """Expose an external output port mapped from an internal child output port."""
        self._external_ports.append(
            _port_ir(
                external_port,
                "output",
                entity_type=entity_type,
                required=required,
                is_exception=is_exception,
                guard=guard,
                routing=routing,
            )
        )
        self._output_mappings.append(
            {
                "external_port": external_port,
                "internal_block": internal_block,
                "internal_port": internal_port,
            }
        )
        return self

    def external_ports_ir(self) -> list[dict[str, Any]]:
        """Return a copy of the blueprint's declared external port specifications."""
        return copy.deepcopy(self._external_ports)

    def nested_blueprints(self) -> dict[str, CompositeBlueprint]:
        """Return nested blueprints referenced inside this blueprint."""
        return dict(self._nested_blueprints)

    def instantiate(
        self,
        instance_id: str,
        *,
        enabled: bool = True,
        layout: tuple[float, float] | dict[str, float] | None = None,
    ) -> CompositeInstance:
        """Create a named instance of this blueprint for placement in a model or parent."""
        return CompositeInstance(instance_id, self, enabled=enabled, layout=layout)

    def to_ir(self) -> dict[str, Any]:
        """Return the ``des-ir`` JSON specification for this blueprint."""
        return {
            "name": self.name,
            "global_imports": list(self._global_imports),
            "pool_imports": list(self._pool_imports),
            "variables": copy.deepcopy(self._variables),
            "pools": copy.deepcopy(self._pools),
            "schedules": copy.deepcopy(self._schedules),
            "blocks": copy.deepcopy(self._blocks),
            "edges": copy.deepcopy(self._edges),
            "external_ports": copy.deepcopy(self._external_ports),
            "input_mappings": copy.deepcopy(self._input_mappings),
            "output_mappings": copy.deepcopy(self._output_mappings),
        }

    @classmethod
    def from_ir(cls, ir: dict[str, Any]) -> CompositeBlueprint:
        """Hydrate a ``CompositeBlueprint`` from a canonical Rust ``des-ir`` dict."""
        bp = cls(str(ir["name"]))
        bp._global_imports = list(ir.get("global_imports", []))
        bp._pool_imports = list(ir.get("pool_imports", []))
        bp._variables = copy.deepcopy(ir.get("variables", []))
        bp._pools = copy.deepcopy(ir.get("pools", []))
        bp._schedules = copy.deepcopy(ir.get("schedules", []))
        bp._blocks = copy.deepcopy(ir.get("blocks", []))
        bp._edges = copy.deepcopy(ir.get("edges", []))
        bp._external_ports = copy.deepcopy(ir.get("external_ports", []))
        bp._input_mappings = copy.deepcopy(ir.get("input_mappings", []))
        bp._output_mappings = copy.deepcopy(ir.get("output_mappings", []))
        return bp
