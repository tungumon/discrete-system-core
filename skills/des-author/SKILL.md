---
name: des-author
description: Author valid, composition-only discrete-event simulations using des_framework, des_manufacturing, the compiled Expression DSL, ModelIR JSON, des-validator, and VizBundle export.
---

# discrete-system-core Authoring Guide

Follow these opinionated rules when creating or modifying simulations. You do **not** need to inspect Rust kernel source files.

## 1. Strict Architecture Rules

- **Composition only**: Never subclass `Source`, `Queue`, `Processor`, `Sink`, `Combiner`, `Splitter`, `Seize`, `Release`, `Model`, `CompiledModel`, or `Expr`. Define reusable domain blocks strictly via `CompositeBlueprint`.
- **Zero Python callbacks**: Never pass lambdas or Python functions anywhere. Use the compiled **Expression DSL** (`Duration`, `local`, `global_`, `entity`, `pool`, `block`, `port`, `if_`, `uniform`, `normal`, `exponential`, `triangular`, `bernoulli`).
- **Explicit lexical scoping**: Variables and pools declared inside a `CompositeBlueprint` are private per instance. Opt into root globals/pools with `.import_global(name)` and `.import_pool(name)`.
- **Slash-delimited paths**: Flattened composite children use `/` (for example, `ws1/proc`, `line_a/q`).
- **Zero polling**: All flow control, guards, schedules, failures, and signals are purely event-driven.

## 2. Core Workflow

1. Import primitives from `des_framework` and domain blueprints from `des_manufacturing` (`Workstation`, `AssemblyStation`, `Buffer`, `QualityGate`, `ShiftWorkforce`).
2. Construct `Model(name, calendar_anchor=...)`, declare variables/pools/schedules, add blocks, connect ports, and schedule dynamic `RuntimeCommand` edits (`connect`, `disconnect`, `set_enabled`, `set_capacity`, `swap_schedule`, `swap_routing`, `swap_discipline`).
3. Validate and compile via `m.build()` (or `des_validate_model` in `des-mcp`). Fix any diagnostics (`DES-E101`..`DES-E303`) using their `hint` field.
4. Export portable `ModelIR` JSON with `compiled.to_ir_json()` and validate against `docs/schema/model-ir.schema.json` when authoring raw JSON.
5. Inspect KPIs via `sim.block_kpis(path)`, `sim.module_kpis(path)`, `sim.pool_kpis(key)`, and `sim.all_kpis()`.

## 3. Exporting a `VizBundle`

Enable keyframe-indexed recording before running the simulation:

```python
sim = m.build().create_simulation(seed=42)
sim.enable_viz_recording(keyframe_interval=100, start_tick=0, end_tick=5000, module_prefix=None)
sim.run_until(5000)
sim.export_viz_bundle("out/run.desviz.json")
```

Load `out/run.desviz.json` in the standalone `viz-viewer/` static web app for Level 2 replay, composite drill-down, and KPI trend inspection.
