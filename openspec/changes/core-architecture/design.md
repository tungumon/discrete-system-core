# Design

## Context

Greenfield repository (`discrete-system-core`). See `proposal.md` for motivation and scope, and `specs/*/spec.md` for behavioral contracts.

Key constraints shaping this design:
- **Rust core, multi-language reach**: Rust owns simulation execution, validation, and KPI calculation; Python is the first host language via PyO3, with future bindings (TS, Go, C) sharing the exact same IR boundary.
- **Composition-only & strict encapsulation**: No inheritance hierarchies in Rust or Python; internal engine state is hidden behind opaque typed IDs.
- **Zero polling**: Every condition, guard, schedule transition, breakdown, and dynamic mutation must be strictly event-driven.
- **100% compiled Expression AST**: No Python callbacks in the simulation hot loop.
- **Rapid agent authoring**: Structure, schemas, error diagnostics, and docs are first-class deliverables so AI agents can compose valid models quickly.

## Goals / Non-Goals

**Goals:**
- Establish a 4-layer crate/package architecture (`des-ir`, `des-validator`, `des-core`, `des-py`, `python/des_framework`, `python/des_manufacturing`) with strict one-way dependencies.
- Keep the simulation kernel domain-agnostic, deterministic, cache-friendly (dense fixed-block arenas), and GIL-free.
- Support dynamic runtime rewiring, block enable/disable, capacity resizing, and schedule/policy swapping via atomic `SimCommand`s without runtime block spawning.
- Provide exact-at-any-tick statistics via virtual flush on read and a read-only Observability Module with precalculated KPIs.
- Export a portable, schema-versioned post-run `VizBundle` (keyframes + compact event deltas + `ModuleTree` + KPI time-series) consumed by a separately deployable Level 2 interactive 2D replay viewer (`viz-viewer/`).
- Ship agent-first documentation, JSON Schema exports, and manufacturing/logistics cookbook recipes alongside the SDK.

**Non-Goals:**
- Runtime spawning or despawning of new block instances mid-simulation (fixed block set with dynamic connections and parameters is sufficient and preserves static arena safety).
- Executing arbitrary host-language (Python) callback functions inside the simulation loop.
- Live real-time streaming visualization during simulation execution (v1 is post-run replay only; the `VizBundle` event contract can back live streaming later without redesigning the viewer).
- Continuous-time / PDE physics simulation or 3D / spatial floorplan rendering in v1 (optional `(x, y)` layout hints in `ModelIR` keep the door open for future spatial views).
- Distributed multi-node simulation execution in v1.

## Decisions

### 1. Workspace & 4-Layer Boundary (`ModelIR` + Expression AST)

```text
python/des_manufacturing  -->  python/des_framework  -->  crates/des-py (PyO3)
                                                                |
                                                     ModelIR (serde / JSON)
                                                                v
                              crates/des-core  <--  crates/des-validator
                                     \                      /
                                      \                    /
                                       v                  v
                                          crates/des-ir
```

- **Decision**: Define `ModelIR` (graph topology, composite blueprints, typed ports, scoped variables, resource pools, schedules, failure models, and Expression AST) in `des-ir` as the sole contract between host languages and the Rust core.
- **Why**: Guarantees 100% parity between Python-built models and agent-emitted JSON models, keeps Rust GIL-free, enables full static validation before execution, and allows future language bindings to be thin bridges.
- **Alternative considered**: Exposing Rust trait objects directly to Python via PyO3 callbacks. Rejected because it requires acquiring the GIL per event, breaks static dependency extraction for zero-polling, and weakens encapsulation.

### 2. Dense Arena Storage & Opaque IDs (Fixed Block Set, Dynamic Edges)

- **Decision**: Store all compiled blocks, ports, variables, resource pools, schedules, and edges in private dense `Vec`-backed arenas owned by `Simulation`, indexed by newtype handles (`BlockId`, `PortId`, `EdgeId`, `VarId`, `PoolId`, `ScheduleId`). Composite blocks flatten to primitive blocks during compilation while retaining a `ModuleTree` metadata map for scoped state and KPI rollups.
- **Why**: Because runtime block spawning is out of scope, block/port/variable indices are immutable after build—eliminating dangling references, maximizing cache locality, and keeping Rust ownership clean without `Rc<RefCell<...>>`. Dynamic edges live in a mutable adjacency table updated atomically via `SimCommand`.
- **Alternative considered**: Heap-allocated `Arc<Mutex<dyn Block>>` graph nodes. Rejected due to lock overhead, poor cache locality, and complex lifetime/cycle management.

