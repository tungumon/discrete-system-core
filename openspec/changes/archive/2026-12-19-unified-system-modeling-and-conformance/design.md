# Design: Unified Foundational System Modeling, Executable Dependency Graphs, Multi-View Visualization, and 3-Tier Reality Conformance

## Context

`discrete-system-core` is a deterministic, zero-polling, composition-only discrete-event simulation and formal verification engine in Rust (`des-ir`, `des-validator`, `des-core`, `des-verify`, `des-mcp`, `des-py`, `des-software`, `des-workflow`, `des-manufacturing`) with a React/Vite interactive replay viewer (`viz-viewer/`).

This design evolves `discrete-system-core` into a **universal system modeling, verification, multi-view visualization, and reality-conformance platform** capable of representing:
- **Workflow / Business processes** (auth flows, approvals, order orchestration, safety interlocks),
- **Software systems** (clients, API gateways, auth services, backends, DBs, caches, brokers), and
- **Physical processes** (cranes, CNC machines, buffers, sensors, actuators)

on a single indivisible atomic IR, with executable dependency graphs, 4 synchronized deterministic views, and 3-tier codebase/reality conformance (simulation and verification only — no production runtime execution engine).

## Architecture Overview

```text
+=======================================================================+
|  FOUNDATIONAL MODEL IR (des-ir)                                       |
|                                                                       |
|  12 Atomic Primitives:                                                |
|    Flow (8):     Source, Queue, Processor, Sink,                      |
|                  Combiner, Splitter, Seize, Release                   |
|    Control (4):  Action, Decision, Signal, Await                      |
|                                                                       |
|  Hierarchy & Boundaries:                                              |
|    CompositeBlueprint (arbitrary depth) + SystemDomain                |
|    (workflow | software | physical | human | external)                |
|    + BoundaryContract on cross-domain edges & signal channels         |
|                                                                       |
|  Executable Dependency Graph:                                         |
|    ModelIR.dependencies: Vec<DependencyRule>                          |
|    (AllOf, AnyOf, AtLeast, StepCompleted, SignalReceived,             |
|     ExprGuard, Not, ConflictsWith)                                    |
|                                                                       |
|  Reality Bindings:                                                    |
|    RealityBinding::Code(CodeRef)                                      |
|    RealityBinding::Physical(PhysicalRef)                              |
|    RealityBinding::Human(HumanSopRef)                                 |
+===================================+===================================+
                                    |
        +---------------------------+---------------------------+
        v                           v                           v
+------------------+     +---------------------+     +------------------+
| des-validator    |     | des-core (0-poll)   |     | des-verify       |
| - 12 primitives  |     | - SignalBroker      |     | - SLAs & Sink    |
| - Decision ports |     | - Reactive DepGate  |     |   invariants     |
| - Signal/Await   |     | - VizBundle export  |     | - 4-View Mermaid |
| - DepGraph cycle |     |   (domains + deps + |     | - 3-Tier         |
|   & satisfiability|    |    reality bindings)|     |   Conformance    |
+------------------+     +---------------------+     +------------------+
```

## Key Technical Decisions

### 1. Four Indivisible Control & Boundary Primitives (`crates/des-ir`, `des-validator`, `des-core`)
All four additions obey `#![deny(clippy::unwrap_used, clippy::expect_used)]`, 100% compiled `Expr` AST, deterministic `BTreeMap`/`BTreeSet` storage, and zero polling:

- **`BlockKind::Action { duration: Option<Expr>, effects: Vec<Effect> }`**
  - When `duration` is `None`, executes atomically on entity entry (applying `effects` via the existing `Effect` evaluator) and immediately offers the entity to `out`.
  - When `duration` is `Some(expr)`, schedules a single completion event at `now + eval(expr)` (like a lightweight `Processor` without OEE/failures/schedules) and applies `effects` on completion.
