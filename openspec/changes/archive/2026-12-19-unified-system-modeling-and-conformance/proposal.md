# Proposal: Unified Foundational System Modeling, Executable Dependency Graphs, Multi-View Visualization, and 3-Tier Reality Conformance

## Why

Real-world engineering and software systems span multiple coupled layers:
- **Workflow / Business level** (authentication flows, order orchestration, approvals, safety interlocks, PLC control logic),
- **Software System level** (clients, API gateways, auth services, backends, databases, caches, message brokers), and
- **Physical / Process level** (cranes moving pallets, CNC machines building parts, buffers, sensors, and human operators).

Today, `discrete-system-core` has 8 material/request flow primitives (`Source`, `Queue`, `Processor`, `Sink`, `Combiner`, `Splitter`, `Seize`, `Release`), which excel at throughput and queueing simulation, but leave four foundational gaps when modeling **complete systems** and proving they match **reality** (especially a real codebase):

1. **Missing indivisible workflow/control primitives:** Branching (`Decision`), lightweight logic/state steps (`Action`), and cross-system event/command handshakes (`Signal` / `Await`) cannot be expressed cleanly without awkward dummy queues or `VariableStore` workarounds—especially when a software/control workflow must command and wait on a separate physical process (e.g., a WMS workflow commanding a crane `Processor` and waiting for a `pallet_placed` sensor signal).
2. **No first-class executable dependency graph:** Complex prerequisite relationships—such as AND / OR / K-of-N prerequisites, cross-system dependencies (a software step requiring a physical interlock and an authorization step), and mutual-exclusion conflicts—cannot be modeled, statically checked for cycles/deadlocks, executed reactively, or visualized as a dedicated dependency graph.
3. **Single-perspective visualization:** Engineers and domain experts need multiple deterministic views of the exact same `ModelIR` (**System View**, **Module View**, **Part/Atomic View**, and **Dependency & Conformance View**) so they can visually verify cross-system boundaries and semantics that cannot be proven formally.
4. **Unverified reality conformance:** `code_ref` metadata is currently unchecked. There is no unified **3-tier Reality Conformance Engine** that (1) statically verifies codebase anchors (files, symbols, routes/events, coverage), (2) captures structured **Agent-verified semantic audit evidence** for properties that cannot be checked statically, and (3) surfaces **Human / domain-expert visual sign-off** (with a pluggable `RealityBinding` hook for physical sensor/telemetry data later).

## What Changes

- **12 Indivisible Atomic Primitives & Cross-System Boundaries (`des-ir`, `des-validator`, `des-core`):**
  - Extend the 8 flow primitives with **4 indivisible control/boundary primitives**:
    - `Action`: atomic logic/state/attribute mutation step (zero-tick or timed) with compiled `Expr` effects.
    - `Decision`: deterministic ordered-guard (or probabilistic) multi-way branch with explicit named branches and a required `default` fallback port.
    - `Signal`: emit a typed event/command on a named cross-system channel (`channel`, optional `payload` attrs, optional `correlation_key` `Expr`).
    - `Await`: zero-polling reactive wait for a matching signal on a named channel (with optional `correlation_key` and `timeout` exception port).
  - Add optional `SystemDomain` (`workflow | software | physical | human | external`) and `BoundaryContract` metadata on blocks, composites, and cross-domain edges/channels.
- **First-Class Executable Dependency Graph (`des-ir`, `des-validator`, `des-core`):**
  - Add `dependencies: Vec<DependencyRule>` directly to `ModelIR`, supporting arbitrarily complex boolean/threshold prerequisite trees (`AllOf`, `AnyOf`, `AtLeast { k, of }`, `StepCompleted`, `SignalReceived`, `ExprGuard`, `ConflictsWith`) across steps, modules, and system boundaries.
  - Extend `des-validator` with static dependency-graph cycle detection, missing-reference checks, and unsatisfiability diagnostics.
  - Enforce dependencies reactively inside `des-core` with zero polling (dependent steps wait until their prerequisite expression becomes satisfied, woken immediately on completion/signal/variable change).
- **4 Deterministic Multi-Level Views (`des-verify`, `des-mcp`, `viz-viewer/`):**
  - Extend `des_render_diagram` (and a shared Rust view projector) with `view: "system" | "module" | "part" | "dependency"` so any `ModelIR` + `VerificationReport` + `ConformanceReport` projects deterministically into:
    1. **System View:** subsystems grouped by `SystemDomain` with cross-system `Signal`/`Await` boundaries.
    2. **Module View:** services, composites (`CompositeBlueprint`), resource pools, and interfaces.
    3. **Part (Atomic) View:** the 12 indivisible primitives inside any selected scope.
    4. **Dependency & Conformance View:** the prerequisite/cross-dependency DAG annotated with Tier 1/2/3 verification status.
  - Add a view switcher (`System | Module | Part | Dependency`) and Conformance overlay to `viz-viewer/` so engineers and domain experts can visually inspect and sign off on every level of detail.
