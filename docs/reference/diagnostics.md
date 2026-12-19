# Validation Diagnostics Reference

Every error and warning returned by `des-validator` (and surfaced via Python `ValidationError` and `des-mcp`'s `des_validate_model`) includes:

- `code` / `code_str` — stable identifier (below)
- `severity` — `Error` (blocks compilation or dynamic mutation) or `Warning`
- `path` — hierarchical module/block/port/expression location
- `message` — concrete description of the defect
- `hint` — actionable fix so agents can self-correct on the first retry

Validation collects **all** diagnostics together rather than stopping at the first error.

## Stage 1 — Structural Rules

| Code | Variant | Severity | Summary | Remediation |
| :--- | :--- | :--- | :--- | :--- |
| `DES-E101` | `DuplicateId` | Error | Duplicate identifier within the same scope. | Rename one of the conflicting identifiers so every ID in scope is unique. |
| `DES-E102` | `UnknownBlock` | Error | Edge or mapping references a missing block ID. | Check the block ID spelling or add the missing block before wiring edges. |
| `DES-E103` | `UnknownPort` | Error | Edge or mapping references a missing port name. | Check the block's declared ports and match the exact port name. |
| `DES-E104` | `InvalidPortDirection` | Error | Edge must connect an output port to an input port. | Ensure `from_port` is an `output` port and `to_port` is an `input` port. |
| `DES-E105` | `DanglingRequiredPort` | Error | A required port has no connected edge. | Connect an edge to the required port or mark it `required: false`. |
| `DES-E106` | `UnknownBlueprint` | Error | Composite block references an undefined blueprint. | Register the blueprint in `model.blueprints` before instantiating it. |
| `DES-E107` | `RecursiveBlueprint` | Error | Composite blueprint expands recursively into itself. | Break the blueprint cycle so composite expansion forms a DAG. |
| `DES-E108` | `InvalidPortMapping` | Error | Blueprint port mapping is invalid or direction-mismatched. | Map each external port to an existing internal port with matching direction. |
| `DES-W109` | `UnreachableBlock` | Warning | Block cannot be reached from any Source. | Wire an upstream path from a `Source` or remove the unused block. |
| `DES-W110` | `DeadEndPath` | Warning | Non-sink block has no reachable path to any Sink. | Connect the block's output path to a downstream `Sink`. |

## Stage 2 — Semantic Rules

| Code | Variant | Severity | Summary | Remediation |
| :--- | :--- | :--- | :--- | :--- |
| `DES-E201` | `ExpressionTypeError` | Error | Expression AST contains a type mismatch. | Fix operand types (use `bool` in guards and numeric/duration in math). |
| `DES-E202` | `EntitySchemaMismatch` | Error | Connected ports declare incompatible entity types. | Align `entity_type` declarations on both connected ports or insert a transform `Combiner`/`Splitter`. |
| `DES-E203` | `UndeclaredLocalVariable` | Error | Expression or effect references an undeclared local variable. | Declare the variable in the owning module's `variables` list before referencing it. |
| `DES-E204` | `UndeclaredGlobalImport` | Error | Composite accesses a global variable without importing it. | Add the variable name to the composite blueprint's `global_imports` list. |
| `DES-E205` | `UnknownResourcePool` | Error | Reference to an undeclared or unimported resource pool. | Declare the pool in scope or add it to the blueprint's `pool_imports` list. |
| `DES-E206` | `UnknownSchedule` | Error | Reference to an undeclared availability schedule. | Declare the schedule in scope or at the model root before binding it. |
| `DES-E207` | `InvalidQuantity` | Error | Quantity, capacity, or recipe count must be positive/valid. | Use positive integers for capacities, batch sizes, seize/release units, and recipe counts. |
| `DES-E208` | `NegativeDuration` | Error | Constant duration expression evaluates below zero. | Ensure duration literals and constants are non-negative integer ticks. |
| `DES-E209` | `InvalidCalendarTimestamp` | Error | Calendar anchor or blackout date is invalid. | Use RFC 3339 UTC timestamps (e.g. `2026-01-05T08:00:00Z`) and `YYYY-MM-DD` blackout dates. |
| `DES-W210` | `UnbalancedSeizeRelease` | Warning | Seize block has no reachable Release for the same pool. | Add a reachable `Release` block for the same pool on every normal exit path. |
| `DES-E211` | `TaskGraphCycle` | Error | PERT task graph precedence edges contain a cycle. | Break the precedence cycle so `TaskGraphSpec.precedences` forms a DAG. |

## Stage 3 — Liveness & Dynamic Mutation Rules

| Code | Variant | Severity | Summary | Remediation |
| :--- | :--- | :--- | :--- | :--- |
| `DES-E301` | `StaticDeadlock` | Error | Seize requests more units than the pool capacity. | Increase the `ResourcePool` capacity or reduce `Seize.units`. |
| `DES-E302` | `ZeroTimeCycle` | Error | Feedback cycle contains no time-advancing block. | Insert a `Processor` (or positive delay) inside the feedback cycle. |
| `DES-E303` | `UnsafeDynamicMutation` | Error | Runtime command violates topology or liveness invariants. | Modify the command so port types match and no zero-time cycle is created. |

### Executable dependencies

| Code | Severity | Meaning |
| --- | --- | --- |
| `DEPENDENCY_CYCLE` | Error | Step completion prerequisites form a cycle. |
| `UNKNOWN_SIGNAL_CHANNEL` | Error | A prerequisite names a signal channel without a producer. |
