# Visualization & `VizBundle` Reference

`discrete-system-core` separates simulation execution from visualization. Headless runs export a self-contained, versioned **Level 2** replay file (`.desviz.json`), and `viz-viewer/` is a separately deployable static web application that renders any compatible bundle with zero runtime dependency on Rust or Python.

## 1. Schema Contract

- Canonical JSON Schema: [`docs/schema/viz-bundle.schema.json`](../schema/viz-bundle.schema.json) (`schema_version: "1.0.0"`).
- Top-level fields:
  - `topology`: scoped primitive blocks (`path`, `kind`, `module`, `capacity`, optional `layout: { x, y }`, `ports`), directed edges (`active`), and pool keys.
  - `module_tree`: immutable composite hierarchy enabling drill-down and breadcrumbs.
  - `dependencies` and `signal_contracts`: optional executable prerequisites and descriptions of cross-system channels.
  - `conformance`: optional [report](../schema/conformance-report.schema.json) with static, agent, and human findings. Block and module metadata carry domain and reality bindings.
  - `keyframes`: periodic full-state checkpoints (`blocks`, `pools`, `active_edges`, `entities`) supporting O(log K) binary-search timeline seeking.
  - `events`: compact chronological `VizEventDelta` records (`entity_created`, `entity_transfer`, `entity_exited`, `state_changed`, `edge_toggled`, `pool_changed`, `exception_raised`, `capacity_changed`).
  - `kpi_series`: full-run trend samples (`throughput_per_tick`, `total_wip`, `avg_effective_efficiency`, `avg_oee`, `avg_latency`, `block_utilization`) preserved even when detailed event recording is scoped.

## 2. Scoped Recording in Python

Use `enable_viz_recording(...)` before `run_until(...)`. Recording never schedules FEL polling events (`polling_events_count()` stays `0`).

```python
sim = compiled.create_simulation(seed=42)
sim.enable_viz_recording(
    keyframe_interval=100,   # ticks between keyframes
    start_tick=1000,         # optional inclusive start of detailed capture
    end_tick=5000,           # optional inclusive end of detailed capture
    module_prefix="line_a",  # optional composite subtree filter
)
sim.run_until(10_000)
bundle = sim.export_viz_bundle("out/line_a.desviz.json")
```

## 3. Exporting via `des-mcp`

Pass `viz_output_path` (and optional `keyframe_interval`, `start_tick`, `end_tick`, `module_prefix`) to the `des_run_simulation` MCP tool to write a `.desviz.json` file alongside returning KPIs.

## 4. Building & Deploying `viz-viewer/`

`viz-viewer/` builds to pure static assets (HTML/JS/CSS) deployable on any CDN, object bucket, GitHub Pages, or local static HTTP server:

```bash
npm install   # in viz-viewer/
npm run build # emits viz-viewer/dist/
```

Users can either:
1. Click **Open .desviz.json** to load a local replay file directly in the browser, or
2. Open `?bundle=https://example.com/path/to/run.desviz.json` to load a hosted bundle automatically.

### Viewer Capabilities

- Switch between **System** domain lanes, **Module** topology, **Part** atomic flows, and **Dependency** prerequisites. The Dependency view highlights upstream prerequisites and downstream dependents when a node is selected.
- Inspect conformance badges, evidence, and reality bindings on selected blocks or modules. Use `des workflow conformance --viz-out` to export a bundle with this evidence, or attach a saved report through `des workflow check --conformance`.
- Deterministic layered auto-layout honoring explicit `(x, y)` `LayoutHint`s when supplied.
- Double-click any composite node to drill down into its internal subgraph; use breadcrumbs to navigate back up.
- Live operational state color overlays (`idle`, `busy`, `blocked`, `starved`, `down`, `off_shift`, `disabled`) and bottleneck highlighting (`blocked_ratio >= 0.25`).
- Dynamic edge fading/dashing when disconnected and emerald transfer markers for entity flow.
- Timeline scrubber with play/pause, variable speed (`0.5×`–`10×`), jump-to-tick, and UTC calendar clock readout when `calendar_anchor` is set.
- Synchronized full-run KPI sparklines and click-to-inspect block/composite/pool stats at the exact scrubber tick.

## 5. Quick Static Architecture Diagram (Pre-Run Verification)

During authoring, engineers can verify block layout, port wiring, composite blueprints, and `des-validator` diagnostics immediately — without running a simulation or starting a web server — by exporting a single offline HTML file. Every generated diagram includes an interactive **Block View | Process View** toggle:

- **Block View** (`view="block"`, default): each block is shown once with all edges (including feedback/rework loops) routed between blocks.
- **Process View / Value Stream Map** (`view="process"`): unrolls re-entrant or reused blocks into distinct step nodes (`×2`, etc.) laid out strictly left-to-right (`STEP 1`, `STEP 2`, …) with zero backward arrows (bounded by `max_revisits`, default `2`).

Usage:
- **Python SDK**: `m.export_diagram("arch.html", view="process")` (works on both valid and in-progress `Model` instances, as well as `CompiledModel`).
- **CLI**: `des diagram model.ir.json -o arch.html --view process --max-revisits 2` or `des diagram my_sim.py:build_model -o arch.html` (pass `--no-validate` to skip diagnostics).

