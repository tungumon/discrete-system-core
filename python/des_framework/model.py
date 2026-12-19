"""Model builder and immutable CompiledModel producing validated ModelIR JSON."""

from __future__ import annotations

import copy
import json
from typing import Any

from . import _native
from .availability import CalendarAnchor, FailureModel, RuntimeCommand, Schedule, TransitionPolicy
from .blocks import CompositeInstance, _encode_failures
from .blueprint import CompositeBlueprint
from .errors import ValidationError
from .expr import _value_to_ir
from .sealed import SealedMeta
from .simulation import Simulation

SCHEMA_VERSION = "1.0.0"


class CompiledModel(metaclass=SealedMeta):
    """Immutable, validated simulation model ready for deterministic multi-seed runs."""

    def __init__(self, ir_json: str) -> None:
        report = json.loads(_native.validate_ir_json(ir_json))
        if any(d.get("severity") == "error" for d in report.get("diagnostics", [])):
            raise ValidationError(report)
        object.__setattr__(self, "_ir_json", ir_json)
        object.__setattr__(self, "_report", report)

    def __setattr__(self, name: str, value: Any) -> None:
        raise AttributeError("CompiledModel is immutable; edit the source Model and call build() again.")

    @classmethod
    def from_ir_json(cls, ir_json: str) -> CompiledModel:
        """Validate and load a ``CompiledModel`` directly from a ``ModelIR`` JSON string."""
        return cls(ir_json)

    def to_ir_json(self) -> str:
        """Return the canonical ``ModelIR`` JSON string."""
        return self._ir_json

    def to_ir(self) -> dict[str, Any]:
        """Return a deep-copied dictionary parsed from ``ModelIR`` JSON."""
        return json.loads(self._ir_json)

    def diagnostics(self) -> list[dict[str, Any]]:
        """Return any warning diagnostics produced during compilation."""
        return copy.deepcopy(self._report.get("diagnostics", []))

    def create_simulation(self, seed: int = 0) -> Simulation:
        """Instantiate a fresh Rust ``Simulation`` paused at tick ``0``."""
        try:
            native_sim = _native.PySimulation.from_ir_json(self._ir_json, int(seed))
        except ValueError as exc:
            try:
                report = json.loads(str(exc))
            except json.JSONDecodeError:
                raise
            raise ValidationError(report) from exc
        return Simulation(native_sim)

    def run(
        self,
        until: int,
        seed: int = 0,
        *,
        enable_tracing: bool = False,
        warmup_until: int | None = None,
    ) -> Simulation:
        """Compile and run the simulation until ``until`` ticks with deterministic ``seed``."""
        sim = self.create_simulation(seed=seed)
        if enable_tracing:
            sim.enable_tracing(True)
        if warmup_until is not None:
            sim.run_until(int(warmup_until))
            sim.reset_stats(int(warmup_until))
        sim.run_until(int(until))
        return sim

    def export_diagram(
        self,
        output_path: Any,
        *,
        include_validation: bool = True,
        title: str | None = None,
        view: str = "block",
        max_revisits: int = 2,
    ) -> Any:
        """Write a self-contained static HTML architecture diagram to ``output_path``."""
        from .diagram import export_diagram

        return export_diagram(
            self,
            output_path,
            include_validation=include_validation,
            title=title,
            view=view,
            max_revisits=max_revisits,
        )


class Model(metaclass=SealedMeta):
    """Mutable authoring builder that compiles into an immutable :class:`CompiledModel`."""

    def __init__(
        self,
        name: str,
        *,
        calendar_anchor: CalendarAnchor | None = None,
    ) -> None:
        self.name = name
        self._calendar_anchor = calendar_anchor
        self._entity_schemas: dict[str, dict[str, Any]] = {}
        self._variables: list[dict[str, Any]] = []
        self._pools: list[dict[str, Any]] = []
        self._schedules: list[dict[str, Any]] = []
        self._blueprints: dict[str, dict[str, Any]] = {}
        self._blocks: list[dict[str, Any]] = []
        self._edges: list[dict[str, Any]] = []
        self._scheduled_commands: list[dict[str, Any]] = []

    def entity_schema(self, name: str, attributes: dict[str, str]) -> Model:
        """Declare static attribute types for an entity type name."""
        self._entity_schemas[name] = {"name": name, "attributes": dict(attributes)}
        return self

    def variable(self, name: str, var_type: str, initial: Any) -> Model:
        """Declare a model-root global variable."""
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
    ) -> Model:
        """Declare a model-root global resource pool."""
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

    def schedule(self, schedule: Schedule) -> Model:
        """Declare an availability schedule usable by blocks and pools."""
        self._schedules.append(schedule.to_ir())
        return self

    def register_blueprint(self, blueprint: CompositeBlueprint) -> Model:
        """Register a ``CompositeBlueprint`` (and any nested blueprints it uses)."""
        self._blueprints[blueprint.name] = blueprint.to_ir()
        for name, nested in blueprint.nested_blueprints().items():
            self._blueprints[name] = nested.to_ir()
        return self

    def add(self, block: Any) -> Model:
        """Add a top-level primitive or ``CompositeInstance`` block."""
        if isinstance(block, CompositeInstance):
            self.register_blueprint(block.blueprint)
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
    ) -> Model:
        """Connect an output port to an input port in the root model."""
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

    def schedule_command(self, at_tick: int, command: RuntimeCommand | dict[str, Any]) -> Model:
        """Schedule a dynamic runtime mutation command at ``at_tick``."""
        cmd_ir = command.to_ir() if isinstance(command, RuntimeCommand) else copy.deepcopy(command)
        self._scheduled_commands.append({"at_tick": int(at_tick), "command": cmd_ir})
        return self

    def to_ir(self) -> dict[str, Any]:
        """Serialize the current model specification into a deterministic ``ModelIR`` dict."""
        return {
            "schema_version": SCHEMA_VERSION,
            "name": self.name,
            "calendar_anchor": self._calendar_anchor.to_ir() if self._calendar_anchor else None,
            "entity_schemas": copy.deepcopy(dict(sorted(self._entity_schemas.items()))),
            "variables": copy.deepcopy(self._variables),
            "pools": copy.deepcopy(self._pools),
            "schedules": copy.deepcopy(self._schedules),
            "blueprints": copy.deepcopy(dict(sorted(self._blueprints.items()))),
            "blocks": copy.deepcopy(self._blocks),
            "edges": copy.deepcopy(self._edges),
            "scheduled_commands": copy.deepcopy(self._scheduled_commands),
        }

    def to_ir_json(self) -> str:
        """Serialize the current model into canonical ``ModelIR`` JSON."""
        return json.dumps(self.to_ir(), sort_keys=True)

    def validate(self) -> dict[str, Any]:
        """Run the 3-stage Rust validator and return the full ``ValidationReport`` dict."""
        return json.loads(_native.validate_ir_json(self.to_ir_json()))

    def build(self) -> CompiledModel:
        """Validate and compile into an immutable :class:`CompiledModel`."""
        return CompiledModel(self.to_ir_json())

    def export_diagram(
        self,
        output_path: Any,
        *,
        include_validation: bool = True,
        title: str | None = None,
        view: str = "block",
        max_revisits: int = 2,
    ) -> Any:
        """Write a self-contained static HTML architecture diagram to ``output_path``."""
        from .diagram import export_diagram

        return export_diagram(
            self,
            output_path,
            include_validation=include_validation,
            title=title,
            view=view,
            max_revisits=max_revisits,
        )
