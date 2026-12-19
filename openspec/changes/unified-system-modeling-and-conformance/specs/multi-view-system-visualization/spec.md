# Spec Delta: Multi-View System Visualization

## Purpose

Projects any `ModelIR` (optionally enriched with `VerificationReport` and `ConformanceReport`) deterministically into four complementary views—**System View**, **Module View**, **Part (Atomic) View**, and **Dependency & Conformance View**—across both `des_render_diagram` (MCP/CLI) and `viz-viewer/`, enabling engineers and domain experts to inspect cross-system boundaries and visually verify semantics at every level of detail.

## ADDED Requirements

### Requirement: Four Deterministic View Projections in Renderer and MCP
`des-verify` and `des-mcp` (`des_render_diagram`) SHALL accept a `view` parameter (`"system" | "module" | "part" | "dependency"`, defaulting to `"module"`) plus an optional `scope_module: Option<String>` and optional `conformance: Option<ConformanceReport>`, producing byte-for-byte deterministic Mermaid output for each view:
- **`system`:** groups subsystems by `SystemDomain` (`workflow`, `software`, `physical`, `human`, `external`) and highlights cross-domain edges and `Signal`/`Await` boundary channels.
- **`module`:** renders composite modules, services, resource pools, and top-level flow with bottleneck and conformance badges.
- **`part`:** expands into the 12 indivisible atomic primitives inside `scope_module` (or root) showing every `Action`, `Decision`, `Signal`, `Await`, `Queue`, and `Processor`.
- **`dependency`:** renders the `ModelIR.dependencies` DAG (AND/OR/K-of-N gates, prerequisite edges, cross-system signal dependencies, and `ConflictsWith` edges) annotated with verification and conformance status.

#### Scenario: Same cyber-physical ModelIR renders all 4 deterministic views
- **WHEN** `des_render_diagram` is invoked on a cyber-physical model with `view = "system"`, `"module"`, `"part"`, and `"dependency"`
- **THEN** each call returns a valid, byte-for-byte deterministic Mermaid diagram tailored to that abstraction level without mutating the underlying `ModelIR`.

### Requirement: Multi-View Switcher and Dependency/Conformance Overlay in Viz Viewer
`viz-viewer/` SHALL provide a top-level view switcher (**System** | **Module** | **Part** | **Dependency**) over the loaded `VizBundle` (including embedded `verification` and `conformance` reports):
- **System View** groups nodes into domain swimlanes/containers and visually distinguishes cross-domain boundary channels (`Signal`/`Await`).
- **Module View** and **Part View** support smooth composite drill-down down to the 12 atomic primitives.
- **Dependency View** renders the `dependencies` DAG with interactive highlighting of upstream prerequisites and downstream dependents.
- Nodes display Tier 1/2/3 conformance badges (`Static OK`, `Agent Verified`, `Needs Human Review`, `Drifted / Missing`) so domain experts can visually audit what cannot be checked statically.

#### Scenario: Engineer switches from System View to Dependency View in viz-viewer
- **WHEN** an engineer loads a `VizBundle` with domain metadata, `dependencies`, and an embedded `ConformanceReport` in `viz-viewer` and clicks the **Dependency** tab
- **THEN** `viz-viewer` renders the prerequisite DAG and highlights every node's conformance tier badge and `RealityBinding` details in the inspector panel.