- **`BlockKind::Decision { branches: Vec<DecisionBranch>, default_port: String }`**
  - `DecisionBranch { port: String, condition: Expr }`.
  - Evaluates `branches` in declared order; the first branch evaluating to `Value::Bool(true)` selects its `port`; otherwise selects `default_port`.
  - Static validation in `des-validator` enforces: every `branch.port` and `default_port` exists as an output port on the block, and every `branch.condition` type-checks to `Bool`.
- **`BlockKind::Signal { channel: String, correlation_key: Option<Expr>, payload: BTreeMap<String, Expr>, delivery_latency: Option<Expr> }`**
  - Evaluates `correlation_key` (if present, converting to a canonical string key) and `payload` expressions on entity entry, emits a `SimEvent::SignalDelivered { channel, key, payload }` at `now` (or `now + delivery_latency`), and immediately forwards the emitting entity to `out`.
- **`BlockKind::Await { channel: String, correlation_key: Option<Expr>, timeout: Option<Expr>, merge_payload: bool }`**
  - Maintains an encapsulated FIFO waitlist keyed by `(channel, correlation_key)` inside `SignalBroker` (a `BTreeMap<(String, Option<String>), VecDeque<AwaitWaiter>>` inside `Simulation`).
  - If an unconsumed matching signal is already buffered (or arrives later), wakes the waiting entity immediately (merging `payload` into entity attributes if `merge_payload == true`) and forwards to `out` — **zero polling**.
  - If `timeout` is `Some(expr)`, schedules a lazy-cancelled `SimEvent::AwaitTimeout` (identical pattern to `Queue.timeout`), evicting timed-out entities to the block's `exception` port.

### 2. Executable Dependency Graph (`ModelIR.dependencies`)
- Added directly to `ModelIR` as `#[serde(default)] pub dependencies: Vec<DependencyRule>` so dependencies are guaranteed never to drift from simulated behavior:
  ```rust
  pub struct DependencyRule {
      pub id: String,
      pub target: String, // canonical block or module path
      pub scope: DependencyScope, // Global | PerCorrelationAttr { attr: String }
      pub requires: DependencyExpr,
      pub description: Option<String>,
  }
  ```
- **Static Validation (`des-validator`):**
  - Verifies `target`, `StepCompleted.path`, and `ConflictsWith.path` resolve to known blocks/modules.
  - Verifies every `SignalReceived.channel` has at least one `Signal` producer in the model (warning or error if missing).
  - Builds a directed graph of `target -> StepCompleted.path` edges and runs deterministic DFS cycle detection (returning `DEPENDENCY_CYCLE` with the exact cycle path).
  - Rejects `AtLeast { k, of }` when `k == 0` or `k > of.len()`, and type-checks `ExprGuard.expr` to `Bool`.
- **Zero-Polling Reactive Execution (`des-core`):**
  - During compilation, `Simulation` builds a reverse subscription index:
    - `step_completion_waiters: BTreeMap<String, Vec<BlockId>>`
    - `signal_dep_waiters: BTreeMap<String, Vec<BlockId>>`
    - `conflict_waiters: BTreeMap<String, Vec<BlockId>>`
    - plus `SubscriptionTable` entries for any `ExprGuard` variables/pool stats.
  - When an entity arrives at a block with a `DependencyRule`, `Simulation` evaluates `requires` (using `completed_steps` / `received_signals` sets scoped globally or by `entity.attr(attr)` and current occupancy for `ConflictsWith`).
  - If satisfied, the block accepts/starts immediately; if unsatisfied, the block declines/waits until one of its reverse-index triggers fires and pushes the target block onto `wake_queue`. Zero polling events.