### 3. Integer Tick Clock + Optional `CalendarAnchor`

- **Decision**: Represent simulation time as `u64` integer ticks (`Tick(u64)`) with configurable tick unit (e.g., millisecond or microsecond) and an optional `CalendarAnchor` (UTC epoch + timezone/calendar rules).
- **Why**: Eliminates floating-point accumulation drift over long multi-month runs while allowing `Schedule` rules (9–5 shifts, lunch breaks, weekends, vacations) to compile into exact next-transition `Tick`s on the Future Event List.
- **Alternative considered**: `f64` continuous seconds. Rejected because repeated additions cause drift and complicate exact calendar/shift boundary alignment.

### 4. Zero-Polling Reactive Control via Static Dependency Extraction

- **Decision**: Every guard and routing condition is an Expression AST (`Expr`). At compile time (and incrementally on dynamic rewiring), `des-core` walks each `Expr` to extract its exact read set (`VarId`, `PoolId`, `PortId`) and registers the owning `PortId` in a `SubscriptionTable`. Every `VariableStore` write, `ResourcePool` release/resize, or port state change emits a targeted `Signal` that wakes only subscribed ports.
- **Why**: Structurally prevents polling loops while allowing variables to be used freely in conditions. Wakeup cost is `O(subscribers)` and deterministic.
- **Alternative considered**: Re-evaluating all blocked guards after every event. Rejected because it degrades to `O(N)` scanning per event and violates the zero-polling requirement.

### 5. Lexical Scope Hierarchy for Variables (Minimizing Global State)

- **Decision**: Every `CompositeBlock` owns a private scope (`local.*`). Variables declared at model root (`global.*`) are accessible inside a composite only if explicitly listed in that composite's `imports` declaration. The validator enforces scope visibility before tick 0.
- **Why**: Allows global state where genuinely required (e.g., emergency stop, factory shift mode) while preventing hidden coupling and keeping domain modules reusable across arbitrary nesting depths.
- **Alternative considered**: Flat global variable dictionary. Rejected because duplicate names collide across reused library modules and encourage spaghetti dependencies.

### 6. Unified Availability, Breakdown, and Exception Pipeline

- **Decision**: Model `Schedule` (shifts, breaks, vacations, staffing curves) and `FailureModel` (calendar/busy/cycle MTBF + MTTR + optional maintenance `ResourcePool`) as composable controllers attached to `Processor` or `ResourcePool` instances. Both drive the same `AvailabilityState` (`Available`, `OffShift`, `Down`, `Disabled`) and invoke the block's `InterruptPolicy` (`FinishCurrent`, `PauseAndResume`, `AbortAndRequeue`, `AbortToException`) plus optional `exception` output port and `ExceptionRaised` signal.
- **Why**: Avoids duplicating interruption logic across breakdowns, breaks, vacations, and capacity preemptions, and keeps every transition strictly event-driven.
- **Alternative considered**: Separate ad-hoc timers and state flags inside each block type. Rejected because it violates SRP and causes conflicting edge cases when a breakdown overlaps a shift end.

### 7. Encapsulated Stats with Virtual Flush on Read

- **Decision**: Each block and `ResourcePool` stores private `BlockStats` updated only on state transitions (`last_transition_tick`, integer state-time accumulators, flow counters, time-weighted occupancy, latency stats). The read-only `Observability` module calls `snapshot(now)` which virtually adds `now - last_transition_tick` to the active state without mutating block state, then computes KPIs (utilization, effective efficiency, availability, throughput, latency, WIP, OEE, blocking/starvation ratios) and composite rollups.
- **Why**: Delivers exact statistics at any clock tick with zero polling overhead and zero observer side effects.
- **Alternative considered**: Periodic sampling timers to integrate state-time. Rejected because it introduces approximation error and unnecessary timer events.

### 8. Opinionated Python SDK & Agent-First Documentation

- **Decision**: Enforce sealed/final Python builder classes (raising `TypeError` on subclassing core blocks), a typed Expression DSL (`local.var(...)`, `entity.attr(...)`, `pool.available(...)`) that rejects raw Python callables, and a strict `CompositeBlueprint` pattern for domain libraries (`des_manufacturing`). Pair the SDK with a dedicated `docs/` suite (quick-start, primitive & DSL cheat sheet, exported `ModelIR` JSON Schema, manufacturing/logistics cookbook, and diagnostic error index).
- **Why**: Constraining the Python layer keeps user and agent code uniform, clean, and instantly validatable; high-signal docs minimize agent context size and first-attempt error rates.

