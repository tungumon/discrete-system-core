# discrete-system-core

Open-source (**MIT License**), agent-friendly discrete-event simulation (DES) framework featuring a zero-polling Rust kernel, language-agnostic `ModelIR` JSON + compiled Expression AST, opinionated composition-only Python SDK, manufacturing domain library, Level 2 post-run replay viewer, portable cross-agent skills, and a local stdio MCP server.

## Architecture

- **`crates/des-ir`**: Opaque IDs, `ModelIR`, typed `Expr` AST, `Effect` hooks, KPI snapshots, `RequirementsSpec`/`VerificationReport`, `VizBundle`, and JSON Schema export (`docs/schema/model-ir.schema.json`, `docs/schema/viz-bundle.schema.json`).
- **`crates/des-validator`**: 3-stage static validator (structural, semantic/type/scope/`Seize`-`Release`, liveness/deadlock/zero-time cycle) + incremental dynamic mutation validator (`DES-E101`..`DES-E303`).
- **`crates/des-core`**: Encapsulated, deterministic integer-tick (`Tick(u64)`) simulation engine with flow primitives (`Source`, `Queue`, `Processor`, `Sink`, `Combiner`, `Splitter`, `Seize`, `Release`, `TaktLine`), composite flattening, schedules/breaks/vacations, MTBF/MTTR breakdowns, interrupt policies, virtual-flushed observability/KPIs, and keyframe-indexed `VizRecorder`.
- **`crates/des-verify`**: Formal requirements verification engine: multi-seed Monte Carlo evaluation with warm-up, end-to-end lead-time breakdown (value-add vs. wait vs. blocked), ranked block/pool bottleneck attribution, side-by-side scenario comparison, and automated parameter sweeps.
- **`crates/des-workflow` / `python/des_workflow`**: Composition-only general process and business workflow blueprints (`HumanTask`, `ApprovalGate`, `BatchStep`, `PriorityTriage`).
- **`crates/des-py`**: PyO3 native extension (`des_framework._native`).
- **`python/des_framework`**: Sealed, composition-only Python SDK + `des` CLI (`des init-agent`, `des check-env`).
- **`python/des_manufacturing`**: Manufacturing domain library (`Workstation`, `AssemblyStation`, `Buffer`, `QualityGate`, `ShiftWorkforce`, `ParallelStation`, `TaktLine`) built purely with `CompositeBlueprint`.
- **`viz-viewer/`**: Independently deployable static Vite + React + TypeScript Level 2 replay viewer with optional `VerificationReport` scorecard and bottleneck heat-map overlay.
- **`crates/des-mcp`**: Lightweight local stdio JSON-RPC 2.0 MCP server (`des_check_env`, `des_get_schema`, `des_list_blocks`, `des_validate_model`, `des_run_simulation`, `des_verify_requirements`, `des_compare_scenarios`, `des_diagnose_bottlenecks`, `des_parameter_sweep`).

## Quick Start

```bash
python3 -m venv .venv
VIRTUAL_ENV=.venv .venv/bin/maturin develop
.venv/bin/pytest
```

See [`docs/quickstart.md`](docs/quickstart.md) for runnable Python and `ModelIR` JSON examples, and [`docs/reference/visualization.md`](docs/reference/visualization.md) for exporting `.desviz.json` bundles and deploying `viz-viewer/`.

## Agent Setup (Antigravity, Claude Code, Codex)

Install portable skills (`skills/des-setup/SKILL.md`, `skills/des-author/SKILL.md`) and print ready-to-use stdio MCP client configs:

```bash
cargo build --release -p des-mcp
.venv/bin/des init-agent --target antigravity,claude-code,codex
```

## License

Licensed under the [MIT License](LICENSE).
