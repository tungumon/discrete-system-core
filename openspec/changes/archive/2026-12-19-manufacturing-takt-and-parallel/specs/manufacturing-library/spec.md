# Spec Delta: Manufacturing Library

## Purpose

Defines the canonical Rust `des-manufacturing` crate that provides ready-made, composition-only manufacturing blueprints (`Workstation`, `Buffer`, `AssemblyCell`, `QualityGate`, `OperatorShiftPool`, `ParallelStation`, `TaktLine`, and `EndOfLineReworkBay`) shared across Rust, Python (`des-py`), and `des-mcp`.

## ADDED Requirements

### Requirement: Canonical Rust Manufacturing Crate
The workspace SHALL include a `crates/des-manufacturing` crate that constructs all ready-made manufacturing blocks as `des-ir` `CompositeBlueprintSpec` or `ModelIR`-compatible specs using composition only, with `#![deny(clippy::unwrap_used, clippy::expect_used)]` enforced in production code.

#### Scenario: Existing manufacturing blueprints ported to Rust
- **WHEN** a Rust or Python caller constructs `Workstation`, `Buffer`, `AssemblyCell`, `QualityGate`, or `OperatorShiftPool`
- **THEN** the blueprint is produced by `des-manufacturing` with identical port contracts and deterministic IR structure, and `python/des_manufacturing/` preserves backwards-compatible call signatures.

### Requirement: Parallel Station Blueprint (Pattern A)
`des-manufacturing` SHALL provide a `ParallelStation` blueprint builder that routes each incoming entity to one of `N` (`N >= 1`) parallel workstation lanes via a configurable `RoutingPolicy` (defaulting to `ShortestQueue`) and merges all lane outputs to a single exposed output port without introducing new core engine primitives.

#### Scenario: Parallel lanes scale throughput and merge outputs
- **WHEN** a `ParallelStation` with `lanes = 3`, a shared input queue, and per-lane `Workstation` duration `30` ticks receives entities every `10` ticks
- **THEN** entities are dispatched across all 3 lanes concurrently, each entity is processed by exactly one lane, and all completed entities exit through the single exposed `out` port.

#### Scenario: Heterogeneous lane configurations and optional exception port
- **WHEN** a `ParallelStation` is configured with per-lane schedules, failures, or operator pools and `exception_port = true`
- **THEN** each lane preserves its independent availability/failure behavior and all lane exception outputs are routed to a single exposed `exception` output port.

### Requirement: Takt Line and End-of-Line Rework Bay Builders
`des-manufacturing` SHALL provide `TaktLine` and `EndOfLineReworkBay` builders that assemble a pulsed multi-station line with optional task/PERT constraints and an optional end-of-line hospital bay for outstanding work.

#### Scenario: TaktLine exposes standard flow and exception ports
- **WHEN** a developer instantiates a `TaktLine` with `N` stations and an optional `EndOfLineReworkBay`
- **THEN** the resulting blueprint exposes standard `in` and `out` ports (plus an optional `exception` port when constraint violations route to exception) so it composes seamlessly with `Source`, `Queue`, `ParallelStation`, `QualityGate`, and `Sink`.

### Requirement: Cross-Language and MCP Discovery
`des-py` SHALL expose the `des-manufacturing` blueprint builders to Python, and `des-mcp` (`des_list_blocks`) SHALL list `ParallelStation`, `TaktLine`, and `EndOfLineReworkBay` alongside existing blocks.

#### Scenario: Agent discovers new manufacturing blocks via MCP
- **WHEN** an agent invokes `des_list_blocks` on `des-mcp`
- **THEN** the response includes `ParallelStation`, `TaktLine`, and `EndOfLineReworkBay` with their required parameters, ports, and composition summaries.
