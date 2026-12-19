# Spec Delta: Executable Dependency Graph

## Purpose

Adds a first-class, arbitrarily composable `DependencyGraph` (`dependencies: Vec<DependencyRule>`) directly to `ModelIR` so complex multi-prerequisite, cross-system, and mutual-exclusion dependencies are statically verified for cycles/unsatisfiability, executed reactively with zero polling in `des-core`, and projected as a dedicated Dependency View.

## ADDED Requirements

### Requirement: First-Class Dependency Graph IR
`des-ir` SHALL add an optional, `#[serde(default)]` `dependencies: Vec<DependencyRule>` field to `ModelIR`, where each `DependencyRule` targets a block or module path (`target: String`), declares a correlation scope (`scope: DependencyScope` — `global | per_correlation_key`), and specifies a recursive `DependencyExpr`:
- `StepCompleted { path: String }`
- `SignalReceived { channel: String }`
- `ExprGuard { expr: Expr }`
- `AllOf { rules: Vec<DependencyExpr> }`
- `AnyOf { rules: Vec<DependencyExpr> }`
- `AtLeast { k: u32, of: Vec<DependencyExpr> }`
- `Not { rule: Box<DependencyExpr> }`
- `ConflictsWith { path: String }` (mutual exclusion while `path` is active/occupied).

#### Scenario: Complex AND/OR/K-of-N cross-system dependency serializes deterministically
- **WHEN** a `ModelIR` declares that `ship_order` requires `AllOf([StepCompleted("auth/verify"), AtLeast(2, [StepCompleted("review/legal"), StepCompleted("review/finance"), StepCompleted("review/sec")]), SignalReceived("crane_loaded")])`
- **THEN** the `ModelIR` serializes and deserializes deterministically with full JSON Schema coverage and backwards compatibility for models without `dependencies`.

### Requirement: Static Validation of Dependency Graphs
`des-validator` SHALL statically validate `ModelIR.dependencies`, reporting structured diagnostics for:
- unknown `target`, `StepCompleted.path`, `ConflictsWith.path`, or undeclared `SignalReceived.channel` references,
- circular prerequisite cycles in the `StepCompleted` dependency graph (deadlock),
- unsatisfiable `AtLeast { k, of }` rules where `k == 0` or `k > of.len()`, and
- non-boolean `ExprGuard` expressions.

#### Scenario: Circular dependency between two workflow steps is rejected statically
- **WHEN** `step_a` depends on `StepCompleted("step_b")` and `step_b` depends on `StepCompleted("step_a")`
- **THEN** `des-validator` rejects the model before simulation with a structured `DEPENDENCY_CYCLE` diagnostic naming the cycle path `step_a -> step_b -> step_a`.

### Requirement: Zero-Polling Reactive Dependency Enforcement in Kernel
`des-core` SHALL enforce `ModelIR.dependencies` reactively during simulation: an entity attempting to enter or start a block with an unsatisfied `DependencyRule` SHALL wait without polling and be woken immediately whenever a referenced step completes, a referenced signal fires, a referenced conflict block clears, or a referenced `ExprGuard` dependency mutates.

#### Scenario: Step waits for both software authorization and physical sensor signal before executing
- **WHEN** `crane_lift` has `AllOf([StepCompleted("wms_auth/approve"), SignalReceived("safety_interlock_ok")])`
- **THEN** `crane_lift` remains blocked while only one prerequisite is satisfied, starts immediately on the exact tick the second prerequisite becomes satisfied, and records `polling_events_count() == 0`.
