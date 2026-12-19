"""Availability schedules, failure models, policies, and dynamic runtime commands."""

from __future__ import annotations

import copy
from typing import Any

from .expr import coerce_expr
from .sealed import SealedMeta, reject_callable

WEEKDAYS_WORK = ["mon", "tue", "wed", "thu", "fri"]


class InterruptPolicy:
    """Policy string constants governing behavior on shift ends, breaks, and breakdowns."""

    FINISH_CURRENT = "finish_current"
    PAUSE_AND_RESUME = "pause_and_resume"
    ABORT_AND_REQUEUE = "abort_and_requeue"
    ABORT_TO_EXCEPTION = "abort_to_exception"


class TransitionPolicy:
    """Policy string constants governing in-flight work during capacity shrink or disconnect."""

    DRAIN = "drain"
    PREEMPT = "preempt"


class QueueDiscipline(metaclass=SealedMeta):
    """Pluggable ordering policy for ``Queue`` blocks."""

    def __init__(self, spec: dict[str, Any]) -> None:
        object.__setattr__(self, "_spec", copy.deepcopy(spec))

    def to_ir(self) -> dict[str, Any]:
        """Return the ``des-ir`` JSON representation."""
        return copy.deepcopy(self._spec)

    @staticmethod
    def fifo() -> QueueDiscipline:
        """First-in, first-out."""
        return QueueDiscipline({"discipline": "fifo"})

    @staticmethod
    def lifo() -> QueueDiscipline:
        """Last-in, first-out."""
        return QueueDiscipline({"discipline": "lifo"})

    @staticmethod
    def priority(attr: str, ascending: bool = True) -> QueueDiscipline:
        """Order by entity attribute ``attr``."""
        return QueueDiscipline({"discipline": "priority", "attr": attr, "ascending": ascending})

    @staticmethod
    def shortest_processing_time(attr: str) -> QueueDiscipline:
        """Order by ascending estimated processing duration attribute ``attr``."""
        return QueueDiscipline({"discipline": "shortest_processing_time", "attr": attr})


class RoutingPolicy(metaclass=SealedMeta):
    """Output port routing strategy selecting among outgoing edges."""

    def __init__(self, spec: dict[str, Any]) -> None:
        object.__setattr__(self, "_spec", copy.deepcopy(spec))

    def to_ir(self) -> dict[str, Any]:
        """Return the ``des-ir`` JSON representation."""
        return copy.deepcopy(self._spec)

    @staticmethod
    def first_available() -> RoutingPolicy:
        """Select the first ready downstream edge in declaration order."""
        return RoutingPolicy({"policy": "first_available"})

    @staticmethod
    def round_robin() -> RoutingPolicy:
        """Cycle fairly across outgoing edges."""
        return RoutingPolicy({"policy": "round_robin"})

    @staticmethod
    def shortest_queue() -> RoutingPolicy:
        """Prefer the ready downstream block with lowest current occupancy."""
        return RoutingPolicy({"policy": "shortest_queue"})

    @staticmethod
    def weighted(weights: list[float]) -> RoutingPolicy:
        """Deterministic weighted routing across outgoing edges."""
        return RoutingPolicy({"policy": "weighted", "weights": [float(w) for w in weights]})

    @staticmethod
    def conditional(
        routes: list[tuple[Any, int]],
        fallback: int | None = None,
    ) -> RoutingPolicy:
        """Select the target edge index of the first matching compiled predicate."""
        encoded = [
            {"cond": coerce_expr(cond, f"route[{i}].cond").to_ir(), "target_edge_index": int(idx)}
            for i, (cond, idx) in enumerate(routes)
        ]
        return RoutingPolicy({"policy": "conditional", "routes": encoded, "fallback": fallback})

    @staticmethod
    def by_entity_attr(
        attr: str,
        mapping: dict[str, int],
        fallback: int | None = None,
    ) -> RoutingPolicy:
        """Route based on the stringified value of an entity attribute."""
        return RoutingPolicy(
            {
                "policy": "by_entity_attr",
                "attr": attr,
                "mapping": {str(k): int(v) for k, v in mapping.items()},
                "fallback": fallback,
            }
        )


class CalendarAnchor(metaclass=SealedMeta):
    """Maps integer simulation ticks to UTC wall-clock calendar timestamps."""

    def __init__(self, start_utc: str, tick_unit: str = "minute") -> None:
        self.start_utc = start_utc
        self.tick_unit = tick_unit

    def to_ir(self) -> dict[str, Any]:
        """Return the ``des-ir`` JSON representation."""
        return {"start_utc": self.start_utc, "tick_unit": self.tick_unit}


