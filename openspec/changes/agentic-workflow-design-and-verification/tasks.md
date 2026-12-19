# Tasks

## 1. IR & Schema Extensions (`crates/des-ir`)

- [x] 1.1 Add `CodeRef` (`file`, `symbol`, `route_or_event`, `notes`) and optional `#[serde(default)]` `description` and `code_ref` fields to `BlockSpec` in `crates/des-ir/src/model.rs`, and propagate matching optional fields onto `VizTopologyBlock` and `ModuleNode` in `crates/des-ir/src/viz.rs`.
- [x] 1.2 Add `#[serde(default, skip_serializing_if = "Option::is_none")] pub verification: Option<VerificationReport>` to `VizBundle` in `crates/des-ir/src/viz.rs`.
- [x] 1.3 Add `RequirementMetric::SinkAttrInvariant { predicate: Expr }` to `crates/des-ir/src/verify.rs` with full `serde` + `JsonSchema` support and unit roundtrip tests verifying backwards compatibility with existing JSON fixtures.
- [x] 1.4 Regenerate `docs/schema/model-ir.schema.json` and `docs/schema/viz-bundle.schema.json`; verify via `cargo test -p des-ir`.

## 2. Kernel Sink Invariant Tracking & Metadata Propagation (`crates/des-core`)

- [x] 2.1 Propagate `BlockSpec.description` and `BlockSpec.code_ref` (including composite-level metadata onto `ModuleNode`) during flattening and `VizBundle` export in `crates/des-core/src/viz_recorder.rs` and `crates/des-core/src/simulation.rs`.
- [x] 2.2 Add encapsulated sink invariant registration and $O(1)$ `(matched, total)` evaluation on sink exits in `crates/des-core` (`Simulation::register_sink_invariant` and read-only query `sink_invariant_ratio`), using compiled `Expr` evaluation with zero polling and zero `.unwrap()`/`.expect()`.
- [x] 2.3 Write unit tests in `crates/des-core` confirming `code_ref` propagation into `VizBundle` and exact `SinkAttrInvariant` match ratios across passing and violating entities; verify via `cargo test -p des-core`.

## 3. Formal Invariant Verification, Combined Viz Export & Mermaid Renderer (`crates/des-verify`)

- [x] 3.1 Extend `crates/des-verify/src/lib.rs` to validate that `SinkAttrInvariant` predicates type-check to `Bool`, register them on each seed's `Simulation`, evaluate their observed pass rates against `ComparisonOp` / `ReplicationRule`, and produce actionable failure explanations.
- [x] 3.2 Add `verify_requirements_with_viz` (recording `VizBundle` on the first seed and embedding the full `VerificationReport` into `bundle.verification`) and a pure deterministic `render_mermaid_diagram(model, verification, include_code_refs)` function using `BTreeMap`/IR ordering.
- [x] 3.3 Write unit tests for `SinkAttrInvariant` (pass, fail, non-bool predicate error, multi-seed) and byte-for-byte deterministic Mermaid output; verify via `cargo test -p des-verify --lib`.

## 4. MCP Server Extensions (`crates/des-mcp`)

- [x] 4.1 Extend `des_verify_requirements` in `crates/des-mcp/src/lib.rs` with optional `viz_bundle_path` and `keyframe_interval` arguments, writing the combined `VizBundle` (with embedded `verification`) atomically via temp-file rename.
- [x] 4.2 Add the `des_render_diagram` MCP tool exposing `render_mermaid_diagram` over stdio JSON-RPC 2.0, and add MCP integration tests covering both `des_verify_requirements` bundle export and `des_render_diagram`; verify via `cargo test -p des-mcp`.

## 5. CLI Workflow Check/Watch & Viewer Integration (`crates/des-py`, `python/des_framework`, `viz-viewer/`)

- [x] 5.1 Expose `verify_requirements_with_viz_json` and `render_mermaid_diagram_json` in `crates/des-py` and add `des workflow check` and `des workflow watch` subcommands in `python/des_framework/cli.py` (atomic `--viz-out` and `--mermaid-out` writes, non-zero exit on `Fail`/`StaticError`).
- [x] 5.2 Update `viz-viewer/` (`src/types.ts`, `src/App.tsx`) to:
  - auto-load `bundle.verification` into the verification scorecard overlay when present,
  - display `description` and `code_ref` (`file`, `symbol`, `route_or_event`, `notes`) in the block inspector panel, and
  - support optional `?bundle=<url>&watch=1` live-reload polling so `des workflow watch` refreshes the viewer automatically.
- [x] 5.3 Add Vitest unit/integration tests in `viz-viewer/` for embedded verification auto-load and `code_ref` inspector rendering; verify via `npm test && npm run build` in `viz-viewer/`.

## 6. Agent Skill & Login/MFA Reference E2E Test

- [x] 6.1 Author `skills/des-software-workflow/SKILL.md` documenting the 5-stage codebase-anchored workflow design loop (*Discover → Formalize with `code_ref` → Verify invariants & SLAs → Visualize deterministically → Translate to code*) and register it in `des init-agent` and `AGENTS.md`.
- [x] 6.2 Add `e2e_software_login_mfa_auth_workflow_verifies_security_invariants_and_slas` to `crates/des-verify/tests/e2e_systems.rs` demonstrating `code_ref` traceability, a buggy baseline caught by `SinkAttrInvariant` (MFA bypass) and SLA saturation, a verified passing redesign, combined `VizBundle` export, and deterministic Mermaid output.

## 7. Full Verification

- [x] 7.1 Run `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo test -p des-verify --test e2e_systems -- --nocapture`, and `npm test && npm run build` in `viz-viewer/`, confirming all checks pass with zero warnings.
