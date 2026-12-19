# Design: Agentic Software & Engineering Workflow Design, Verification, and Continuous Deterministic Visualization

## Context

`discrete-system-core` already provides:
- `des-ir`: serializable `ModelIR`, `RequirementsSpec`, `VerificationReport`, and `VizBundle` schemas.
- `des-validator`: 3-stage static structural, semantic/type, and liveness/zero-time-cycle checks.
- `des-core`: encapsulated, zero-polling, deterministic Rust discrete-event kernel with `VizBundle` recording.
- `des-verify`: multi-seed formal SLA verification, bottleneck diagnosis, scenario comparison, and parameter sweeps.
- `des-mcp`: stdio JSON-RPC 2.0 server exposing `des_validate_model`, `des_run_simulation`, `des_verify_requirements`, `des_compare_scenarios`, `des_diagnose_bottlenecks`, and `des_parameter_sweep`.
- `viz-viewer/`: React/Vite interactive 2D replay viewer with a verification overlay.

To turn this into a general-purpose **software & engineering workflow design, simulation, verification, and continuous visualization companion** (with no runtime execution engine), we need four tightly scoped extensions that preserve all non-negotiable framework constraints (composition-only, 100% compiled Expression AST, strict encapsulation, zero polling, `BTreeMap`/`BTreeSet` determinism, and backwards-compatible `#[serde(default)]` IR).

## Goals / Non-Goals

### Goals
- Anchor workflow nodes to real repository files, symbols, and routes/events via optional `CodeRef` metadata in `ModelIR` and `VizBundle`.
- Verify **behavioral correctness invariants** (e.g., auth/MFA security invariants) on entities reaching sinks using compiled boolean `Expr` predicates, alongside existing timing/throughput/utilization SLAs.
- Make deterministic visualization a single-step, continuous byproduct of verification: embed `VerificationReport` in `VizBundle`, export it directly from `des_verify_requirements`, render deterministic Mermaid flowcharts via `des_render_diagram`, and add `des workflow check|watch` + live-reload in `viz-viewer`.
- Provide a repeatable `des-software-workflow` agent skill and a realistic Login/MFA authentication workflow E2E test.

### Non-Goals
- No production runtime execution engine (virtual clock simulation & verification only).
- No language-specific source-code AST parsers (agents/users author and maintain `code_ref` links).
- No breaking changes to existing `ModelIR`, `RequirementsSpec`, or `VizBundle` JSON schemas.

## Decisions

### 1. Code Traceability Metadata (`des-ir` → `des-core` → `viz-viewer`)
- Add `CodeRef` to `crates/des-ir/src/model.rs`:
  ```rust
  #[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
  pub struct CodeRef {
      #[serde(default, skip_serializing_if = "Option::is_none")]
      pub file: Option<String>,
      #[serde(default, skip_serializing_if = "Option::is_none")]
      pub symbol: Option<String>,
      #[serde(default, skip_serializing_if = "Option::is_none")]
      pub route_or_event: Option<String>,
      #[serde(default, skip_serializing_if = "Option::is_none")]
      pub notes: Option<String>,
  }
  ```
- Add `#[serde(default, skip_serializing_if = "Option::is_none")] pub description: Option<String>` and `#[serde(default, skip_serializing_if = "Option::is_none")] pub code_ref: Option<CodeRef>` to `BlockSpec` and `VizTopologyBlock`.
- During model flattening in `des-core`, propagate `description` and `code_ref` from each leaf `BlockSpec` (and, when a composite block itself carries a `code_ref`, also attach it to the corresponding `ModuleNode` in `VizBundle.module_tree` so composite-level architecture links are visible even when collapsed).

### 2. Compiled Behavioral Invariants (`des-ir`, `des-core`, `des-verify`)
- Extend `RequirementMetric` in `crates/des-ir/src/verify.rs` with:
  ```rust
  /// Fraction `[0.0, 1.0]` of entities exiting the targeted `Sink` that satisfy
  /// the compiled boolean `predicate` `Expr`.
  SinkAttrInvariant { predicate: Expr },
  ```
- **Why inside `des-core` sink tracking instead of post-hoc entity dumps?**
  - Evaluating compiled `Expr` invariants during sink exit keeps memory $O(1)$ per sink (just `(matched_count, total_count)` counters per registered invariant) instead of retaining every exited entity's attribute map in memory for long simulations.
  - Before running a seed in `des-verify`, collect all `SinkAttrInvariant` predicates targeting sinks, type-check each predicate to `Bool` via `des-validator`'s expression type-checker (failing cleanly with a diagnostic if non-boolean), and register them on the `Simulation` via an encapsulated method `sim.register_sink_invariant(sink_path, id, compiled_expr)`.
  - On each entity exit at a `Sink`, `des-core` evaluates registered compiled predicates against the exiting entity's attributes (zero polling, zero callbacks, deterministic) and increments `(matched, total)`.
  - `des-verify` reads the resulting ratio `matched / total` (or `None` if `total == 0`, which fails `>= 1.0` unless explicitly tolerated) and evaluates it with the existing `ComparisonOp` and `ReplicationRule` machinery (`AllSeeds`, `Mean`, `WorstCase`, etc.).