class Schedule(metaclass=SealedMeta):
    """Event-driven availability schedule combining shifts, breaks, blackouts, and intervals."""

    def __init__(self, schedule_id: str, default_available: bool = False) -> None:
        self.id = schedule_id
        self.default_available = default_available
        self._rules: list[dict[str, Any]] = []

    def weekly_shift(
        self,
        start_minute: int,
        end_minute: int,
        days: list[str] | None = None,
        capacity: int | None = None,
    ) -> Schedule:
        """Add a recurring weekly active shift (minutes after midnight UTC)."""
        self._rules.append(
            {
                "kind": "weekly_shift",
                "days": list(days if days is not None else WEEKDAYS_WORK),
                "start_minute": int(start_minute),
                "end_minute": int(end_minute),
                "capacity": int(capacity) if capacity is not None else None,
            }
        )
        return self

    def weekly_break(
        self,
        start_minute: int,
        end_minute: int,
        days: list[str] | None = None,
    ) -> Schedule:
        """Add a recurring intra-shift break forcing unavailability."""
        self._rules.append(
            {
                "kind": "weekly_break",
                "days": list(days if days is not None else WEEKDAYS_WORK),
                "start_minute": int(start_minute),
                "end_minute": int(end_minute),
            }
        )
        return self

    def blackout_date(self, date_iso: str) -> Schedule:
        """Mark a full UTC calendar date (``YYYY-MM-DD``) unavailable."""
        self._rules.append({"kind": "blackout_date", "date": date_iso})
        return self

    def blackout_range(self, start_tick: int, end_tick: int) -> Schedule:
        """Mark an explicit tick interval ``[start_tick, end_tick)`` unavailable."""
        self._rules.append(
            {
                "kind": "blackout_range",
                "start_tick": int(start_tick),
                "end_tick": int(end_tick),
            }
        )
        return self

    def periodic_interval(
        self,
        active_ticks: int,
        off_ticks: int,
        offset_ticks: int = 0,
    ) -> Schedule:
        """Add a repeating tick-relative active/off cycle usable without a ``CalendarAnchor``."""
        self._rules.append(
            {
                "kind": "periodic_interval",
                "active_ticks": int(active_ticks),
                "off_ticks": int(off_ticks),
                "offset_ticks": int(offset_ticks),
            }
        )
        return self

    def to_ir(self) -> dict[str, Any]:
        """Return the ``des-ir`` JSON representation."""
        return {
            "id": self.id,
            "rules": copy.deepcopy(self._rules),
            "default_available": self.default_available,
        }


class FailureModel(metaclass=SealedMeta):
    """Composable breakdown and repair controller attached to a ``Processor`` or pool."""

    def __init__(self, spec: dict[str, Any]) -> None:
        object.__setattr__(self, "_spec", copy.deepcopy(spec))

    def to_ir(self) -> dict[str, Any]:
        """Return the ``des-ir`` JSON representation."""
        return copy.deepcopy(self._spec)

    @staticmethod
    def calendar_time(
        failure_id: str,
        mtbf: Any,
        mttr: Any,
        maintenance_pool: str | None = None,
        maintenance_units: int = 1,
    ) -> FailureModel:
        """Trigger failures based on elapsed wall-clock ticks."""
        reject_callable(mtbf, "mtbf")
        reject_callable(mttr, "mttr")
        return FailureModel(
            {
                "id": failure_id,
                "trigger": {"kind": "calendar_time", "mtbf": coerce_expr(mtbf, "mtbf").to_ir()},
                "mttr": coerce_expr(mttr, "mttr").to_ir(),
                "maintenance_pool": maintenance_pool,
                "maintenance_units": int(maintenance_units),
            }
        )

    @staticmethod
    def busy_time(
        failure_id: str,
        mtbf: Any,
        mttr: Any,
        maintenance_pool: str | None = None,
        maintenance_units: int = 1,
    ) -> FailureModel:
        """Trigger failures based on accumulated active busy ticks."""
        reject_callable(mtbf, "mtbf")
        reject_callable(mttr, "mttr")
        return FailureModel(
            {
                "id": failure_id,
                "trigger": {"kind": "busy_time", "mtbf": coerce_expr(mtbf, "mtbf").to_ir()},
                "mttr": coerce_expr(mttr, "mttr").to_ir(),
                "maintenance_pool": maintenance_pool,
                "maintenance_units": int(maintenance_units),
            }
        )

    @staticmethod
    def cycle_count(
        failure_id: str,
        cycles_between_failures: Any,
        mttr: Any,
        maintenance_pool: str | None = None,
        maintenance_units: int = 1,
    ) -> FailureModel:
        """Trigger failures every N completed processing cycles."""
        reject_callable(cycles_between_failures, "cycles_between_failures")
        reject_callable(mttr, "mttr")
        return FailureModel(
            {
                "id": failure_id,
                "trigger": {
                    "kind": "cycle_count",
                    "cycles_between_failures": coerce_expr(
                        cycles_between_failures, "cycles_between_failures"
                    ).to_ir(),
                },
                "mttr": coerce_expr(mttr, "mttr").to_ir(),
                "maintenance_pool": maintenance_pool,
                "maintenance_units": int(maintenance_units),
            }
        )


