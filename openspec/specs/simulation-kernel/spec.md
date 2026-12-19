# simulation-kernel Specification

## Purpose

Defines the domain-agnostic discrete-event simulation kernel responsible for exact integer time progression, deterministic random streams, event ordering, and atomic runtime state mutations.

## Requirements

### Requirement: Integer-tick simulation clock with optional calendar anchor
The simulation kernel SHALL advance time using a monotonically non-decreasing unsigned integer tick clock and SHALL support an optional calendar anchor to map wall-clock timestamps and calendar rules into exact integer ticks without floating-point drift.

#### Scenario: Exact tick advancement without drift
- **WHEN** events are scheduled at integer ticks 100, 250, and 1000
- **THEN** the simulation clock jumps directly to 100, then 250, then 1000 without stepping through intermediate ticks

#### Scenario: Calendar anchor resolves wall-clock time
- **WHEN** a model defines a calendar anchor starting at `2026-01-05T08:00:00Z` with millisecond tick resolution and schedules a shift start at `09:00:00Z`
- **THEN** the kernel resolves the shift transition to exact tick `3600000`

### Requirement: Deterministic event ordering and per-block RNG streams
The simulation kernel SHALL execute events in deterministic total order by `(timestamp, priority, sequence_id)` and SHALL provide isolated, deterministically seeded random number streams per block so identical seeds produce bit-for-bit identical runs.

#### Scenario: Deterministic tie-breaking at identical timestamps
- **WHEN** two events are scheduled at the same tick with equal priority
- **THEN** the kernel executes them strictly in FIFO creation order (`sequence_id`) across repeated runs

#### Scenario: Isolated per-block RNG streams
- **WHEN** a simulation is executed twice with the same master seed
- **THEN** every block receives the exact same sequence of random samples and produces identical event traces and KPIs

### Requirement: Atomic simulation mutation queue
The simulation kernel SHALL process all runtime topology, capacity, schedule, and policy mutations through an atomic command queue between event ticks and SHALL never allow direct mutation of internal simulation state during expression evaluation.

#### Scenario: Mutation takes effect atomically between events
- **WHEN** an effect enqueues a capacity resize or edge disconnect command during an event at tick `t`
- **THEN** the kernel validates and applies the command atomically before dispatching subsequent events and emits targeted reactive signals

### Requirement: Strict kernel encapsulation
The simulation kernel SHALL own all block, port, variable, and resource state internally and expose only opaque typed identifiers and read-only snapshots across crate and FFI boundaries.

#### Scenario: External callers cannot mutate kernel state directly
- **WHEN** a host language or observer inspects a running or completed simulation
- **THEN** it interacts strictly through opaque IDs, validated commands, and immutable read-only snapshots
