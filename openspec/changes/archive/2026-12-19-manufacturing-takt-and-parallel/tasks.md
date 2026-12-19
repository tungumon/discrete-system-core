# Tasks

## 1. IR Schema & Static Validation for Takt Lines and PERT Task Graphs

- [x] 1.1 Write failing unit tests in `crates/des-ir` for `TaktLineSpec`, `TaktMode` (`StopAndFix`, `PushThrough`), `CarryoverPolicy` (`EndOfLineOnly`, `DownstreamIfEligible`), `TaskGraphSpec` (`TaskSpec`, `HardPrecedence`, `BlocksAccess`, `ViolationPolicy`), and `TaktLineKpi`, then implement the IR types with `#[serde(default)]` backwards compatibility and regenerate `docs/schema/model-ir.schema.json`; verify via `cargo test -p des-ir`.
- [x] 1.2 Write failing validation tests in `crates/des-validator` for PERT DAG cycle detection, unknown task/station references, `takt_time == 0`, missing exception port when `ViolationPolicy::RouteToException` or `can_do_at_eol == false` is used, and invalid task/penalty `Expr`s, then implement static validation rules; verify via `cargo test -p des-validator`.

## 2. Zero-Polling Takt Coordinator & Constraint Execution in `des-core`

- [x] 2.1 Write failing `des-core` tests for synchronized takt pulsing (fixed takt interval, `polling_events_count() == 0`), `StopAndFix` reactive Andon barrier (`andon_stop_count`, `andon_stop_ticks`), and downstream-blocked reactive hold, then implement `TaktCoordinator` and `EventKind::TaktPulse` in `des-core`; verify via `cargo test -p des-core`.
- [x] 2.2 Write failing `des-core` tests for `PushThrough` preemption with remaining-work carryover under both `CarryoverPolicy::EndOfLineOnly` and `CarryoverPolicy::DownstreamIfEligible` (including `EndOfLineReworkBay` processing), then implement entity `EntityTaskState` ledger and carryover execution; verify via `cargo test -p des-core`.
- [x] 2.3 Write failing `des-core` tests for `TaskGraph` constraints (`HardPrecedence`, `BlocksAccess` with `ForceStopAndFix`, `TeardownPenalty(Expr)`, and `RouteToException`, plus `can_do_at_eol == false`), then implement constraint evaluation and Takt KPIs (`takt_cycles`, `andon_stop_ticks`, `andon_stop_count`, `traveled_work_ticks`, `traveled_work_entities`, `constraint_violations`, `eol_rework_ticks`) in `observability.rs`; verify via `cargo test -p des-core`.

## 3. Canonical Rust `crates/des-manufacturing` Crate

- [x] 3.1 Scaffold `crates/des-manufacturing` in the workspace `Cargo.toml` with `#![deny(clippy::unwrap_used, clippy::expect_used)]` and write unit tests + implementations porting the 5 existing blueprints (`Workstation`, `Buffer`, `AssemblyCell`, `QualityGate`, `OperatorShiftPool`); verify via `cargo test -p des-manufacturing`.
- [x] 3.2 Write failing tests and implement `ParallelStation` (Pattern A: shared input queue + configurable `RoutingPolicy` -> `N` parallel workstation lanes -> merged output + optional exception port) via pure `CompositeBlueprintSpec` composition; verify via `cargo test -p des-manufacturing`.
- [x] 3.3 Write failing tests and implement `TaktLine`, `EndOfLineReworkBay`, and `TaskGraph` fluent builders in `crates/des-manufacturing` producing validated `ModelIR`-ready specs; verify end-to-end simulation tests in `cargo test -p des-manufacturing`.

## 4. Python Bindings, MCP Catalog, Diagram & Documentation

- [x] 4.1 Expose `des-manufacturing` builders and Takt KPIs in `crates/des-py` and update `python/des_manufacturing/` to wrap the Rust crate (adding `ParallelStation`, `TaktLine`, `EndOfLineReworkBay`, `TaskGraph`) while keeping existing Python tests green; verify via `VIRTUAL_ENV=.venv .venv/bin/maturin develop && .venv/bin/pytest`.
- [x] 4.2 Update `crates/des-mcp` (`des_list_blocks`) to document `ParallelStation`, `TaktLine`, and `EndOfLineReworkBay`, and update `python/des_framework/diagram.py` to render `TaktLine` and `ParallelStation` cleanly in Block View and Process View with unit tests; verify via `cargo test -p des-mcp && .venv/bin/pytest tests/python/test_diagram.py`.
- [x] 4.3 Document `des-manufacturing`, `ParallelStation`, `TaktLine`, and PERT `TaskGraph` constraints in `docs/cookbook/manufacturing-and-logistics.md` and `docs/reference/primitives-and-dsl.md`, including runnable examples verified by `tests/python/test_docs_examples.py`.

## 5. Full Workspace Verification & Coverage

- [x] 5.1 Run `cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` and `.venv/bin/pytest --cov=python/des_framework --cov=python/des_manufacturing`, verifying all tests pass, zero `.unwrap()`/`.expect()` in production Rust code, and >= 90% coverage across Rust and Python.
