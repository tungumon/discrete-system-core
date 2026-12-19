# Spec Delta: Queue Timeout and Scatter-Gather

## Purpose

Defines zero-polling FEL-scheduled request timeout eviction on `Queue` blocks (HTTP 504 / deadline abandonment) and attribute-preserving `Splitter::Disassemble` / `Combiner::Transform` scatter-gather RPC in `des-ir`, `des-validator`, and `des-core`.

## ADDED Requirements

### Requirement: Zero-Polling Queue Request Timeout Eviction
`BlockKind::Queue` SHALL support an optional `timeout: Option<Expr>` field (defaulting to `None` for backwards compatibility). When `timeout` is set, the engine SHALL schedule a single FEL `QueueTimeout` event at `entry_tick + timeout_ticks` for each enqueued entity, lazily cancel it when the entity is dequeued normally (`polling_events_count() == 0`), and evict the entity to the queue's exception output port if it is still waiting when the timeout fires.

#### Scenario: Request times out while waiting in a saturated queue
- **WHEN** a `Queue` with `timeout = Duration(50)` feeds a `Processor` with `duration = Duration(100)` and two entities arrive at tick `0`
- **THEN** the first entity starts processing immediately and completes at tick `100`, while the second entity is evicted from the queue at tick `50` via the queue's exception output port, `polling_events_count()` remains `0`, and `exceptions` increments by `1`.

#### Scenario: Request dequeued before timeout is not evicted
- **WHEN** a `Queue` with `timeout = Duration(50)` holds an entity that is dequeued by downstream at tick `20`
- **THEN** the pending `QueueTimeout` event is lazily cancelled, the entity completes normally through `out`, and `exceptions` remains `0`.

#### Scenario: Validator rejects Queue timeout without exception output port or invalid duration expression
- **WHEN** a `Queue` specifies `timeout: Some(expr)` without declaring an `is_exception` output port, or `expr` does not evaluate to a non-negative duration
- **THEN** `des-validator` rejects the model with structured `UnknownPort` or `ExpressionTypeError` / `NegativeDuration` diagnostics.

### Requirement: Attribute-Preserving Scatter-Gather in Splitter and Combiner
`SplitterMode::Disassemble` SHALL support `#[serde(default)] preserve_attrs: bool` to clone all parent entity attributes onto every emitted child entity, and `CombinerMode::Transform` SHALL support `#[serde(default)] merge_attrs: bool` to merge all consumed input entity attributes in deterministic port order (`BTreeMap`) onto the combined output entity.

#### Scenario: Scatter-gather fan-out and join preserves request metadata
- **WHEN** an entity with `request_id = 42` and `tenant = "acme"` enters a `Splitter` (`Disassemble { preserve_attrs: true }`) fanning out to two parallel branches and rejoining at a `Combiner` (`Transform { merge_attrs: true }`) where Branch A sets `auth_ok = true` and Branch B sets `price = 19`
- **THEN** both branch entities receive `request_id = 42` and `tenant = "acme"`, and the joined output entity carries `request_id = 42`, `tenant = "acme"`, `auth_ok = true`, and `price = 19`.
