# python-authoring-and-docs Specification

## Purpose

Defines the opinionated, composition-only Python authoring SDK over PyO3 that compiles 100% of logic to `ModelIR` and Expression ASTs, enforces clean library conventions, and provides agent-first documentation and recipes for rapid simulation building.

## Requirements

### Requirement: Opinionated composition-only Python SDK
The Python SDK SHALL expose sealed, composition-only builders for defining primitive blocks, `CompositeBlock` blueprints, ports, scoped variables, resource pools, schedules, and failure models, and SHALL forbid subclassing core block types or mutating compiled models.

#### Scenario: Rejects subclassing of core block builders
- **WHEN** application or library code attempts to subclass a core block class (such as `Processor` or `Queue`) in Python
- **THEN** Python raises a `TypeError` directing the author to compose a `CompositeBlock` blueprint instead

#### Scenario: Compiled model is immutable and repeatable
- **WHEN** a Python model definition calls `.build()` and runs twice with seed `42`
- **THEN** the Rust validator runs once at `.build()`, the compiled `ModelIR` cannot be mutated in place, and both runs return identical KPIs

### Requirement: 100% compiled Expression AST from Python DSL
All guards, routing rules, dynamic durations, and variable effects authored in Python SHALL be constructed via a typed Expression DSL that compiles completely to the Rust Expression AST with zero Python runtime callbacks in the simulation loop.

#### Scenario: Python expression compiles to Rust AST
- **WHEN** an author writes `guard = (local.var("wip") < 10) & (entity.attr("priority") == 1)` in Python
- **THEN** the SDK serializes it into a typed Expression AST inside `ModelIR` that executes natively inside Rust without acquiring the Python GIL

#### Scenario: Arbitrary Python callables are rejected
- **WHEN** an author passes a raw Python `lambda` or function as a guard or duration model
- **THEN** the SDK rejects it immediately at model-definition time with a clear error pointing to the Expression DSL documentation

### Requirement: Hybrid ModelIR interchange for AI agents
The Python SDK and Rust bindings SHALL support bidirectional `ModelIR` JSON serialization and JSON Schema export so agents can either write Python builder code or emit/modify declarative `ModelIR` documents directly.

#### Scenario: Round-trip ModelIR JSON execution
- **WHEN** a model built with the Python SDK is exported to `ModelIR` JSON and loaded back into the Rust engine
- **THEN** both representations pass identical validation and produce bit-for-bit identical simulation results

### Requirement: Agent-first documentation and rapid-authoring recipes
The repository SHALL ship concise, machine- and agent-friendly documentation including a quick-start reference, complete primitive & Expression DSL cheat sheet, exported `ModelIR` JSON Schema, manufacturing/logistics cookbook patterns, and a diagnostic error code index so an agent can assemble a valid simulation rapidly on the first attempt.

#### Scenario: Agent builds a multi-stage manufacturing model from docs alone
- **WHEN** an AI agent reads the framework reference docs and cookbook recipes
- **THEN** it has complete, unambiguous specifications for every primitive, port, expression operator, schedule/breakdown config, KPI field, and composite pattern without reading Rust internals
