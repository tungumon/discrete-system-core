# observability-kpis Specification

## Purpose

Defines encapsulated per-block statistics collection with exact-at-any-tick reads, warm-up resets, and a read-only Observability Module that precalculates standard simulation KPIs and emits structured event traces.

## Requirements

### Requirement: Encapsulated per-block statistics with virtual flush on read
Every block and `ResourcePool` SHALL maintain encapsulated state-time ticks (`idle`, `busy`, `blocked`, `starved`, `down`, `off_shift`, `disabled`), flow counters (`entries`, `exits`, `aborted`, `exceptions`), occupancy accumulators, and sojourn-time latency metrics updated strictly on state transitions, and SHALL compute exact values at any arbitrary query tick without mutating simulation state.

#### Scenario: Exact inspection mid-processing without polling
- **WHEN** a `Processor` enters `busy` at tick 100 for a 200-tick job and the Observability Module queries its stats at tick 150
- **THEN** the returned snapshot reports 50 ticks of `busy` time while leaving the block's internal state and scheduled completion at tick 300 untouched

### Requirement: Precalculated standard KPIs and composite rollups
The Observability Module SHALL precalculate standard KPIs for any primitive block, `ResourcePool`, or `CompositeBlock`, including utilization, effective efficiency (excluding off-shift/breaks/vacations), availability, blocking ratio, starvation ratio, throughput, yield rate, OEE, average/max WIP, and latency/lead-time statistics.

#### Scenario: Effective efficiency excludes scheduled off-shift time
- **WHEN** a `Processor` runs over a 24-hour simulation with an 8-hour scheduled shift and is busy for 6 of those 8 hours
- **THEN** the Observability Module reports `utilization = 0.25` (6/24) and `effective_efficiency = 0.75` (6/8)

#### Scenario: End-to-end entity lead time breakdown
- **WHEN** an entity created at tick 0 exits a `Sink` at tick 120 after spending 40 ticks waiting in queues, 70 ticks in processors, and 10 ticks blocked
- **THEN** the Observability Module records total lead time `120` broken down into value-add `70`, wait `40`, and blocked `10`

### Requirement: Warm-up period statistics reset
The Observability Module SHALL support resetting all block and pool statistics at a configured warm-up tick without disturbing in-flight entities, schedules, or simulation state.

#### Scenario: Resetting stats after warm-up
- **WHEN** a warm-up reset occurs at tick 1000 while a `Processor` is busy with an entity
- **THEN** post-reset KPIs measure elapsed time and state-time strictly from tick 1000 onward while the in-flight entity continues uninterrupted

### Requirement: Structured event trace and periodic snapshots
The Observability Module SHALL optionally emit a filterable, structured event trace (state transitions, transfers, breakdowns, exceptions, dynamic mutations) and event-driven periodic KPI snapshots for agent diagnosis and time-series analysis.

#### Scenario: Agent diagnoses bottleneck from KPI and trace output
- **WHEN** a simulation completes with tracing enabled for a subsystem
- **THEN** the Observability Module returns structured JSON/Python records showing per-block `blocked_ratio`, `starved_ratio`, `down_ratio`, and the chronological sequence of blocking/breakdown events