### 3. Single-File `VizBundle` with Embedded `VerificationReport`
- Add `#[serde(default, skip_serializing_if = "Option::is_none")] pub verification: Option<VerificationReport>` to `VizBundle` in `crates/des-ir/src/viz.rs`.
- In `des-verify`, add a helper `verify_requirements_with_viz(model, spec, config, viz_opts) -> (VerificationReport, Option<VizBundle>)` (or optional `VizCaptureOptions` on `VerificationConfig`):
  - Runs the first seed with `VizBundle` recording enabled, attaches the full multi-seed `VerificationReport` to `bundle.verification`, and returns both.
- In `des-mcp`:
  - `des_verify_requirements` accepts optional `viz_bundle_path: String` and `keyframe_interval: u64`. When set, it writes the combined `VizBundle` atomically (write to `.tmp` + rename) so `viz-viewer` never reads a half-written JSON file during live reload.
  - Add `des_render_diagram` taking `{ model, verification?, include_code_refs? }` and returning `{ mermaid: String }`.
    - Implemented as a pure, deterministic Rust function in `des-ir` or `des-verify` (so both `des-mcp` and `des workflow check|watch` share the exact same renderer).
    - Uses `BTreeMap` / declared IR order so identical inputs produce byte-for-byte identical Mermaid `flowchart LR` output.
    - Renders composite blocks as `subgraph`, edges with port labels (`from_port -> to_port`), optional `code_ref` subtitles (`src/auth/login.ts::verifyPassword`), and CSS `classDef` highlights for bottlenecks (amber/red) and PASS/FAIL sinks (green/red) when `verification` is supplied.

### 4. Continuous Local Workflow Loop (`des workflow check|watch` & `viz-viewer`)
- Add `workflow` subcommand group in `python/des_framework/cli.py` (calling into the native Rust `des-verify` / `des-mcp` or `des-py` bindings):
  - `des workflow check <model.json> --requirements <req.json> [--viz-out <bundle.json>] [--mermaid-out <diagram.mmd>] [--stop-tick 2000] [--seeds 3]`
  - `des workflow watch <model.json> --requirements <req.json> [--viz-out <bundle.json>] [--mermaid-out <diagram.mmd>] [--interval-ms 500]`
    - Watches `mtime` of the model and requirements files; on change, re-validates, re-verifies, atomically rewrites `--viz-out` and `--mermaid-out`, and prints the concise PASS/FAIL scorecard + top bottlenecks to the terminal.
- In `viz-viewer/src/App.tsx`:
  - When a loaded `VizBundle` has `bundle.verification`, automatically set the verification state so the scorecard overlay and bottleneck badges appear immediately.
  - Display `code_ref` (`file`, `symbol`, `route_or_event`, `notes`) and `description` in the block inspector panel when selecting a node.
  - Support an optional `?bundle=<url>&watch=1` query parameter (or "Auto-reload" toggle) that polls `HEAD`/`GET` on the local bundle URL (comparing `ETag`/`Last-Modified` or hash) to refresh the canvas seamlessly whenever `des workflow watch` or `des_verify_requirements` updates the file.

### 5. Software Workflow Agent Skill & Login/MFA Reference Example
- Create `skills/des-software-workflow/SKILL.md` documenting the 5-step codebase-grounded loop (*Discover → Formalize with `code_ref` → Verify invariants & SLAs → Visualize deterministically → Implement & keep synced*) and register it in `des init-agent`.
- Add `e2e_software_login_mfa_auth_workflow_verifies_security_invariants_and_slas` to `crates/des-verify/tests/e2e_systems.rs`:
  - Models a realistic auth flow: `login_traffic` → `RateLimiter` (`429_throttled`) → `CredentialCheck` (`401_rejected` on bad password) → `MfaDecision` (`mfa_required` attr) → `MfaChallenge` (with queue/processing timeout → `mfa_timeout`) → `SessionStore` → `authenticated`.
  - Attaches `code_ref` metadata to every stage (e.g., `src/auth/rate_limit.ts`, `src/auth/password.ts`, `src/auth/mfa.ts`, `src/auth/session.ts`).
  - Demonstrates:
    1. A **security-buggy baseline** (missing MFA check or misrouted edge allowing `mfa_required == true && mfa_verified == false` into `authenticated`) caught immediately by `SinkAttrInvariant`.
    2. A **capacity-starved baseline** (1 auth DB worker under credential-stuffing spike) failing p95 login SLA and diagnosing `cred_check` bottleneck.
    3. A **fixed, right-sized workflow** passing 100% of security invariants and latency/throughput SLAs across 3 seeds, emitting a combined `VizBundle` (with embedded `verification` and `code_ref`s) and deterministic Mermaid diagram.

## Risks / Trade-offs

- **Invariant predicate expression scope:** `SinkAttrInvariant` evaluates against entity attributes (`entity.attr(...)`), literals, and boolean/comparison operators. It should clearly reject unsupported expressions (e.g., referencing block-local variables not bound to the sink) during validation.
- **Python venv availability in some environments:** Because `des-mcp` and `des-verify` are pure Rust, keeping the Mermaid renderer and `verify_requirements_with_viz` in Rust ensures every MCP user and Rust CLI/test gets full functionality even without a Python virtualenv, while `des-py` exposes the same functions to `python/des_framework/cli.py`.
- **Atomic file writes for live reload:** Writing `viz_bundle_path` via temp-file + `fs::rename` avoids partial JSON reads in `viz-viewer` during `des workflow watch`.
