# Proposal

## Why

Building discrete-event simulations (DES) for manufacturing, logistics, and operational systems is slow, error-prone, and poorly suited to AI agents because existing tools mix domain logic with simulation mechanics, rely on imperative callbacks or polling, and lack strict pre-run validation. `discrete-system-core` establishes an agent-friendly, high-performance Rust DES engine with an opinionated Python authoring layer and comprehensive agent-first documentation so both AI agents and engineers can build valid, infinitely scalable simulations rapidly.

## What Changes

- Introduce a 4-layer, composition-only discrete-event simulation architecture implemented in Rust (`crates/des-ir`, `crates/des-validator`, `crates/des-core`, `crates/des-py`) with a language-agnostic, serializable `ModelIR` and compiled Expression AST boundary.
- Define 8 encapsulated, single-responsibility flow primitives (`Source`, `Queue`, `Processor`, `Sink`, `Combiner`, `Splitter`, `Seize`, `Release`) plus `CompositeBlock` for fractal domain libraries (starting with manufacturing and logistics).
- Introduce zero-polling reactive flow control driven by static dependency extraction from Expression ASTs, with module-scoped `VariableStore` (and explicit opt-in global imports), `ResourcePool`, and atomic dynamic runtime mutations (rewiring edges, enabling/disabling blocks, resizing capacities, and swapping schedules/policies).
- Introduce a unified availability and exception engine supporting `Schedule` (9–5 shifts, breaks, vacations, staffing curves), `FailureModel` (MTBF/MTTR), `InterruptPolicy` (`FinishCurrent`, `PauseAndResume`, `AbortAndRequeue`, `AbortToException`), and `Exception` ports/signals.
- Add a 3-stage pre-run logical validator plus incremental runtime validation returning structured, actionable diagnostics.
- Add encapsulated per-block statistics with exact-at-any-tick virtual flush and a read-only Observability Module that precalculates core KPIs (efficiency, utilization, availability, throughput, latency, WIP, OEE, blocking/starvation ratios) and emits structured event traces.
- Add a decoupled visualization pipeline: the library exports a portable, versioned post-run `VizBundle` (keyframes, compact event deltas, `ModelIR`/`ModuleTree`, optional `(x, y)` layout hints, and KPI time-series), consumed by a separately deployable Level 2 interactive 2D replay viewer.
- Provide an opinionated, composition-only Python SDK (`python/des_framework`) that compiles 100% of logic to the Rust Expression AST (no runtime callbacks), alongside agent-first documentation, schemas, and cookbook patterns designed for rapid model construction.
- Ship open-source local agent tooling—portable Agent Skills (`des-setup`, `des-author`), a root `AGENTS.md` entry point, a `des init-agent` skill/config installer, and a lightweight local stdio MCP server (`des-mcp`)—so users with Antigravity, Claude Code, Codex, or other local agents can set up and code simulations out of the box.

## Capabilities

### New Capabilities

- `simulation-kernel`: Encapsulated Rust discrete-event kernel with integer-tick clock, optional calendar anchor, Future Event List, deterministic per-block RNG streams, and atomic runtime mutation queue.
- `flow-primitives`: The 8 composition-only flow blocks (`Source`, `Queue`, `Processor`, `Sink`, `Combiner`, `Splitter`, `Seize`, `Release`), typed input/output ports, offer/accept backpressure handshake, and `CompositeBlock` hierarchy.
- `reactive-control`: Zero-polling reactive subscription engine, compiled Expression AST, module-scoped `VariableStore` with explicit global imports, `ResourcePool`, and dynamic runtime rewiring, resizing, and policy/schedule swapping.
- `availability-and-exceptions`: Unified availability and interrupt subsystem covering `Schedule` (shifts, breaks, vacations, staffing profiles), `FailureModel` (calendar/busy/cycle MTBF and MTTR), `InterruptPolicy`, and `Exception` routing/signals.
- `model-validation`: Three-stage pre-run logical validator (structural, type/semantic/resource-leak, liveness/zero-time cycle) and incremental runtime validator with structured, agent-actionable error diagnostics.
- `observability-kpis`: Encapsulated per-block statistics with exact-at-any-tick virtual flush, warm-up reset, precalculated KPIs (efficiency, utilization, availability, throughput, latency, WIP, OEE, bottleneck ratios), composite rollups, and structured event traces.
- `visualization-engine`: Versioned post-run `VizBundle` export (keyframes, event deltas, module hierarchy, KPI time-series, optional layout hints) and a separately deployable Level 2 interactive 2D replay and KPI viewer.
- `python-authoring-and-docs`: Opinionated composition-only Python SDK over PyO3 compiling 100% to `ModelIR` + Expression AST, manufacturing/logistics library conventions, and agent-first documentation/recipes optimized for rapid simulation building.
- `agent-tooling-and-setup`: Open-source local agent onboarding via portable `SKILL.md` skills (`des-setup`, `des-author`), cross-agent installer (`des init-agent`), `AGENTS.md`, and a local stdio MCP server (`des-mcp`) for validation, execution, schema lookup, and environment checks.

### Modified Capabilities

<!-- None: greenfield repository with no existing specs. -->

## Impact

- **Repository structure**: Establishes the Cargo workspace (`crates/des-ir`, `crates/des-validator`, `crates/des-core`, `crates/des-py`, `crates/des-mcp`), Python packages (`python/des_framework`, `python/des_manufacturing`), separately deployable web viewer (`viz-viewer/`), portable agent skills (`skills/`), root `AGENTS.md`, and agent-facing documentation (`docs/`).
- **Cross-language ABI**: Establishes `ModelIR` (JSON/serde + typed Rust structs), the compiled Expression AST, and the versioned `VizBundle` schema as the permanent boundaries between the Rust core, host languages, MCP tools, and visualization viewers.
- **Dependencies**: Rust toolchain (`serde`, `thiserror`, deterministic PRNG, `pyo3`, stdio MCP JSON-RPC), Python 3.10+ (`maturin`, `pytest`), and a standalone static web frontend for `viz-viewer/`, with zero UI dependencies in the Rust core and zero runtime Python callbacks in the simulation hot loop.
