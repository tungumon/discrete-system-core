# model-validation Specification

## Purpose

Defines the 3-stage pre-run static logical validator and incremental runtime validator that guarantee structural, semantic, and liveness correctness with actionable, agent-friendly error diagnostics.

## Requirements

### Requirement: Structural topology validation
The validator SHALL verify before tick 0 that all required ports are connected, edge directions match (`OutputPort` to `InputPort`), composite boundary port mappings are valid, and unreachable or dead-end blocks are reported.

#### Scenario: Rejects dangling required input port
- **WHEN** a `Combiner` with two required input ports is compiled with only one connected edge
- **THEN** validation fails before execution with a structured diagnostic identifying the block ID, missing port name, and suggested fix

### Requirement: Type, scope, and resource-leak semantic validation
The validator SHALL type-check all Expression ASTs, entity port schemas, variable scopes (rejecting undeclared global references), schedule/pool bindings, and static `Seize`/`Release` balance across reachable paths.

#### Scenario: Rejects undeclared global variable access
- **WHEN** a guard inside composite module `Cell_A` references global variable `factory_mode` without declaring it in `Cell_A`'s imports
- **THEN** validation fails with a scope error naming the variable, block, and missing module import declaration

#### Scenario: Flags unreachable Release for Seize
- **WHEN** a `Seize(operator)` block has no reachable `Release(operator)` along any path to a `Sink`
- **THEN** validation emits a resource-leak diagnostic identifying the unbalanced `Seize` block and pool

### Requirement: Liveness and zero-time cycle validation
The validator SHALL detect static deadlocks (such as a `Seize` requesting more units than a pool's capacity) and zero-time feedback cycles (cycles containing no time-advancing `Processor` or positive delay) before execution and during dynamic rewiring.

#### Scenario: Rejects zero-time infinite loop
- **WHEN** a `Queue` connects through a `Splitter` back into itself with no `Processor` in the cycle
- **THEN** validation fails with a zero-time cycle error listing the exact cycle path

#### Scenario: Incremental validation rejects unsafe dynamic edge
- **WHEN** a runtime `Connect` command would introduce a port type mismatch or a zero-time cycle
- **THEN** the kernel rejects the mutation cleanly with a structured runtime diagnostic and preserves the prior valid topology

### Requirement: Agent-actionable structured diagnostics
Every validation error and warning SHALL be returned as a structured record containing an error code, severity, exact block/port/expression path, human-readable message, and concrete remediation hint so agents can self-correct on the first retry.

#### Scenario: Structured diagnostic output for Python and JSON callers
- **WHEN** validation detects two errors in a submitted `ModelIR`
- **THEN** the validator returns all errors together as structured diagnostic objects with stable codes and fix hints rather than failing on the first error with an unstructured string
