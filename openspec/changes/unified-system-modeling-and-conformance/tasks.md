# Tasks

## Phase 1: Atomic Workflow Control Primitives & Cross-System Domains (`des-ir`, `des-validator`, `des-core`)

- [x] 1.1 Add `SystemDomain` (`Workflow`, `Software`, `Physical`, `Human`, `External`), `BoundaryContract`, `DecisionBranch`, and the 4 new `BlockKind` variants (`Action`, `Decision`, `Signal`, `Await`) to `crates/des-ir/src/model.rs`, plus `#[serde(default)]` `domain: Option<SystemDomain>` on `BlockSpec`, `CompositeBlueprint`, `VizTopologyBlock`, and `ModuleNode`; verify JSON roundtrip and backwards compatibility via `cargo test -p des-ir`.
- [x] 1.2 Extend `crates/des-validator` with Stage 1–3 validation rules for `Action` (valid duration & effect types), `Decision` (declared branch/default ports, boolean branch conditions), `Signal` (non-empty channel, valid payload/latency exprs), and `Await` (required `exception` port when `timeout` is `Some`, valid timeout expr); add validator unit tests and verify via `cargo test -p des-validator`.
- [x] 1.3 Implement zero-polling execution of `Action`, `Decision`, `Signal`, and `Await` (including encapsulated `SignalBroker` correlation matching, optional delivery latency, `merge_payload`, and lazy-cancelled `AwaitTimeout`) in `crates/des-core`, propagating `domain` into `VizBundle`; add `des-core` integration tests (Auth Decision + Cyber-Physical Crane `Signal`/`Await` handshake with `polling_events_count() == 0`) and verify via `cargo test -p des-core`.

## Phase 2: Executable Dependency Graph (`des-ir`, `des-validator`, `des-core`)

- [x] 2.1 Add `DependencyScope`, `DependencyExpr` (`StepCompleted`, `SignalReceived`, `ExprGuard`, `AllOf`, `AnyOf`, `AtLeast`, `Not`, `ConflictsWith`), `DependencyRule`, and `#[serde(default)] pub dependencies: Vec<DependencyRule>` to `ModelIR` (and `VizBundle.dependencies`) in `crates/des-ir`; verify roundtrip via `cargo test -p des-ir`.
- [x] 2.2 Add static dependency-graph validation in `crates/des-validator` detecting unknown block/module paths, circular `StepCompleted` prerequisite cycles (`DEPENDENCY_CYCLE`), unsatisfiable `AtLeast { k, of }` bounds, and non-boolean `ExprGuard` expressions; verify via `cargo test -p des-validator`.
- [x] 2.3 Implement zero-polling reactive dependency gating in `crates/des-core` (reverse trigger indices on step completion, signal delivery, conflict release, and `ExprGuard` variable mutations) and add tests for AND, OR, K-of-N, cross-system signal, and `ConflictsWith` dependencies; verify via `cargo test -p des-core`.

## Phase 3: 3-Tier Reality Conformance Engine (`des-ir`, `des-verify`, `des-mcp`, `des-py`, CLI)

- [x] 3.1 Add `RealityBinding` (`Code(CodeRef)`, `Physical(PhysicalRef)`, `Human(HumanSopRef)`), `ConformanceTier`, `ConformanceStatus`, `ConformanceFinding`, `AgentAuditItem`, and `ConformanceReport` to `crates/des-ir` (with `#[serde(default)]` `reality_binding` on `BlockSpec`/`VizTopologyBlock`/`ModuleNode` and `conformance: Option<ConformanceReport>` on `VizBundle`); verify via `cargo test -p des-ir`.
- [x] 3.2 Implement `check_codebase_conformance(model, repo_root, agent_audits)` in `crates/des-verify` covering Tier 1 static codebase checks (safe canonicalized path lookup, symbol & route/event presence, `code_coverage_ratio`), Tier 2 Agent semantic audit merging, and Tier 3 human visual sign-off aggregation; add unit tests covering `Verified`, `MissingFile`, `MissingSymbol`, `Unanchored`, `PendingPhysicalData`, and path-traversal rejection; verify via `cargo test -p des-verify --lib`.
- [x] 3.3 Expose `des_check_conformance` in `crates/des-mcp`, expose `check_codebase_conformance_json` in `crates/des-py`, and add `des workflow conformance <model.json> --repo-root <dir> [--audits <audits.json>] [--viz-out <bundle.json>]` in `python/des_framework/cli.py`; verify via `cargo test -p des-mcp`.

## Phase 4: 4-View Deterministic Visualization (`des-verify`, `des-mcp`, `viz-viewer/`)

- [x] 4.1 Add `DiagramView` (`System`, `Module`, `Part`, `Dependency`) and `render_mermaid_view(model, view, scope_module, verification, conformance, include_bindings)` in `crates/des-verify/src/mermaid.rs`, and update `des_render_diagram` in `crates/des-mcp` (and `des workflow check|watch`) to accept `view`, `scope_module`, and `conformance`; verify deterministic output across all 4 views via `cargo test -p des-verify --lib && cargo test -p des-mcp`.
- [x] 4.2 Update `viz-viewer/` (`src/types/vizBundle.ts`, `src/App.tsx`, `src/components/FlowCanvas.tsx`, `src/components/KpiPanel.tsx`) to add the 4-tab view switcher (**System** | **Module** | **Part** | **Dependency**), domain swimlane grouping & `Signal`/`Await` boundary connectors in System View, interactive Dependency DAG view, and Tier 1/2/3 Conformance badges + `RealityBinding` inspector card.
- [x] 4.3 Add Vitest tests in `viz-viewer/` covering all 4 view switches, Dependency DAG rendering, and Conformance overlay badges; verify via `npm test && npm run build` in `viz-viewer/`.

## Phase 5: Cyber-Physical E2E Reference, Schemas, Skill & Full Verification

- [x] 5.1 Regenerate `docs/schema/model-ir.schema.json`, `docs/schema/viz-bundle.schema.json`, and export `docs/schema/conformance-report.schema.json`; update `skills/des-software-workflow/SKILL.md` to document the 12 atomic primitives, executable `DependencyGraph`, 4 views, and 3-tier conformance loop.
- [x] 5.2 Add System 12 (`e2e_cyber_physical_smart_warehouse_workflow_crane_dependencies_and_conformance`) to `crates/des-verify/tests/e2e_systems.rs` exercising WMS Auth/Order workflow + Automated Crane & CNC Machine via `Signal`/`Await`, executable AND/OR `DependencyGraph`, all 4 deterministic Mermaid views, and Tier 1 + Tier 2 codebase conformance verification against a temp repo fixture.
- [x] 5.3 Run full verification (`python3 scripts/validate_openspec.py`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo test -p des-verify --test e2e_systems -- --nocapture`, and `npm test && npm run build` in `viz-viewer/`).
