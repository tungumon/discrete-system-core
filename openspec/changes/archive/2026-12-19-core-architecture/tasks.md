# Tasks

## 1. Workspace & Crate Scaffolding

- [x] 1.1 Initialize Cargo workspace with `crates/des-ir`, `crates/des-validator`, `crates/des-core`, `crates/des-py`, and `crates/des-mcp` plus Python package scaffolding (`python/des_framework`, `python/des_manufacturing`, `pyproject.toml`), and verify `cargo check --workspace` succeeds
- [x] 1.2 Configure workspace linting and encapsulation guardrails (`#![deny(missing_docs)]` on public APIs, strict `pub(crate)` internal boundaries) and verify `cargo clippy --workspace --all-targets` passes cleanly

## 2. ModelIR & Expression AST (`des-ir`)

- [x] 2.1 Define opaque ID types, `ModelIR` schema (blocks, composite blueprints, typed ports, edges, scoped variables, global imports, resource pools, schedules, failure models, policies), and `serde` JSON serialization in `crates/des-ir`, verified by round-trip JSON unit tests (`cargo test -p des-ir`)
- [x] 2.2 Define the typed Expression AST (`Expr`), `Effect` actions, and static dependency-extraction helper (`extract_dependencies`) in `crates/des-ir`, verified by unit tests covering arithmetic, boolean, attribute/variable/pool refs, and dependency sets (`cargo test -p des-ir`)
- [x] 2.3 Add JSON Schema export for `ModelIR` and generate `docs/schema/model-ir.schema.json` plus `docs/reference/model-ir.md`, verified by a test confirming the exported schema validates sample IR documents

## 3. Three-Stage Logical Validator (`des-validator`)

- [x] 3.1 Implement structured `Diagnostic` types (stable error codes, severity, module/block/port path, message, remediation hint) and Stage 1 structural validation (required ports, edge directionality, composite mappings, reachability), verified by unit tests (`cargo test -p des-validator`)
- [x] 3.2 Implement Stage 2 semantic validation (Expression AST type checking, entity schema matching, lexical variable scope & explicit global import enforcement, `Seize`/`Release` balance) and verify with positive/negative unit tests (`cargo test -p des-validator`)
- [x] 3.3 Implement Stage 3 liveness validation (static deadlock and zero-time feedback cycle detection) and incremental runtime edge validator, verified by cycle and deadlock unit tests (`cargo test -p des-validator`)
- [x] 3.4 Document all validator error codes and remediation patterns in `docs/reference/diagnostics.md` generated/checked against `DiagnosticCode` variants, verified by a doc-sync test in `des-validator`

## 4. Simulation Kernel & Reactive Engine (`des-core`)

- [x] 4.1 Implement `Tick` integer clock, optional `CalendarAnchor`, deterministic `(Tick, priority, sequence_id)` Future Event List, isolated per-block seeded RNG streams, and private dense arenas in `crates/des-core`, verified by determinism and calendar-mapping unit tests (`cargo test -p des-core`)
- [x] 4.2 Implement the Expression AST evaluator, lexically scoped `VariableStore` (with explicit global imports), `SubscriptionTable`, and zero-polling `Signal` dispatch, verified by unit tests proving only subscribed ports wake on variable mutations
- [x] 4.3 Implement `ResourcePool` (priority/FIFO waitlists, capacity tracking) and atomic `SimCommand` execution (`Connect`, `Disconnect`, `SetEnabled`, `SetCapacity`, `SwapSchedule`, `SwapPolicy`) with incremental validation and `Drain`/`Preempt` transition policies, verified by unit tests (`cargo test -p des-core`)

## 5. Flow Primitives & Composite Flattening (`des-core`)

- [x] 5.1 Implement `OutputPort` / `InputPort` offer/accept handshake with automatic backpressure, `RoutingPolicy`, and `Guard` evaluation, verified by blocking/unblocking unit tests without polling
- [x] 5.2 Implement `Source`, `Queue` (pluggable `QueueDiscipline`), `Processor` (dynamic duration, concurrency), and `Sink`, verified by unit tests covering dynamic duration, backpressure, and queue disciplines (`cargo test -p des-core`)
- [x] 5.3 Implement zero-time `Combiner` (container kitting & transform assembly), `Splitter` (lossless unpack & disassembly), `Seize`, and `Release` blocks, verified by unit tests for kitting/unpacking, recipe assembly, and multi-step resource holding
- [x] 5.4 Implement `CompositeBlock` compilation/flattening into the dense primitive arena while preserving `ModuleTree` metadata for scoped state and KPI rollups, verified by nested multi-level composite tests (`cargo test -p des-core`)

## 6. Availability, Breakdowns & Exceptions (`des-core`)

- [x] 6.1 Implement event-driven `Schedule` (recurring shifts, breaks, vacation blackouts, time-varying capacity profiles) scheduling exact next-transition ticks on the FEL, verified by multi-day 9–5 + lunch + vacation unit tests
- [x] 6.2 Implement composable `FailureModel` (calendar-time, busy-time, and cycle-count MTBF; dynamic MTTR; optional maintenance `ResourcePool` seizure), verified by breakdown and repair unit tests
- [x] 6.3 Implement `InterruptPolicy` (`FinishCurrent`, `PauseAndResume`, `AbortAndRequeue`, `AbortToException`) and `exception` output port / `ExceptionRaised` reactive signaling, verified by unit tests for every policy mode (`cargo test -p des-core`)