### 3. Four Deterministic Views (`des-verify` + `des-mcp` + `viz-viewer/`)
- **Shared View Enum (`DiagramView`):** `System | Module | Part | Dependency`.
- **In `crates/des-verify/src/mermaid.rs`:**
  - `render_mermaid_view(model, view, scope_module, verification, conformance, include_bindings) -> String`
  - `System`: `subgraph` per `SystemDomain` (`workflow`, `software`, `physical`, `human`, `external`); solid edges for flow, dashed labeled arrows (`-. "signal: crane_cmd" .->`) for cross-domain `Signal`/`Await` channels!
  - `Module`: top-level composites/services/pools with bottleneck & conformance tier classes.
  - `Part`: expands into leaf atomic primitives inside `scope_module` (or root), using distinct Mermaid shapes for `Decision` (`{"..."}`), `Signal` (`>"..."]`), `Await` (`[/"..."/]`), `Action` (`["..."]`), `Queue` (`[["..."]]`), `Processor` (`["..."]`), `Source`/`Sink`.
  - `Dependency`: renders `ModelIR.dependencies` as a DAG with gate nodes (`AND`, `OR`, `>=k/n`, `CONFLICTS`) and prerequisite arrows.
- **In `viz-viewer/`:**
  - Add `dependencies: Vec<DependencyRule>` and `conformance?: ConformanceReport | null` to `VizBundle`.
  - Add a 4-tab view switcher (`System | Module | Part | Dependency`) in the top toolbar so engineers and domain experts can flip views instantaneously on the same `VizBundle`, click any node to inspect its `RealityBinding` and Tier 1/2/3 conformance status, and visually verify cross-system behavior.

### 4. 3-Tier Reality Conformance Engine (`des-ir`, `des-verify`, `des-mcp`, CLI)
- **`RealityBinding`:**
  ```rust
  #[serde(tag = "kind", rename_all = "snake_case")]
  pub enum RealityBinding {
      Code(CodeRef),
      Physical(PhysicalRef), // asset_id, telemetry_topic, calibration_notes
      Human(HumanSopRef),    // role, sop_doc, notes
  }
  ```
  Backwards-compatible: if `block.reality_binding` is `None` and `block.code_ref` is `Some(cr)`, treat it as `RealityBinding::Code(cr)`.
- **Tier 1 (Static / Automated in `check_codebase_conformance`):**
  - Canonicalizes `repo_root` and rejects any `code_ref.file` escaping `repo_root` (path-traversal safety).
  - Checks file existence, then scans file contents for `symbol` and `route_or_event` (word-boundary / literal match) across any programming language without requiring language-specific AST parsers.
  - Reports `code_coverage_ratio` over all `workflow`/`software` blocks and emits `Verified | MissingFile | MissingSymbol | Unanchored | PendingPhysicalData`.
- **Tier 2 (Agent Semantic Audit):**
  - Accepts `agent_audits: &[AgentAuditItem]` containing structured semantic checks performed by an AI agent (e.g., *"verified `verifyTotpChallenge` rejects expired and replayed codes in `src/auth/mfa.ts:42-88`"*).
- **Tier 3 (Human / Domain-Expert Review):**
  - Items marked `NeedsHumanReview` (e.g., physical crane cycle time or business policy intent) are surfaced prominently in `ConformanceReport.summary` and `viz-viewer/` with distinct visual badges.

## Phased Delivery Strategy

Because this is a unified foundational upgrade touching IR, kernel, validator, verifier, MCP, CLI, and viewer, `tasks.md` is organized into **5 cleanly testable phases**, each leaving the entire workspace compiling and passing all tests before moving to the next:
- **Phase 1:** 4 Atomic Control Primitives (`Action`, `Decision`, `Signal`, `Await`) + `SystemDomain` (`des-ir`, `des-validator`, `des-core`).
- **Phase 2:** Executable `DependencyGraph` (`ModelIR.dependencies`, static cycle/satisfiability validation, zero-polling reactive enforcement).
- **Phase 3:** 3-Tier Reality Conformance Engine (`RealityBinding`, `ConformanceReport`, `check_codebase_conformance`, `des_check_conformance` MCP + CLI).
- **Phase 4:** 4-View Deterministic Projections (`des_render_diagram` views + `viz-viewer/` 4-tab switcher & Conformance overlay).
- **Phase 5:** Cyber-Physical Smart Warehouse E2E Test, updated `des-software-workflow` skill, schema regeneration, and full verification.
