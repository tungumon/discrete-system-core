# reactive-control Specification

## Purpose

Defines zero-polling reactive flow control, the compiled Expression AST, lexically scoped variables with explicit global imports, shared resource pools, and dynamic runtime rewiring, resizing, and policy swapping.

## Requirements

### Requirement: Zero-polling reactive dependency tracking
Every port guard and routing condition SHALL be compiled from a typed Expression AST whose referenced variables, resource pools, and port states are statically extracted into a reactive subscription table so blocked ports wake strictly upon relevant state changes.

#### Scenario: Variable change wakes only subscribed ports
- **WHEN** port `P1` has guard `local.wip < 10` and another block executes an effect decrementing `local.wip` from 10 to 9
- **THEN** the reactive engine emits a targeted `VarChanged` signal waking `P1` to re-evaluate its guard without scanning unrelated ports

### Requirement: Scoped VariableStore with explicit global imports
Every `CompositeBlock` SHALL encapsulate its own local `VariableStore` and `ResourcePool` namespace by default, while global state SHALL be permitted only when explicitly declared in a module's import interface.

#### Scenario: Local state isolation across module instances
- **WHEN** two instances of composite module `Cell` each define local variable `wip`
- **THEN** mutating `wip` in `Cell_A` does not affect `wip` in `Cell_B`

#### Scenario: Explicit global state import
- **WHEN** a module declares an explicit import of global variable `emergency_stop`
- **THEN** its child blocks can read or subscribe to `emergency_stop`, whereas a module without that declaration is rejected by validation

### Requirement: Shared ResourcePool with priority waitlist
The framework SHALL provide a capacity-bounded `ResourcePool` primitive that tracks available and in-use units and wakes waiting `Seize` blocks in deterministic priority/FIFO order when units are released or capacity increases.

#### Scenario: Priority resource allocation on release
- **WHEN** two `Seize` blocks wait on an exhausted `ResourcePool` with priorities 1 (high) and 5 (low) and one unit is released
- **THEN** the pool allocates the unit immediately to the priority-1 `Seize` block

### Requirement: Dynamic runtime rewiring and parameter mutation
The framework SHALL support runtime mutations on a fixed set of blocks—including connecting and disconnecting edges, enabling and disabling blocks, resizing `Queue`/`Processor`/`ResourcePool` capacities, and swapping schedules or routing/discipline policies—without requiring runtime block spawning.

#### Scenario: Dynamic edge rewiring redirects flow immediately
- **WHEN** an effect disconnects edge `A -> B` and connects `A -> C` during simulation
- **THEN** the kernel validates the new edge, updates the reactive subscription table, and routes subsequent entities from `A` to `C`

#### Scenario: Capacity reduction applies explicit transition policy
- **WHEN** a `ResourcePool` capacity is reduced from 5 to 2 while 4 units are in use under the `Drain` transition policy
- **THEN** all 4 active holders finish naturally while no new `Seize` requests are granted until in-use units drop below 2
