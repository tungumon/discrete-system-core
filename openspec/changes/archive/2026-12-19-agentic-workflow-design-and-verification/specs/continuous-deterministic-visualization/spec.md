# Spec Delta: Continuous Deterministic Visualization

## Purpose

Unifies simulation replay, formal verification scorecards, and code traceability into a single deterministic `VizBundle`, adds deterministic Mermaid diagram rendering via `des-mcp`, and provides a local `des workflow check` / `des workflow watch` CLI loop so diagrams and viewers stay continuously synchronized as an agent or developer edits a workflow.

## ADDED Requirements

### Requirement: Verification Report Embedded in VizBundle
`des-ir` SHALL add an optional, `#[serde(default)]` field `verification: Option<VerificationReport>` to `VizBundle`. When loaded into `viz-viewer`, if `bundle.verification` is present, the viewer SHALL automatically populate the verification scorecard overlay (PASS/FAIL status, requirement table, and bottleneck highlights) without requiring a separate file upload.

#### Scenario: Single-file VizBundle opens with both replay and verification overlay
- **WHEN** a `VizBundle` containing a non-null `verification` field is loaded in `viz-viewer`
- **THEN** `viz-viewer` immediately renders the topology, replay timeline, `code_ref` details, bottleneck badges, and requirement PASS/FAIL verdicts from that single file.

### Requirement: Atomic Verification + VizBundle Export in MCP
`des-mcp`'s `des_verify_requirements` tool SHALL accept an optional `viz_bundle_path` parameter (and optional `keyframe_interval`). When provided, `des_verify_requirements` SHALL run the first deterministic seed with `VizBundle` recording enabled, attach the resulting `VerificationReport` to `bundle.verification`, write the JSON bundle to `viz_bundle_path`, and include `viz_bundle_path` in the tool response.

#### Scenario: Agent verifies a workflow and emits a visual bundle in one tool call
- **WHEN** an agent invokes `des_verify_requirements` with `model`, `requirements`, `stop_tick`, and `viz_bundle_path: "docs/workflows/login.viz.json"`
- **THEN** the tool returns the `VerificationReport` JSON and writes a valid `VizBundle` (with embedded `verification`) to `docs/workflows/login.viz.json`.

### Requirement: Deterministic Mermaid Diagram Rendering in MCP
`des-mcp` SHALL expose a `des_render_diagram` tool accepting a `ModelIR` and an optional `VerificationReport` (plus optional `include_code_refs: bool`) and returning a deterministic Mermaid `flowchart LR` string generated directly from the IR graph (preserving composite boundaries as subgraphs, port labels on edges, optional `code_ref` annotations, and bottleneck/PASS/FAIL styling when a `VerificationReport` is supplied).

#### Scenario: Identical inputs always produce byte-for-byte identical Mermaid output
- **WHEN** `des_render_diagram` is called twice with the same `ModelIR` and `VerificationReport`
- **THEN** both calls return byte-for-byte identical Mermaid output using deterministic `BTreeMap`/IR ordering, with bottleneck blocks highlighted and `code_ref` labels rendered when enabled.

### Requirement: Local Workflow Check and Watch CLI Loop
`python/des_framework/cli.py` SHALL provide `des workflow check <model.json> --requirements <req.json> [--viz-out <bundle.json>] [--mermaid-out <diagram.mmd>] [--stop-tick N] [--seeds K]` and `des workflow watch ...` subcommands. `check` SHALL exit with code `0` on `VerificationStatus::Pass` and non-zero on `Fail`/`StaticError`, writing updated deterministic visualization artifacts on every run. `watch` SHALL monitor the model and requirements files for changes, re-run verification, atomically rewrite the `VizBundle` and Mermaid outputs, and print a concise diff/scorecard to stdout.

#### Scenario: Editing a workflow file refreshes verification and visualization automatically
- **WHEN** a developer or agent edits `login.model.json` while `des workflow watch` is running
- **THEN** `des workflow watch` detects the change, re-validates and re-verifies the workflow, atomically updates `login.viz.json` and `login.mmd`, and `viz-viewer` (when pointed at the local bundle URL with live-reload enabled) refreshes its canvas and verification overlay automatically.
