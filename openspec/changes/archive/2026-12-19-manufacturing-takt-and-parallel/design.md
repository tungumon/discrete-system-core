# Design

## Context

See [proposal.md](proposal.md) for motivation and scope. Currently, `des-ir` defines 8 primitives (`Source`, `Queue`, `Processor`, `Sink`, `Combiner`, `Splitter`, `Seize`, `Release`) plus `Composite` blueprints, `des-core` executes them with a deterministic integer-tick FEL and zero polling, and `python/des_manufacturing/` holds 5 Python-only composite blueprints (`Workstation`, `Buffer`, `AssemblyCell`, `QualityGate`, `OperatorShiftPool`).

All non-negotiable framework constraints apply: composition only (no subclassing), 100% compiled `Expr` AST, strict encapsulation with `BTreeMap`/`BTreeSet` determinism, zero polling timers, and `#![deny(clippy::unwrap_used, clippy::expect_used)]` in production Rust code.

## Goals / Non-Goals

**Goals:**
- Establish `crates/des-manufacturing` as the single Rust source of truth for all manufacturing blueprints (`Workstation`, `Buffer`, `AssemblyCell`, `QualityGate`, `OperatorShiftPool`, `ParallelStation`, `TaktLine`, `EndOfLineReworkBay`).
- Compose `ParallelStation` (Pattern A) strictly from existing primitives with zero engine changes.
- Add minimal, zero-polling Takt coordination and declarative `TaskGraph` (PERT + geometric/process constraints) support to `des-ir`, `des-validator`, and `des-core`.
- Keep full parity across Rust, Python (`des-py` / `python/des_manufacturing`), `des-mcp`, and `des diagram`.

**Non-Goals:**
- Fork-join parallel work on a single entity (Pattern B).
- Automatic line-balancing solvers or PERT critical-path optimization.
- Changing existing non-takt primitive semantics or breaking existing `ModelIR` models (`schema_version` remains backwards-compatible via `#[serde(default)]` fields).

## Decisions

### Decision 1: `crates/des-manufacturing` as Pure `des-ir` Blueprint Builders
- **Choice**: Create `crates/des-manufacturing` depending only on `des-ir`. Every manufacturing block is a Rust builder function/struct returning a `CompositeBlueprintSpec` (or registering a `TaktLineSpec` + blueprint into a `ModelIR`).
- **Rationale**: Keeps `des-manufacturing` lightweight, testable independently of `des-core`, and trivially bindable in `des-py` (PyO3 returns JSON/dict IR that `python/des_manufacturing/` wraps into `CompositeBlueprint`) and `des-mcp`.
- **Alternative considered**: Putting builders directly in `des-core` or keeping them in Python. Rejected because `des-core` should remain domain-agnostic, and Python-only blocks aren't usable from Rust or future language bindings.

### Decision 2: `ParallelStation` (Pattern A) via Pure Composition
- **Choice**: Compose `ParallelStation` as:
  `in -> Queue("q", routing=policy) -> [lane_0 .. lane_{N-1} (Workstation)] -> Queue("merge", capacity=None) -> out`
  (with optional `exception` merge port when `exception_port = true`).
- **Rationale**: Reuses existing `RoutingPolicy` (`ShortestQueue`, `RoundRobin`, `FirstAvailable`, `Weighted`, `Conditional`, `ByEntityAttr`), schedules, failures, and operator pools with zero core engine changes.

### Decision 3: First-Class `TaktLineSpec` Coordinator vs. Composing Takt from `Schedule`s
- **Choice**: Add a declarative `TaktLineSpec` (referenced by a `BlockKind::TaktLine` or top-level coordinator list in `ModelIR`, compiled into an event-driven `TaktCoordinator` in `des-core`) alongside an `EndOfLineReworkBay` block/mode.
- **Rationale**:
  - A `Schedule` can pause a `Processor`, but cannot atomically shift `N` stations on one event, hold `N-1` finished stations reactively for an Andon `StopAndFix` barrier without polling, or preempt an in-progress task and attach remaining ticks + open task IDs to the entity.
  - A dedicated event-driven `TaktCoordinator` schedules exactly one `EventKind::TaktPulse { line_id }` per takt cycle on the FEL (zero polling). In `StopAndFix` (or when a `ForceStopAndFix` constraint triggers), if any station is still busy at `t_pulse`, the coordinator sets `awaiting_release = true` and performs the synchronized shift reactively in the completion handler of the last busy station.