### 9. Decoupled Post-Run Visualization Contract (`VizBundle`) & Separately Deployable Viewer

- **Decision**: Keep `des-core` 100% headless with zero UI dependencies. After a simulation run, an optional `VizRecorder` exports a schema-versioned `VizBundle` containing `ModelIR`, `ModuleTree`, optional `(x, y)` layout hints, periodic full-state keyframes, compact chronological event deltas, and KPI time-series. Build `viz-viewer/` as a completely independent, separately deployable static web application that loads any `VizBundle` (local file or URL) for Level 2 interactive 2D replay (auto-layout, `CompositeBlock` drill-down, timeline scrubber, state/bottleneck overlays, dynamic edge updates, and synchronized KPI inspection).
- **Why**: Preserves strict separation of concerns for a core simulation library, allows the viewer to be hosted or deployed independently, enables instant `O(1)` timeline seeking via keyframes, and keeps the core runnable anywhere (CI, headless servers, agent sandboxes).
- **Alternative considered**: Embedding a GUI window or live WebSocket streaming server directly into `des-core` / `des-py`. Rejected because it couples UI/network dependencies into the core library and is unnecessary for post-run replay.

### 10. Open-Source Cross-Agent Skills & Local Stdio MCP Server (`des-mcp`)

- **Decision**: Ship two complementary, zero-cloud local onboarding layers for open-source users across Antigravity, Claude Code, Codex, and other local agents: (1) portable `SKILL.md` skills (`skills/des-setup/SKILL.md`, `skills/des-author/SKILL.md`), a root `AGENTS.md`, and a `des init-agent` CLI that installs skills and prints MCP config snippets; and (2) a lightweight Rust stdio MCP server (`crates/des-mcp`) wrapping `des-ir`, `des-validator`, and `des-core` directly to expose `des_check_env`, `des_get_schema`, `des_list_blocks`, `des_validate_model`, and `des_run_simulation`.
- **Why**: Skills teach any local agent the exact setup workflow and composition-only coding conventions, while the stdio MCP server eliminates shell-parsing friction and lets agents validate, run, and inspect models via structured tool calls. Implementing `des-mcp` in Rust keeps it a single fast local binary with zero extra runtime dependencies.
- **Alternative considered**: Shipping only a README or only an MCP server. Rejected because README-only onboarding causes inconsistent agent behavior across tools, while an MCP-only approach cannot guide local toolchain installation before the binary exists.

## Risks / Trade-offs

- **[Expression DSL expressiveness limit]** -> Complex custom math (e.g., bespoke optimization heuristics) cannot be written as raw Python lambdas. *Mitigation*: Provide a rich built-in Expression AST (arithmetic, boolean, comparisons, conditionals, distributions, aggregations, lookup tables) plus a Rust plugin registry for rare native extensions.
- **[Dynamic rewiring introducing subtle runtime cycles or orphaned entities]** -> Runtime `Connect`/`Disconnect` could create a zero-time cycle or strand a blocked entity. *Mitigation*: Run incremental cycle/type validation on every `Connect`, enforce explicit `Drain` vs `Preempt` transition policies on `Disconnect`/resize, and emit structured diagnostics on rejected mutations.
- **[Compile-time flattening vs. module-level observability]** -> Flattening `CompositeBlock`s for speed could lose module boundaries in KPIs and diagnostics. *Mitigation*: Retain an immutable `ModuleTree` mapping every flattened `BlockId` back to its hierarchical module path so diagnostics and `Observability` rollups always report human- and agent-readable module names.
- **[Large simulation runs producing oversized VizBundles]** -> Recording every entity move across thousands of blocks over weeks can exceed browser memory. *Mitigation*: Encode traces as periodic keyframes plus compact deltas and support scoped recording (specific tick windows and/or `CompositeBlock` subtrees) while retaining lightweight KPI time-series for the full run.
- **[Documentation drift]** -> Agent-focused docs can go stale as primitives evolve. *Mitigation*: Generate `ModelIR` / `VizBundle` JSON Schemas and diagnostic code tables directly from `des-ir` / `des-validator` Rust types and test cookbook examples in CI.