class RuntimeCommand(metaclass=SealedMeta):
    """Atomic dynamic topology, capacity, schedule, or policy mutation command."""

    def __init__(self, spec: dict[str, Any]) -> None:
        object.__setattr__(self, "_spec", copy.deepcopy(spec))

    def to_ir(self) -> dict[str, Any]:
        """Return the ``des-ir`` JSON representation."""
        return copy.deepcopy(self._spec)

    @staticmethod
    def connect(
        from_block: str,
        from_port: str,
        to_block: str,
        to_port: str,
        active: bool = True,
    ) -> RuntimeCommand:
        """Connect or reactivate a directed edge between existing ports."""
        return RuntimeCommand(
            {
                "cmd": "connect",
                "edge": {
                    "from_block": from_block,
                    "from_port": from_port,
                    "to_block": to_block,
                    "to_port": to_port,
                    "active": active,
                },
            }
        )

    @staticmethod
    def disconnect(
        from_block: str,
        from_port: str,
        to_block: str,
        to_port: str,
        transition_policy: str = TransitionPolicy.DRAIN,
    ) -> RuntimeCommand:
        """Disconnect an active directed edge."""
        return RuntimeCommand(
            {
                "cmd": "disconnect",
                "from_block": from_block,
                "from_port": from_port,
                "to_block": to_block,
                "to_port": to_port,
                "transition_policy": transition_policy,
            }
        )

    @staticmethod
    def set_enabled(
        block: str,
        enabled: bool,
        transition_policy: str = TransitionPolicy.DRAIN,
    ) -> RuntimeCommand:
        """Enable or disable an existing block."""
        return RuntimeCommand(
            {
                "cmd": "set_enabled",
                "block": block,
                "enabled": bool(enabled),
                "transition_policy": transition_policy,
            }
        )

    @staticmethod
    def set_capacity(
        target: str,
        capacity: int,
        is_pool: bool = False,
        transition_policy: str = TransitionPolicy.DRAIN,
    ) -> RuntimeCommand:
        """Resize capacity of a Queue, Processor, or ResourcePool."""
        return RuntimeCommand(
            {
                "cmd": "set_capacity",
                "target": target,
                "is_pool": bool(is_pool),
                "capacity": int(capacity),
                "transition_policy": transition_policy,
            }
        )

    @staticmethod
    def swap_schedule(
        target: str,
        schedule: str | None,
        is_pool: bool = False,
    ) -> RuntimeCommand:
        """Swap the availability schedule attached to a Processor or ResourcePool."""
        return RuntimeCommand(
            {
                "cmd": "swap_schedule",
                "target": target,
                "is_pool": bool(is_pool),
                "schedule": schedule,
            }
        )

    @staticmethod
    def swap_routing(
        block: str,
        port: str,
        routing: RoutingPolicy,
    ) -> RuntimeCommand:
        """Swap the routing policy on an output port."""
        return RuntimeCommand(
            {
                "cmd": "swap_routing",
                "block": block,
                "port": port,
                "routing": routing.to_ir(),
            }
        )

    @staticmethod
    def swap_discipline(
        block: str,
        discipline: QueueDiscipline,
    ) -> RuntimeCommand:
        """Swap the dequeue discipline on a Queue."""
        return RuntimeCommand(
            {
                "cmd": "swap_discipline",
                "block": block,
                "discipline": discipline.to_ir(),
            }
        )