- **Alternative considered**: Emulating takt with per-station `Schedule`s and polling timers. Rejected because polling violates a non-negotiable framework constraint and schedules cannot express cross-station reactive barriers or work-remaining preemption.

### Decision 4: Entity Task Ledger for `TaskGraph` / PERT & Geometric Constraints
- **Choice**: Attach an optional, deterministic `EntityTaskState` (`BTreeMap<TaskId, TaskProgress>` storing `status: Pending | InProgress | Completed | Blocked`, `remaining_ticks: u64`, `teardown_penalty_ticks: u64`) to entities entering a `TaktLine`.
  - When an entity enters a `TaktLine`, each task in `TaskGraphSpec` has its `duration: Expr` evaluated once deterministically using the engine's seeded RNG and stored as `remaining_ticks`.
  - At each station during a takt cycle:
    1. Eligible tasks (assigned to this station, plus carried-over tasks if `CarryoverPolicy::DownstreamIfEligible` and station is in `eligible_stations`) whose `HardPrecedence` prerequisites are all `Completed` execute sequentially within the takt window.
    2. When a task `B` completes and `BlocksAccess(closing=B, target=A)` exists while `A` is not `Completed`:
       - `ForceStopAndFix`: checked *before* `B` starts (or before leaving `A`'s station) to hold the takt pulse until `A` completes.
       - `TeardownPenalty(expr)`: evaluates `expr` and adds it to `A.teardown_penalty_ticks`, incrementing `constraint_violations`.
       - `RouteToException`: flags entity for immediate routing to the line's `exception` output port and increments `constraint_violations`.
    3. At `TaktPulse`: any `InProgress` task is preempted (`remaining_ticks = end_tick - now`), recorded as traveled work, and all entities shift from station `N-1` down to `0` atomically.
  - At `EndOfLineReworkBay`: processes all remaining open tasks (plus any accumulated `teardown_penalty_ticks`). If any open task has `can_do_at_eol == false`, increments `constraint_violations` and routes to `exception`.
- **Rationale**: Keeps entity attributes simple scalars (`Value` unchanged) while supporting arbitrary developer-defined PERT graphs cleanly and deterministically with `BTreeMap`.

### Decision 5: Backwards-Compatible IR & Visualization
- **Choice**: All new fields on `ModelIR` (`takt_lines` or `BlockKind::TaktLine`) use `#[serde(default)]` so existing IR JSON files remain 100% valid. Regenerate `docs/schema/model-ir.schema.json`. Update `python/des_framework/diagram.py` to render `TaktLine` and `ParallelStation` cleanly in both Block View and Process View.

## Risks / Trade-offs

- **Risk**: `TaktLine` blocked at its `out` port when downstream is full during a takt pulse.
  -> **Mitigation**: Treat a blocked `out` port as a reactive hold (same zero-polling mechanism as `StopAndFix`, recording `blocked_takt_ticks`) so entities are never dropped silently.
- **Risk**: Python `des_manufacturing` API drift when porting the 5 existing blueprints to Rust.
  -> **Mitigation**: Keep all existing Python tests in `tests/python/test_manufacturing.py` and `tests/python/test_e2e_manufacturing_benchmark.py` passing untouched as regression gates.
- **Risk**: High complexity in `TaktCoordinator` edge cases (e.g., `DownstreamIfEligible` with multiple open tasks + `HardPrecedence` + `BlocksAccess` interacting in one cycle).
  -> **Mitigation**: Strict TDD with deterministic unit tests for every mode/policy combination and `des-validator` checks rejecting contradictory constraint graphs up front.

## Migration Plan

1. Add `crates/des-manufacturing` to workspace `Cargo.toml` and port the 5 existing blueprints + `ParallelStation` (verified against existing Python tests).
2. Extend `des-ir`, `des-validator`, and `des-core` with `TaktLineSpec`, `TaskGraphSpec`, `TaktCoordinator`, and Takt KPIs.
3. Expose `des-manufacturing` through `des-py`, switch `python/des_manufacturing/` to wrap Rust, update `des-mcp` and `des diagram`, and regenerate `docs/schema/model-ir.schema.json`.
