"""Encapsulated Python wrapper over the native Rust PySimulation handle."""

from __future__ import annotations

import json
from typing import Any

from . import _native
from .availability import RuntimeCommand
from .sealed import SealedMeta


class Simulation(metaclass=SealedMeta):
    """Live simulation handle executing entirely inside the compiled Rust kernel."""

    def __init__(self, native_sim: _native.PySimulation) -> None:
        object.__setattr__(self, "_native", native_sim)

    def run_until(self, stop_tick: int) -> None:
        """Advance the simulation deterministically until ``stop_tick`` (GIL released)."""
        self._native.run_until(int(stop_tick))

    def now(self) -> int:
        """Return the current integer simulation clock tick."""
        return int(self._native.now())

    def polling_events_count(self) -> int:
        """Return the total number of polling events executed (always ``0``)."""
        return int(self._native.polling_events_count())

    def exception_events_count(self) -> int:
        """Return the total number of raised exception events."""
        return int(self._native.exception_events_count())

    def enable_tracing(self, enabled: bool = True) -> None:
        """Enable or disable structured event trace recording."""
        self._native.enable_tracing(bool(enabled))

    def reset_stats(self, at_tick: int) -> None:
        """Reset all block and pool statistics at warm-up tick ``at_tick``."""
        self._native.reset_stats(int(at_tick))

    def enqueue_command(self, command: RuntimeCommand | dict[str, Any]) -> None:
        """Enqueue a dynamic runtime mutation command for atomic application between ticks."""
        payload = command.to_ir() if isinstance(command, RuntimeCommand) else command
        self._native.enqueue_command_json(json.dumps(payload))

    def rejected_commands(self) -> list[dict[str, Any]]:
        """Return diagnostics for any rejected dynamic runtime commands."""
        return json.loads(self._native.rejected_commands_json())

    def block_kpis(self, block_path: str) -> dict[str, Any] | None:
        """Return exact-at-current-tick KPI snapshot for ``block_path``."""
        raw = self._native.block_kpis_json(block_path)
        return json.loads(raw) if raw is not None else None

    def module_kpis(self, module_path: str) -> dict[str, Any] | None:
        """Return rolled-up KPI snapshot for composite module ``module_path``."""
        raw = self._native.module_kpis_json(module_path)
        return json.loads(raw) if raw is not None else None

    def pool_kpis(self, pool_key: str) -> dict[str, Any] | None:
        """Return KPI snapshot for resource pool ``pool_key``."""
        raw = self._native.pool_kpis_json(pool_key)
        return json.loads(raw) if raw is not None else None

    def all_kpis(self) -> dict[str, Any]:
        """Return all block, module, and pool KPI snapshots."""
        return json.loads(self._native.all_kpis_json())

    def trace(
        self,
        block_prefix: str | None = None,
        from_tick: int | None = None,
        to_tick: int | None = None,
    ) -> list[dict[str, Any]]:
        """Return structured trace events optionally filtered by block prefix and tick bounds."""
        return json.loads(self._native.trace_json(block_prefix, from_tick, to_tick))

    def sink_count(self, sink_path: str) -> int | None:
        """Return the number of entities exited at ``sink_path``."""
        return self._native.sink_count(sink_path)

    def variable_value(self, module_path: str, name: str) -> Any:
        """Return the unwrapped scalar value of variable ``name`` in ``module_path``."""
        raw = self._native.variable_value_json(module_path, name)
        if raw is None:
            return None
        tagged = json.loads(raw)
        if isinstance(tagged, dict) and "type" in tagged and "value" in tagged:
            return tagged["value"]
        return tagged

    def enable_viz_recording(
        self,
        *,
        keyframe_interval: int = 100,
        start_tick: int | None = None,
        end_tick: int | None = None,
        module_prefix: str | None = None,
    ) -> None:
        """Enable keyframe-indexed post-run Level 2 ``VizBundle`` recording."""
        self._native.enable_viz_recording(
            int(keyframe_interval),
            int(start_tick) if start_tick is not None else None,
            int(end_tick) if end_tick is not None else None,
            module_prefix,
        )

    def export_viz_bundle(self, path: Any = None) -> dict[str, Any]:
        """Export the recorded ``VizBundle`` dict and optionally write pretty JSON to ``path``."""
        raw = self._native.export_viz_bundle_json()
        if raw is None:
            raise RuntimeError("Visualization recording was not enabled; call enable_viz_recording() first.")
        bundle: dict[str, Any] = json.loads(raw)
        if path is not None:
            from pathlib import Path

            out_path = Path(path)
            out_path.parent.mkdir(parents=True, exist_ok=True)
            out_path.write_text(json.dumps(bundle, indent=2), encoding="utf-8")
        return bundle