- **3-Tier Reality Conformance Engine (`des-ir`, `des-verify`, `des-mcp`, `python/des_framework`, `skills/`):**
  - Generalize `CodeRef` into a pluggable `RealityBinding` (`code`, `physical`, `human`) while keeping `BlockSpec.code_ref` 100% backwards-compatible.
  - Introduce `ConformanceReport` combining:
    - **Tier 1 (Static / Automated):** verify `code_ref` files exist in `--repo-root`, symbols/routes appear in those files, report model-to-code coverage %, and flag missing/drifted/unanchored blocks.
    - **Tier 2 (Agent Semantic Audit):** structured `AgentAuditItem` entries (`target`, `claim`, `status: verified | failed | needs_human`, `files_checked`, `rationale`) recorded by an agent for logic that cannot be checked statically.
    - **Tier 3 (Human / Domain-Expert Review):** explicit visual sign-off markers for physical/business reality, with `physical` bindings reserved for future telemetry/sensor calibration.
  - Expose `des_check_conformance` in `des-mcp` and `des workflow conformance` in the CLI, plus update `skills/des-software-workflow/SKILL.md` with the full model → dependency graph → static + agent + visual conformance loop.
- **End-to-End Cyber-Physical & Software Reference Systems (`crates/des-verify/tests/`):**
  - Add an end-to-end **Cyber-Physical Smart Warehouse (WMS Auth/Order Workflow + Automated Crane & CNC Machine)** test demonstrating all 12 primitives, `Signal`/`Await` cross-system boundaries, an executable AND/OR `DependencyGraph`, all 4 deterministic views, and 3-tier codebase conformance checking.

## Out of Scope

- **Production runtime execution:** `discrete-system-core` remains strictly a **modeling, simulation, formal verification, and conformance** engine. It does not execute live production workflows or control physical PLCs directly.
- **Physical telemetry ingestion pipeline:** `RealityBinding::Physical` defines the schema anchor now; actual PLC/IoT time-series calibration and anomaly fitting will be a follow-on change once physical data is supplied.
- **Language-specific compiler frontends:** Tier 1 static codebase checks use deterministic filesystem + symbol/route scanning across any language; deep semantic proof is handled by Tier 2 Agent audits rather than embedding full TypeScript/Python/Go/Java compilers.

## Capabilities

### New Capabilities

- `workflow-control-primitives`: Four indivisible atomic control/boundary primitives (`Action`, `Decision`, `Signal`, `Await`) plus `SystemDomain` and cross-system boundary contracts, enabling unified modeling of business workflows, software systems, and physical processes on one kernel.
- `executable-dependency-graph`: First-class `DependencyRule` / `DependencyExpr` (`AllOf`, `AnyOf`, `AtLeast`, `StepCompleted`, `SignalReceived`, `ExprGuard`, `ConflictsWith`) on `ModelIR`, statically checked for cycles/unsatisfiability and enforced reactively with zero polling in `des-core`.
- `multi-view-system-visualization`: Deterministic projection of `ModelIR` + `VerificationReport` + `ConformanceReport` into 4 synchronized views (**System**, **Module**, **Part**, **Dependency**) in both `des_render_diagram` and `viz-viewer/`.
- `reality-conformance-engine`: Pluggable `RealityBinding` (`code`, `physical`, `human`) and 3-tier `ConformanceReport` (Tier 1 static codebase anchor verification, Tier 2 Agent semantic audit evidence, Tier 3 human visual sign-off) exposed via `des-mcp`, CLI, and `viz-viewer/`.

### Modified Capabilities

- `code-traceability-and-invariants`: Extends `CodeRef` with pluggable `RealityBinding` (preserving full backwards compatibility for existing `code_ref` fields).
- `continuous-deterministic-visualization`: Extends `des_render_diagram` and `viz-viewer/` with multi-view selection (`system | module | part | dependency`) and conformance overlays.

## Impact

- **Crates touched:** `crates/des-ir`, `crates/des-validator`, `crates/des-core`, `crates/des-verify`, `crates/des-mcp`, `crates/des-py`, `crates/des-software`, `crates/des-workflow`.
- **Viewer & CLI:** `viz-viewer/` (4-view switcher + Dependency DAG view + Conformance overlay) and `python/des_framework/cli.py` (`des workflow conformance`).
- **Schemas, Docs & Skills:** Regenerate `docs/schema/model-ir.schema.json` and `docs/schema/viz-bundle.schema.json`, add `docs/schema/conformance-report.schema.json`, and update `skills/des-software-workflow/SKILL.md`.
