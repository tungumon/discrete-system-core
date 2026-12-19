"""TaktLine, EndOfLineReworkBay, and PERT TaskGraph wrappers backed by Rust `des-manufacturing`."""

from __future__ import annotations

from typing import Any

from des_framework import CompositeBlueprint, FailureModel
from des_framework.blocks import _encode_failures
from des_framework.sealed import SealedMeta

from ._rust import _build_rust_blueprint, _duration_ir


class CarryoverPolicy:
    """Carryover policy constants for ``TaktLine`` in ``push_through`` mode."""

    END_OF_LINE_ONLY = "end_of_line_only"
    DOWNSTREAM_IF_ELIGIBLE = "downstream_if_eligible"


class ViolationPolicy:
    """Factory helpers for geometric/process constraint violation policies."""

    @staticmethod
    def force_stop_and_fix() -> dict[str, Any]:
        """Override Push-Through and hold the line reactively until the task completes."""
        return {"policy": "force_stop_and_fix"}

    @staticmethod
    def teardown_penalty(penalty: Any) -> dict[str, Any]:
        """Add ``penalty`` ticks of teardown/redo work when executing the blocked task later."""
        return {"policy": "teardown_penalty", "penalty": _duration_ir(penalty, "ViolationPolicy.teardown_penalty")}

    @staticmethod
    def route_to_exception() -> dict[str, Any]:
        """Flag the unit as unrecoverable and route it to the ``exception`` output port."""
        return {"policy": "route_to_exception"}


class TaskGraph(metaclass=SealedMeta):
    """Developer-defined PERT precedence and geometric access-lock constraint graph."""

    def __init__(self) -> None:
        self._tasks: list[dict[str, Any]] = []
        self._precedences: list[dict[str, Any]] = []
        self._access_locks: list[dict[str, Any]] = []

    def task(
        self,
        task_id: str,
        *,
        station: str,
        duration: Any,
        eligible_stations: list[str] | None = None,
        can_do_at_eol: bool = True,
    ) -> TaskGraph:
        """Register a work package assigned to ``station``."""
        self._tasks.append(
            {
                "id": task_id,
                "assigned_station": station,
                "duration": _duration_ir(duration, f"TaskGraph.task[{task_id!r}].duration"),
                "eligible_stations": list(eligible_stations or []),
                "can_do_at_eol": bool(can_do_at_eol),
            }
        )
        return self

    def hard_precedence(
        self,
        prerequisite: str,
        dependent: str,
        *,
        on_violation: dict[str, Any] | None = None,
    ) -> TaskGraph:
        """Require ``prerequisite`` to complete before ``dependent`` may start."""
        self._precedences.append(
            {
                "prerequisite": prerequisite,
                "dependent": dependent,
                "on_violation": on_violation,
            }
        )
        return self

    def blocks_access(
        self,
        closing_task: str,
        target_task: str,
        *,
        on_violation: dict[str, Any],
    ) -> TaskGraph:
        """Declare that completing ``closing_task`` while ``target_task`` is open blocks access."""
        self._access_locks.append(
            {
                "closing_task": closing_task,
                "target_task": target_task,
                "on_violation": on_violation,
            }
        )
        return self

    def to_ir(self) -> dict[str, Any]:
        """Serialize to ``TaskGraphSpec`` JSON dict."""
        return {
            "tasks": list(self._tasks),
            "precedences": list(self._precedences),
            "access_locks": list(self._access_locks),
        }


class EndOfLineReworkBay(metaclass=SealedMeta):
    """End-of-Line hospital bay specification for completing outstanding traveled work."""

    def __init__(self, capacity: int = 1, *, schedule: str | None = None) -> None:
        self.capacity = int(capacity)
        self.schedule = schedule

    def to_ir(self) -> dict[str, Any]:
        """Serialize to ``EndOfLineReworkSpec`` JSON dict."""
        return {"capacity": self.capacity, "schedule": self.schedule}


def TaktLine(
    name: str,
    *,
    takt_time: int,
    stations: list[dict[str, Any] | str],
    mode: str = "stop_and_fix",
    carryover: str = CarryoverPolicy.END_OF_LINE_ONLY,
    task_graph: TaskGraph | dict[str, Any] | None = None,
    eol_rework: EndOfLineReworkBay | dict[str, Any] | None = None,
    exception_port: bool = False,
    entity_type: str | None = None,
) -> CompositeBlueprint:
    """Create a pulsed ``TaktLine`` blueprint via Rust ``des-manufacturing``."""
    if mode == "stop_and_fix":
        mode_ir: dict[str, Any] = {"mode": "stop_and_fix"}
    elif mode == "push_through":
        mode_ir = {"mode": "push_through", "carryover": carryover}
    else:
        raise ValueError(f"Unknown TaktLine mode {mode!r}; expected 'stop_and_fix' or 'push_through'")

    stn_irs: list[dict[str, Any]] = []
    for stn in stations:
        if isinstance(stn, str):
            stn_irs.append({"id": stn, "duration": None, "schedule": None, "failures": []})
        else:
            dur = stn.get("duration")
            stn_irs.append(
                {
                    "id": stn["id"],
                    "duration": _duration_ir(dur, f"TaktLine[{name!r}].station[{stn['id']!r}].duration")
                    if dur is not None
                    else None,
                    "schedule": stn.get("schedule"),
                    "failures": _encode_failures(stn.get("failures")),
                }
            )

    tg_ir = task_graph.to_ir() if isinstance(task_graph, TaskGraph) else task_graph
    eol_ir = eol_rework.to_ir() if isinstance(eol_rework, EndOfLineReworkBay) else eol_rework

    payload: dict[str, Any] = {
        "blueprint_kind": "takt_line",
        "name": name,
        "takt_time": int(takt_time),
        "mode": mode_ir,
        "stations": stn_irs,
        "task_graph": tg_ir,
        "eol_rework": eol_ir,
        "exception_port": bool(exception_port),
        "entity_type": entity_type,
    }
    return _build_rust_blueprint(payload)
