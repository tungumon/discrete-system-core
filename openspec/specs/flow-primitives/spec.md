# flow-primitives Specification

## Purpose

Defines the 8 single-responsibility, composition-only flow blocks, their typed port handshake protocol for backpressure, and fractal `CompositeBlock` packaging for domain libraries.

## Requirements

### Requirement: Core four flow primitives
The framework SHALL provide `Source`, `Queue`, `Processor`, and `Sink` as encapsulated primitive blocks with single responsibilities: entity generation, bounded/unbounded storage with pluggable ordering discipline, dynamic-duration processing with configurable concurrency, and entity exit accounting.

#### Scenario: Basic Source -> Queue -> Processor -> Sink flow
- **WHEN** a `Source` emits an entity into a `Queue` connected to a `Processor` with duration 50 ticks and a `Sink`
- **THEN** the entity enters the `Queue`, immediately transfers to the idle `Processor`, exits after 50 ticks, and is recorded by the `Sink`

#### Scenario: Dynamic duration calculation
- **WHEN** an entity with attribute `complexity = 3` enters a `Processor` whose duration expression is `10 * entity.complexity`
- **THEN** the `Processor` schedules completion exactly 30 ticks after entry

### Requirement: Structural assembly and splitting primitives
The framework SHALL provide zero-time `Combiner` and `Splitter` blocks to model kitting, batching, assembly, unbatching, and disassembly independently of processing time.

#### Scenario: Container kitting and lossless unpacking
- **WHEN** a `Combiner` in container mode receives 1 pallet and 4 boxes and later passes the combined entity to a `Splitter` in unpack mode
- **THEN** the `Combiner` emits a single container entity and the `Splitter` restores the original child entities with all attributes preserved

#### Scenario: Recipe-based assembly transformation
- **WHEN** a `Combiner` in transform mode requires 1 frame on input port 0 and 4 wheels on input port 1
- **THEN** it waits reactively until all required inputs are available, atomically pulls them, and emits 1 assembled entity

### Requirement: Resource acquisition and release flow blocks
The framework SHALL provide zero-time `Seize` and `Release` blocks bound to a `ResourcePool` so entities can hold shared resources across single or multiple downstream blocks.

#### Scenario: Multi-step resource ownership
- **WHEN** an entity passes through `Seize(operator, 1) -> Processor(load) -> Processor(inspect) -> Release(operator, 1)`
- **THEN** the seized resource unit remains reserved across both processors and is returned to the pool only upon passing through `Release`

### Requirement: Port handshake and automatic backpressure
Every block transfer SHALL use an explicit `OutputPort` -> `InputPort` offer/accept handshake that automatically transitions upstream blocks into a `blocked` state when downstream capacity or guards reject an entity, and reactively resumes transfer when downstream becomes ready.

#### Scenario: Backpressure without polling
- **WHEN** a `Processor` finishes an entity while the downstream `Queue` is at full capacity
- **THEN** the `Processor` enters the `blocked` state without scheduling polling events and automatically transfers the entity the instant a slot frees in the `Queue`

### Requirement: Composition-only CompositeBlock hierarchy
Domain library blocks SHALL be constructed exclusively by composing primitive blocks and other `CompositeBlock`s behind explicit external `InputPort` and `OutputPort` boundaries, exposing the identical connection contract as primitive blocks.

#### Scenario: Fractal nesting of domain modules
- **WHEN** a `Workstation` composite is nested inside a `ProductionLine` composite and wired via external ports
- **THEN** external blocks connect to `ProductionLine` identically to primitive blocks while the compiled runtime executes the flattened primitive graph
