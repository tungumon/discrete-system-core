# Spec Delta: Workflow Control Primitives and Cross-System Boundaries

## Purpose

Expands the foundational atomic primitive set in `des-ir`, `des-validator`, and `des-core` from 8 flow primitives to 12 indivisible primitives by adding `Action`, `Decision`, `Signal`, and `Await`, alongside `SystemDomain` and cross-system boundary contracts so business workflows, software systems, and physical processes can be modeled uniformly and coupled reactively with zero polling.

## ADDED Requirements

### Requirement: Atomic Action Primitive
`des-ir`, `des-validator`, and `des-core` SHALL support `BlockKind::Action { duration: Option<Expr>, effects: Vec<Effect> }` representing an indivisible logic or state-mutation step (zero-tick when `duration` is `None`, or timed when `duration` is `Some(expr)`) that evaluates compiled `Effect`s atomically without requiring physical machine failure/OEE configuration.

#### Scenario: Auth workflow executes a zero-tick token-validation Action step
- **WHEN** an entity enters an `Action` block configured with `duration: None` and `effects: [SetEntityAttr("token_valid", true)]`
- **THEN** the kernel applies the compiled `Effect` atomically at the current tick with zero polling events and forwards the entity out port `out` with `token_valid == true`.

### Requirement: Atomic Decision Primitive
`des-ir`, `des-validator`, and `des-core` SHALL support `BlockKind::Decision { branches: Vec<DecisionBranch>, default_port: String }` where each `DecisionBranch` carries `{ port: String, condition: Expr }` (or probabilistic weight) evaluated in deterministic declared order, routing every arriving entity to the first matching branch port or to `default_port` if none match. `des-validator` SHALL reject a `Decision` whose `default_port` or branch ports are undeclared, or whose conditions do not type-check to `Bool`.

#### Scenario: Login Decision routes authenticated vs rejected vs MFA-required flows
- **WHEN** a `Decision` block evaluates `password_ok == false -> "reject_401"`, `mfa_enabled == true -> "mfa"`, and `default_port = "issue_session"`
- **THEN** entities with `password_ok == false` exit `reject_401`, entities with `password_ok == true && mfa_enabled == true` exit `mfa`, and all remaining entities exit `issue_session` deterministically.

### Requirement: Cross-System Signal and Await Primitives
`des-ir`, `des-validator`, and `des-core` SHALL support `BlockKind::Signal { channel: String, correlation_key: Option<Expr>, payload: BTreeMap<String, Expr>, delivery_latency: Option<Expr> }` and `BlockKind::Await { channel: String, correlation_key: Option<Expr>, timeout: Option<Expr>, merge_payload: bool }` enabling zero-polling reactive handshakes across independent entity flows and system boundaries (such as a software workflow commanding a physical crane `Processor` and waiting for its completion sensor signal).

#### Scenario: Software workflow commands a physical crane and resumes on completion signal
- **WHEN** a WMS workflow entity passes through `Signal(channel="crane_cmd", correlation_key=entity.attr("order_id"))` and then enters `Await(channel="crane_done", correlation_key=entity.attr("order_id"), timeout=Some(300))`
- **THEN** a physical pallet waiting at `Await(channel="crane_cmd")` is woken immediately (zero polling), executes the crane `Processor`, emits `Signal(channel="crane_done")`, and immediately wakes the waiting WMS workflow entity with `polling_events_count() == 0`.

#### Scenario: Unanswered Await evicts entity to timeout exception port
- **WHEN** an entity waits at `Await(channel="mfa_code", timeout=Some(60))` and no matching signal arrives within 60 ticks
- **THEN** the kernel evicts the entity to the `Await` block's `exception` output port at `t + 60` without polling.

### Requirement: System Domain Tagging and Cross-System Boundary Metadata
`des-ir` SHALL support optional, `#[serde(default)]` `domain: Option<SystemDomain>` (`workflow | software | physical | human | external`) on `BlockSpec`, `CompositeBlueprint`, `VizTopologyBlock`, and `ModuleNode`, plus optional `BoundaryContract` metadata on cross-domain edges and signal channels describing protocol, SLA expectation, and failure semantics.

#### Scenario: Cyber-physical model preserves domain tags in ModelIR and VizBundle
- **WHEN** a model tags `wms_auth` as `domain: software`, `order_flow` as `domain: workflow`, and `crane_cell` as `domain: physical`
- **THEN** `des-core` propagates `domain` into `VizTopologyBlock` and `ModuleNode` inside `VizBundle`, enabling domain-grouped System View rendering.
