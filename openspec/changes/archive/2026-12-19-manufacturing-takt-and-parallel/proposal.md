# Proposal

## Why

Manufacturing engineers building assembly simulations need ready-made, reusable Rust blocks for parallel stations and pulsed (takt) assembly lines — including Stop-and-Fix (Andon) vs. Push-Through (traveled/outstanding work) behavior and developer-defined geometric/process constraints (such as PERT precedence graphs). Today, manufacturing blueprints only exist in Python (`python/des_manufacturing/`) and the Rust engine lacks event-driven takt synchronization, mid-work preemption with remaining-work carryover, and constraint-checked outstanding work.

## What Changes

- **New Rust crate `crates/des-manufacturing`**: Single source of truth for ready-made manufacturing blueprints built via composition over `des-ir` primitives:
  - Port the existing 5 Python blueprints (`Workstation`, `Buffer`, `AssemblyCell`, `QualityGate`, `OperatorShiftPool`) into Rust.
  - Add `ParallelStation` (Pattern A: 1 input routed across `N` parallel workstation lanes via configurable `RoutingPolicy` and merged to 1 output).
  - Add `TaktLine` and `EndOfLineReworkBay` builders with developer-defined `TaskGraph` (PERT / constraint DAG) configuration.
- **Minimal `des-ir`, `des-validator`, and `des-core` extensions for Takt & Task Constraints**:
  - Add declarative `TaktLineSpec`, `TaktMode` (`StopAndFix`, `PushThrough`), `CarryoverPolicy` (`EndOfLineOnly`, `DownstreamIfEligible`), and `TaskGraphSpec` (tasks, `HardPrecedence` edges, `BlocksAccess` geometric/process locks, and per-constraint `ViolationPolicy`: `ForceStopAndFix`, `TeardownPenalty`, `RouteToException`).
  - Add static validation in `des-validator` for PERT DAG acyclicity, valid task/station IDs, and compiled `Expr` durations/penalties.
  - Add a zero-polling, event-driven Takt coordinator in `des-core` with reactive Stop-and-Fix barriers, takt-tick preemption with remaining-work carryover, constraint evaluation at station entry/push/end-of-line, and Takt KPIs (`takt_cycles`, `andon_stop_ticks`, `andon_stop_count`, `traveled_work_ticks`, `traveled_work_entities`, `constraint_violations`, `eol_rework_ticks`).
- **Python & MCP integration**: Expose `des-manufacturing` builders through `des-py` so `python/des_manufacturing/` wraps the Rust crate without breaking existing Python APIs, and list the new blocks in `des-mcp` (`des_list_blocks`).

### Out of Scope

- Fork-join parallel work on a single entity (Pattern B); modeled as a single station or future separate change.
- Automated optimal PERT line balancing / solver algorithms (the developer supplies station assignments and constraint graphs manually).
- Live streaming visualization (existing static HTML `des diagram` and Level 2 `VizBundle` export remain the visualization targets).

## Capabilities

### New Capabilities

- `manufacturing-library`: Canonical Rust `des-manufacturing` blueprint library (`Workstation`, `Buffer`, `AssemblyCell`, `QualityGate`, `OperatorShiftPool`, `ParallelStation`, `TaktLine`, `EndOfLineReworkBay`) shared across Rust, Python (`des-py`), and `des-mcp`.
- `takt-line-execution`: Zero-polling event-driven pulsed/takt line execution, Stop-and-Fix vs. Push-Through carryover (`EndOfLineOnly` and `DownstreamIfEligible`), developer-defined `TaskGraph` (PERT precedence and geometric/process lock constraints), static validation, and Takt KPIs.

### Modified Capabilities

<!-- None: no existing main specs are modified. -->

## Impact

- **Workspace**: New member crate `crates/des-manufacturing` in root `Cargo.toml`.
- **Rust crates**: `des-ir` (schema + IR types + regenerated `docs/schema/model-ir.schema.json`), `des-validator` (takt & PERT validation), `des-core` (zero-polling takt coordinator, entity task-progress state, Takt KPIs), `des-py` (PyO3 bindings for `des-manufacturing`), `des-mcp` (`des_list_blocks` catalog).
- **Python SDK & Docs**: `python/des_manufacturing/` delegates to Rust via `des-py`; docs and `des diagram` updated to cover `ParallelStation` and `TaktLine`.
