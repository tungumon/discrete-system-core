# visualization-engine Specification

## Purpose

Defines the decoupled post-run visualization pipeline: exporting a portable, versioned `VizBundle` from headless simulation runs and rendering it in a separately deployable Level 2 interactive 2D replay and KPI viewer.

## Requirements

### Requirement: Portable versioned VizBundle export
The simulation library SHALL export a self-contained, schema-versioned `VizBundle` after a headless simulation run containing the `ModelIR` topology, `ModuleTree` hierarchy, optional `(x, y)` layout hints, periodic state keyframes, compact chronological event deltas, and KPI time-series, with zero UI dependencies in the simulation core.

#### Scenario: Exporting a VizBundle after a simulation run
- **WHEN** a simulation completes with visualization recording enabled and the caller exports a `VizBundle`
- **THEN** the library produces a schema-valid, versioned `VizBundle` file containing topology, keyframes, event deltas, and KPI snapshots without requiring any viewer process to be running

### Requirement: Keyframe-indexed timeline seeking and scoped recording
The `VizBundle` format SHALL store periodic full-state keyframes alongside event deltas to enable fast `O(1)` timeline seeking, and the recorder SHALL support scoping entity-level trace capture to a configured tick window or `CompositeBlock` subtree so large simulations remain bounded in size.

#### Scenario: Instant seeking to an arbitrary simulation tick
- **WHEN** a user jumps the timeline scrubber to tick `500000` in a replay containing keyframes every `10000` ticks
- **THEN** the viewer restores the nearest preceding keyframe at tick `500000` (or `490000`) and applies only the intervening deltas without replaying from tick `0`

#### Scenario: Scoped trace recording bounds bundle size
- **WHEN** a user configures visualization recording for `[t=10000, t=20000]` on module `AssemblyLine_A`
- **THEN** the exported `VizBundle` includes full entity-level deltas only for that window and module while preserving KPI time-series for the entire simulation

### Requirement: Separately deployable Level 2 interactive 2D viewer
The visualization viewer SHALL be packaged as an independently deployable static web application that loads any compatible `VizBundle` (from local file or URL) and renders an auto-laid-out 2D flow graph with `CompositeBlock` drill-down, animated entity transfers, dynamic edge connect/disconnect updates, live block state overlays (`idle`, `busy`, `blocked`, `starved`, `down`, `off_shift`, `disabled`), and a timeline scrubber (`play`, `pause`, variable speed, jump-to-tick).

#### Scenario: Auto-layout and composite drill-down without manual coordinates
- **WHEN** the standalone viewer loads a `VizBundle` whose `ModelIR` specifies no `(x, y)` coordinates
- **THEN** the viewer automatically lays out the top-level graph and allows clicking any `CompositeBlock` to drill into its internal subgraph while preserving synchronized timeline playback

#### Scenario: Visualizing breakdowns, shifts, and dynamic rewiring during playback
- **WHEN** playback crosses a breakdown event, a scheduled break, and a dynamic edge disconnect/connect event
- **THEN** the affected block updates its visual state color (`down` / `off_shift`), the disconnected edge fades or detaches, and subsequent entity tokens animate along the newly connected edge

### Requirement: Synchronized KPI and block inspection panel
The visualization viewer SHALL display synchronized precalculated KPI charts (utilization, effective efficiency, throughput, WIP, latency, OEE, blocking/starvation ratios) and allow clicking any primitive block, `CompositeBlock`, or `ResourcePool` to inspect its exact stats at the current scrubber tick.

#### Scenario: Clicking a block inspects exact stats at scrubber tick
- **WHEN** playback is paused at tick `14200` and the user clicks `Processor_3`
- **THEN** the inspection panel displays `Processor_3`'s state, occupancy, utilization, effective efficiency, blocking ratio, starvation ratio, and down ratio computed at tick `14200`