## 7. Encapsulated Statistics & Observability Module (`des-core`)

- [x] 7.1 Implement encapsulated `BlockStats` and `PoolStats` with state-transition updates, exact-at-any-tick virtual flush (`snapshot(now)`), entity lead-time breakdown (value-add / wait / blocked), and `reset_stats(at_tick)` warm-up support, verified by mid-job query and warm-up unit tests
- [x] 7.2 Implement read-only `Observability` module computing precalculated KPIs (utilization, effective efficiency, availability, blocking/starvation/down ratios, throughput, yield, OEE, average/max WIP, latency), composite rollups, periodic snapshots, and structured event traces, verified by KPI accuracy unit tests (`cargo test -p des-core`)
- [x] 7.3 Document all KPI definitions, formulas, and trace schemas in `docs/reference/observability.md`, verified by matching test assertions against documented formulas

## 8. PyO3 Bindings, Opinionated Python SDK & Manufacturing Library (`des-py`, `python/`)

- [x] 8.1 Implement `crates/des-py` PyO3 bridge exposing `compile_ir`, `validate_ir`, `Simulation.run`, point-in-time `Observability` KPI queries, and structured trace export, verified by `maturin develop` and Python bridge tests (`pytest`)
- [x] 8.2 Implement opinionated, composition-only `python/des_framework` SDK (sealed block builders raising `TypeError` on subclassing, `CompositeBlueprint`, 100% compiled Expression DSL rejecting raw Python callables, bidirectional `ModelIR` JSON export/import), verified by `pytest` unit tests
- [x] 8.3 Implement initial `python/des_manufacturing` domain library using `CompositeBlueprint` only (`Workstation`, `AssemblyStation`, `Buffer`, `QualityGate`, `ShiftWorkforce`), verified by `pytest` scenario tests covering kitting, shifts, breakdowns, and dynamic rerouting
- [x] 8.4 Author agent-first documentation (`docs/quickstart.md`, `docs/reference/primitives-and-dsl.md`, `docs/cookbook/manufacturing-and-logistics.md`) with copy-pasteable minimal recipes, verified by running every documented Python and `ModelIR` JSON example in `pytest`

## 9. Visualization Bundle Export & Separately Deployable Viewer (`des-ir`, `des-core`, `des-py`, `viz-viewer/`)

- [x] 9.1 Define versioned `VizBundle` types (keyframes, compact event deltas, `ModuleTree`, optional `(x, y)` layout hints, KPI time-series) in `crates/des-ir` and export `docs/schema/viz-bundle.schema.json`, verified by schema round-trip tests (`cargo test -p des-ir`)
- [x] 9.2 Implement keyframe-indexed `VizRecorder` (supporting scoped tick windows and `CompositeBlock` subtree filtering) in `crates/des-core` and expose `export_viz_bundle` through `crates/des-py` and `python/des_framework`, verified by Rust and `pytest` tests confirming exact keyframe seeking and scoped bundle bounds
- [x] 9.3 Build the separately deployable Level 2 static web viewer (`viz-viewer/`) loading any `VizBundle` (file or URL) with auto-layout 2D graph, `CompositeBlock` drill-down, animated entity flow, dynamic edge updates, state/bottleneck color overlays, timeline scrubber, and synchronized KPI/block inspection panel, verified by frontend unit/integration tests and static bundle build
- [x] 9.4 Document the `VizBundle` contract, scoped recording options, and standalone viewer deployment in `docs/reference/visualization.md`, verified by loading a generated manufacturing `VizBundle` in the viewer test suite

## 10. Open-Source Agent Skills, Installer CLI & Local Stdio MCP Server (`crates/des-mcp`, `skills/`)

- [x] 10.1 Implement `crates/des-mcp` local stdio MCP server exposing `des_check_env`, `des_get_schema`, `des_list_blocks`, `des_validate_model`, and `des_run_simulation` backed directly by `des-ir`, `des-validator`, and `des-core`, verified by JSON-RPC stdio integration tests (`cargo test -p des-mcp`)
- [x] 10.2 Author portable cross-agent skills (`skills/des-setup/SKILL.md` and `skills/des-author/SKILL.md`), root `AGENTS.md`, and open-source `README.md` covering Antigravity, Claude Code, and Codex setup, verified by checking skill frontmatter and executing the documented smoke-test command
- [x] 10.3 Implement the `des init-agent` CLI command to install/link skills into target local agent directories (`.agents/skills/`, `.claude/skills/`) and emit ready-to-use stdio MCP configuration snippets, verified by CLI tests targeting temporary directories (`pytest` / `cargo test`)

## 11. End-to-End Verification

- [x] 11.1 Run full Rust, Python, MCP, and viewer test suites (`cargo test --workspace`, `pytest`, and `viz-viewer` tests), validate deterministic parity between Python-authored and JSON-loaded `ModelIR` models, and verify a multi-stage manufacturing + logistics benchmark runs end-to-end with zero polling, complete KPI reporting, MCP tool execution, and a valid `VizBundle` replay
