# Proposal: Agentic Software & Engineering Workflow Design, Verification, and Continuous Deterministic Visualization

## Why

Software and engineering workflows—even seemingly simple ones like user login with rate limiting, password verification, MFA timeouts, and session issuance—quickly accumulate subtle edge cases, concurrency bottlenecks, retry storms, and security/correctness hazards. Today, developers and AI agents design these workflows with informal text or hand-drawn diagrams that cannot be statically checked, simulated, or kept synchronized with the codebase.

`discrete-system-core` already provides a deterministic Rust discrete-event kernel (`des-core`), 3-stage static validator (`des-validator`), formal SLA verifier (`des-verify`), domain libraries (`des-software`, `des-workflow`, `des-manufacturing`), stdio MCP server (`des-mcp`), and interactive replay viewer (`viz-viewer`). However, four small gaps prevent it from serving as a seamless, continuous **design → verify → visualize → implement** companion for any software or engineering workflow (simulation and verification only; no runtime workflow execution engine):

1. **No code-to-workflow traceability:** `ModelIR` blocks cannot declare links to real repository files, symbols, or HTTP/event endpoints, so agents cannot anchor workflow steps to existing code or detect drift.
2. **Performance SLAs only—no behavioral correctness invariants:** `des-verify` checks timing, throughput, and utilization, but cannot assert state/attribute invariants (e.g., *"no unauthenticated or non-MFA-verified entity ever reaches `SessionIssued`"*) or branch/path coverage.
3. **Disconnected visualization loop:** `des_verify_requirements` does not emit a combined `VizBundle` (with the `VerificationReport` embedded) or a deterministic Mermaid diagram, and there is no `des workflow watch` CLI loop to continuously re-verify and refresh the viewer as an agent edits a workflow.
4. **No software-design agent playbook:** Existing skills cover general process design, but lack a dedicated codebase-grounded loop (*Discover code → Formalize `ModelIR` + `code_ref` → Verify correctness & SLAs → Visualize deterministically → Guide implementation*).

## What Changes

- **Code-to-Workflow Traceability (`des-ir`, `des-core`, `viz-viewer`):**
  - Add optional, backwards-compatible `description: Option<String>` and `code_ref: Option<CodeRef>` (`file`, `symbol`, `route_or_event`, `notes`) fields to `BlockSpec` and propagate them into `VizTopologyBlock` so every node in `viz-viewer` displays its mapped source file/symbol and links back to the codebase.
  - Add an optional `verification: Option<VerificationReport>` field to `VizBundle` so a single portable JSON file carries topology, deterministic replay trace, KPIs, code links, and PASS/FAIL requirement scorecards.
- **Behavioral Correctness Invariants & Coverage (`des-ir`, `des-core`, `des-verify`):**
  - Extend `RequirementsSpec` / `RequirementMetric` with deterministic behavioral invariants evaluated on exiting entities at sinks or blocks (e.g., `SinkAttrInvariant` checking a compiled boolean `Expr` holds for 100% of entities exiting a sink, and `BranchReached` / `PathCoverage` verifying required paths and exception handlers are actually exercised during simulation).
  - Keep 100% compiled Expression AST evaluation (no Python callbacks, zero polling).
- **Continuous Deterministic Visualization & CLI/MCP Workflow Loop (`des-mcp`, `python/des_framework`, `viz-viewer`):**
  - Extend `des_verify_requirements` in `des-mcp` with optional `viz_bundle_path` to atomically emit a combined `VizBundle` (including `verification` report and `code_ref` topology) in one deterministic call.
  - Add a `des_render_diagram` MCP tool returning a deterministic Mermaid flowchart derived directly from `ModelIR` (optionally annotated with `VerificationReport` PASS/FAIL badges, bottleneck highlights, and `code_ref` labels) for instant rendering in chat, PRs, and docs.
  - Add `des workflow check` and `des workflow watch` CLI subcommands (and live-poll/reload support in `viz-viewer` when pointed at a local bundle URL) so editing `*.model.json` / `*.requirements.json` automatically re-validates, re-verifies, regenerates `viz-bundle.json` + Mermaid, and refreshes the viewer deterministically.
- **Agent Skill & Reference Software Workflow Example (`skills/`, `crates/des-verify/tests/`):**
  - Add a `skills/des-software-workflow/SKILL.md` playbook teaching local agents how to map existing application code to `ModelIR`, verify both correctness invariants and SLAs, visualize continuously, and translate verified designs back into application code.
  - Add an end-to-end **Login & MFA Authentication Workflow** test in `crates/des-verify/tests/e2e_systems.rs` demonstrating `code_ref` traceability, behavioral security invariants (zero unauthenticated/unverified-MFA sessions, zero silent MFA timeout drops), brute-force rate-limiting under spike load, and combined `VizBundle` + Mermaid export.

## Out of Scope

- **Production runtime workflow execution:** `discrete-system-core` remains strictly a **design, simulation, and formal verification** engine (virtual integer-tick clock). It will not execute live production HTTP requests, manage durable job queues, or replace runtime orchestrators like Temporal or n8n.
- **Automatic AST parsing of arbitrary application languages:** Code-to-workflow mapping (`code_ref`) is authored and maintained by the user or coding agent; this change does not build language-specific static parsers for TypeScript/Python/Go.

## Capabilities

### New Capabilities

- `code-traceability-and-invariants`: Optional `code_ref` + `description` metadata on `ModelIR` blocks propagated into `VizBundle`, plus compiled-`Expr` behavioral correctness invariants (`SinkAttrInvariant`) and branch-reachability checks in `des-verify`.
- `continuous-deterministic-visualization`: Single-file `VizBundle` embedding `VerificationReport`, `des_verify_requirements` bundle export, deterministic `des_render_diagram` Mermaid output, and `des workflow check` / `des workflow watch` live verification + viewer refresh loop.
- `agentic-software-workflow-loop`: Portable `des-software-workflow` agent skill and a verified Login/MFA authentication workflow E2E example demonstrating codebase-anchored software workflow design.

### Modified Capabilities

- None (all `des-ir` additions use `#[serde(default)]` for full backwards compatibility with existing `ModelIR`, `RequirementsSpec`, and `VizBundle` files).

## Impact

- **Crates touched:** `crates/des-ir` (`model.rs`, `verify.rs`, `viz.rs`), `crates/des-core` (sink attribute invariant tracking & `VizBundle` metadata propagation), `crates/des-verify` (invariant evaluation & Login/MFA E2E test), `crates/des-mcp` (`des_verify_requirements` bundle export + `des_render_diagram` tool).
- **Schemas & Docs:** Regenerate `docs/schema/model-ir.schema.json` and `docs/schema/viz-bundle.schema.json`; update `docs/reference/observability.md` and `docs/reference/visualization.md`.
- **CLI & Viewer:** `python/des_framework/cli.py` (`des workflow check|watch`) and `viz-viewer/` (display `code_ref` inspector card + auto-load embedded `verification` report + optional live-reload polling for `des workflow watch`).
- **Skills:** Add `skills/des-software-workflow/SKILL.md` and register it in `des init-agent`.
