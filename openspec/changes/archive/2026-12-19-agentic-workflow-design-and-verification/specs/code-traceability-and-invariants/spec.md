# Spec Delta: Code Traceability and Behavioral Invariants

## Purpose

Adds optional code-to-workflow traceability metadata (`CodeRef` and human-readable `description`) to `ModelIR` blocks and `VizBundle` topology, and extends `des-verify` with compiled-`Expr` behavioral correctness invariants and branch-reachability checks so agents can verify functional and security correctness alongside timing and capacity SLAs.

## ADDED Requirements

### Requirement: Optional Code Traceability Metadata on Blocks
`des-ir` SHALL add optional, `#[serde(default)]`-annotated `description: Option<String>` and `code_ref: Option<CodeRef>` fields to `BlockSpec`, where `CodeRef` contains `file: Option<String>`, `symbol: Option<String>`, `route_or_event: Option<String>`, and `notes: Option<String>`. Existing `ModelIR` JSON documents omitting these fields SHALL continue to deserialize identically.

#### Scenario: Block carries source-code reference through validation and VizBundle export
- **WHEN** a `ModelIR` defines a block `verify_creds` with `code_ref = { file: "src/auth/login.ts", symbol: "verifyPassword", route_or_event: "POST /api/login" }`
- **THEN** `des-validator` accepts the model, `des-core` propagates `description` and `code_ref` into `VizTopologyBlock` inside the exported `VizBundle`, and `viz-viewer` displays the file, symbol, and route/event in the block inspector panel.

### Requirement: Compiled Behavioral Invariant Verification at Sinks
`des-ir` and `des-verify` SHALL support a `RequirementMetric::SinkAttrInvariant { predicate: Expr }` (or equivalent `Requirement` predicate field) that evaluates a compiled boolean `Expr` against every entity exiting the targeted `Sink` during simulation, reporting the exact pass rate (fraction of exiting entities satisfying `predicate` in `[0.0, 1.0]`) without introducing Python callbacks or polling events.

#### Scenario: Login workflow enforces zero unauthenticated or non-MFA sessions
- **WHEN** a `RequirementsSpec` attaches a `must` requirement `SinkAttrInvariant(entity.attr("password_ok") == true && entity.attr("mfa_verified") == true) >= 1.0` on sink `authenticated`
- **THEN** if any entity with `mfa_verified == false` reaches `authenticated`, `verify_requirements` returns `VerificationStatus::Fail` with the exact violation fraction and failing seed(s), and returns `VerificationStatus::Pass` only when 100% of entities exiting `authenticated` satisfy the predicate.

#### Scenario: Static validation rejects non-boolean invariant predicates
- **WHEN** a `RequirementsSpec` contains a `SinkAttrInvariant` whose `Expr` does not type-check to `Bool`
- **THEN** `verify_requirements` reports a clear validation/diagnostic error rather than panicking or silently passing.

### Requirement: Branch and Exception Path Reachability Verification
`des-verify` SHALL allow requirements targeting any `Sink` or `Block` to verify that required normal and exception branches (such as `429_throttled`, `401_rejected`, `mfa_timeout`) are exercised (`Exits >= 1` or `Exceptions >= 1`) or remain zero (`Exits == 0` for forbidden error sinks) across deterministic seeds.

#### Scenario: MFA timeout exception branch is verified reachable without silent drops
- **WHEN** a login model simulates slow MFA responses exceeding the 60s timeout
- **THEN** `verify_requirements` confirms that timed-out requests exit via the `mfa_timeout` sink (`Exits >= 1`) and that total accounted exits across all terminal sinks equal total completed entities without silent loss.
