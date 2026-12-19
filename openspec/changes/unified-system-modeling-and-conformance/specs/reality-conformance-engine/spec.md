# Spec Delta: 3-Tier Reality Conformance Engine

## Purpose

Defines a unified `RealityBinding` schema (`code`, `physical`, `human`) and a 3-tier `ConformanceReport` engine that verifies whether a `ModelIR` matches reality—combining deterministic static codebase anchor checks (Tier 1), structured Agent semantic audit evidence (Tier 2), and human/domain-expert visual sign-off markers (Tier 3), with physical telemetry calibration cleanly pluggable later.

## ADDED Requirements

### Requirement: Pluggable RealityBinding Metadata
`des-ir` SHALL define a `RealityBinding` enum (`Code(CodeRef)`, `Physical(PhysicalRef)`, `Human(HumanSopRef)`) and add an optional, `#[serde(default)]` `reality_binding: Option<RealityBinding>` field to `BlockSpec`, `VizTopologyBlock`, and `ModuleNode`. Existing `code_ref` fields SHALL remain supported and automatically treated as `RealityBinding::Code` when `reality_binding` is unset.

#### Scenario: Cyber-physical model binds software blocks to code and physical blocks to PLC/sensor IDs
- **WHEN** a model binds `cred_check` to `RealityBinding::Code { file: "src/auth/password.ts", symbol: "verifyArgon2Hash" }` and `crane_move` to `RealityBinding::Physical { asset_id: "CRANE-01", telemetry_topic: Some("plc/crane01/state") }`
- **THEN** both bindings serialize cleanly in `ModelIR` and `VizBundle` without breaking existing `code_ref`-only models.

### Requirement: Tier 1 Static Codebase Anchor Verification
`des-verify` SHALL provide `check_codebase_conformance(model, repo_root, agent_audits)` which deterministically checks every block/module bound to `CodeRef` against `repo_root`:
- verifies `file` exists inside `repo_root` (preventing path traversal outside `repo_root`),
- verifies `symbol` and/or `route_or_event` (when specified) appears in the referenced file,
- computes `code_coverage_ratio` (anchored software/workflow blocks vs. total software/workflow blocks), and
- emits structured `ConformanceFinding`s (`Verified`, `MissingFile`, `MissingSymbol`, `Unanchored`, `PendingPhysicalData`).

#### Scenario: Renamed function in codebase is caught automatically as drift
- **WHEN** `check_codebase_conformance` runs against a repo where `src/auth/password.ts` exists but `verifyArgon2Hash` was renamed to `checkPasswordHash`
- **THEN** `ConformanceReport` reports `overall_status: DriftDetected` with a `MissingSymbol` finding naming block `cred_check`, file `src/auth/password.ts`, and missing symbol `verifyArgon2Hash`.

### Requirement: Tier 2 Agent Semantic Audit & Tier 3 Human Visual Sign-Off
`des-ir` and `des-verify` SHALL support structured `AgentAuditItem` entries (`target`, `claim`, `tier: AgentSemantic | HumanVisual`, `status: Verified | Failed | NeedsHumanReview`, `files_checked`, `rationale`) merged into `ConformanceReport` (and embeddable in `VizBundle.conformance`) so that properties which cannot be proven statically are explicitly tracked with auditable agent rationale or flagged for human/domain-expert visual review.

#### Scenario: Agent records semantic audit evidence alongside static checks in one ConformanceReport
- **WHEN** `des_check_conformance` runs with `repo_root` and an `agent_audits` array marking `"mfa_challenge enforces 60s TOTP expiry"` as `Verified` and `"crane_move cycle time matches factory floor"` as `NeedsHumanReview`
- **THEN** the returned `ConformanceReport` combines Tier 1 static results, Tier 2 agent evidence, and Tier 3 human-review items, and embeds cleanly into `VizBundle.conformance`.

### Requirement: MCP, CLI, and Cyber-Physical E2E Integration
`des-mcp` SHALL expose `des_check_conformance`, `python/des_framework/cli.py` SHALL expose `des workflow conformance <model.json> --repo-root <dir>`, `skills/des-software-workflow/SKILL.md` SHALL document the complete 3-tier conformance workflow, and `crates/des-verify/tests/e2e_systems.rs` SHALL include an end-to-end **Cyber-Physical Smart Warehouse (WMS Auth/Order Workflow + Automated Crane & CNC Machine)** test exercising all 12 primitives, `Signal`/`Await`, executable `DependencyGraph`, all 4 views, and Tier 1 + Tier 2 conformance checking.

#### Scenario: Cyber-physical E2E test verifies workflow, physical crane, dependency graph, 4 views, and codebase conformance
- **WHEN** `cargo test -p des-verify --test e2e_systems` runs
- **THEN** the Cyber-Physical Smart Warehouse test verifies that:
  1. a circular dependency or missing prerequisite is caught statically/dynamically,
  2. the WMS workflow commands the crane via `Signal`/`Await` with `polling_events_count() == 0`,
  3. all 4 Mermaid views (`system`, `module`, `part`, `dependency`) render deterministically, and
  4. `check_codebase_conformance` detects a missing symbol on a broken fixture and passes on a matching fixture with Agent semantic audit evidence attached.
