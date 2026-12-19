# Primitives & Expression DSL Reference

`discrete-system-core` provides eight flow primitives and four workflow control primitives. Use `CompositeBlueprint` to compose them with compiled expressions, availability schedules, failure models, and atomic runtime commands.

## Flow Primitives

| Block | Purpose | Default Ports | Time Advancing |
| --- | --- | --- | --- |
| `Source` | Generates entities from an `interarrival` expression | `out` | Yes |
| `Queue` | Bounded or unbounded buffer with `QueueDiscipline` | `in`, `out` | No |
| `Processor` | Concurrency-bounded work with `schedule`, `failures`, `interrupt_policy` | `in`, `out`, optional `exception` | Yes |
| `Sink` | Terminal collector recording lead-time breakdowns | `in` | No |
| `Combiner` | Zero-time recipe merge (`container` kitting or `transform` assembly) | recipe keys, `out` | No |
| `Splitter` | Zero-time `unpack` (lossless) or `disassemble` (new outputs) | `in`, `out` (or output specs) | No |
| `Seize` | Zero-time acquisition from a `ResourcePool` | `in`, `out` | No |
| `Release` | Zero-time return to a `ResourcePool` | `in`, `out` | No |

## Workflow Control Primitives

| Block | Purpose | Ports |
| --- | --- | --- |
| `Action` | Applies compiled effects immediately or after an optional duration | `in`, `out` |
| `Decision` | Routes to the first branch whose Boolean condition holds, or to the default | `in`, named branch outputs, named default output |
| `Signal` | Forwards the entity and publishes a channel event with optional correlation key, payload, and delivery latency | `in`, `out` |
| `Await` | Waits for a matching event and optionally merges the delivered payload into the entity attributes | `in`, `out`, `exception` when a timeout is configured |

`Await` consumes one matching signal. It listens on the channel alone when no correlation key is configured. A matching keyed waiter takes precedence over a channel-only waiter. Delivery and timeout events advance waiting flows without polling.

## Expression DSL & Lifecycle Effects

Expressions compile to `des-ir::Expr` JSON AST nodes. Python `bool` coercion (`if expr:`) and callables are rejected at build time. Use `&`, `|`, `~` for boolean logic and `if_(cond, then_expr, else_expr)` for conditionals.

```python
from des_framework import (
    Duration,
    Effect,
    Model,
    Processor,
    Queue,
    QueueDiscipline,
    Sink,
    Source,
    clamp,
    entity,
    if_,
    local,
    pool,
    uniform,
)

dynamic_dur = if_(
    entity.attr("urgent") == True,
    Duration(10),
    clamp(uniform(15, 25).round(), 15, 25),
)
guard = (local.var("gate_open") == True) & (pool.available("ops") >= 0)

m = Model("dsl_reference")
m.variable("gate_open", "bool", True)
m.variable("completed", "int", 0)
m.pool("ops", capacity=2)
m.add(Source("src", entity_type="Job", interarrival=Duration(20), max_entities=4, attrs={"urgent": True, "prio": 1}))
m.add(Queue("q", capacity=10, discipline=QueueDiscipline.priority("prio"), in_guard=guard))
m.add(Processor("p", duration=dynamic_dur, on_complete=[Effect.inc_var("local", "completed", 1)]))
m.add(Sink("sink"))
m.connect("src", "out", "q", "in")
m.connect("q", "out", "p", "in")
m.connect("p", "out", "sink", "in")

sim = m.build().run(until=300, seed=1)
assert sim.sink_count("sink") == 4
assert sim.variable_value("root", "completed") == 4
```

## Schedules, Failures & Interrupt Policies

- `CalendarAnchor(start_utc, tick_unit)`: RFC 3339 UTC anchor (`"microsecond"`, `"millisecond"`, `"second"`, `"minute"`, `"hour"`).
- `Schedule(id, default_available=False)`: `.weekly_shift(...)`, `.weekly_break(...)`, `.blackout_date("YYYY-MM-DD")`, `.blackout_range(start_tick, end_tick)`, `.periodic_interval(active_ticks, off_ticks)`.
- `FailureModel`: `.calendar_time(...)`, `.busy_time(...)`, `.cycle_count(...)` with optional `maintenance_pool` and `maintenance_units`.
- `InterruptPolicy`: `FINISH_CURRENT`, `PAUSE_AND_RESUME`, `ABORT_AND_REQUEUE`, `ABORT_TO_EXCEPTION`.

## Composite Blueprints & Lexical Scoping

Composite blueprints encapsulate private variables, pools, and schedules. Accessing root globals or root pools requires explicit `.import_global(name)` or `.import_pool(name)`.

```python
from des_framework import CompositeBlueprint, Duration, Effect, Model, Processor, Queue, Sink, Source, global_

bp = CompositeBlueprint("Cell")
bp.import_global("enabled")
bp.variable("count", "int", 0)
bp.add(Queue("q", in_guard=global_.var("enabled")))
bp.add(Processor("p", duration=Duration(10), on_complete=[Effect.inc_var("local", "count", 1)]))
bp.connect("q", "out", "p", "in")
bp.expose_input("in", "q", "in")
bp.expose_output("out", "p", "out")

m = Model("scoped_demo")
m.variable("enabled", "bool", True)
m.add(Source("src", entity_type="P", interarrival=Duration(20), max_entities=3))
m.add(bp.instantiate("cell_a"))
m.add(bp.instantiate("cell_b"))
m.add(Sink("sink"))
m.connect("src", "out", "cell_a", "in")
m.connect("cell_a", "out", "cell_b", "in")
m.connect("cell_b", "out", "sink", "in")

sim = m.build().run(until=300, seed=0)
assert sim.variable_value("cell_a", "count") == 3
assert sim.variable_value("cell_b", "count") == 3
```

## Dynamic Runtime Commands

All runtime topology/configuration edits are validated incrementally and applied atomically between events via `RuntimeCommand`:

- `RuntimeCommand.connect(from_block, from_port, to_block, to_port)`
- `RuntimeCommand.disconnect(from_block, from_port, to_block, to_port, transition_policy="drain")`
- `RuntimeCommand.set_enabled(block, enabled, transition_policy="drain")`
- `RuntimeCommand.set_capacity(target, capacity, is_pool=False, transition_policy="drain")`
- `RuntimeCommand.swap_schedule(target, schedule, is_pool=False)`
- `RuntimeCommand.swap_routing(block, port, routing)`
- `RuntimeCommand.swap_discipline(block, discipline)`

## Canonical Manufacturing Library (`des-manufacturing`) & Pulsed `TaktLine`

All ready-made manufacturing blueprints live in the Rust `crates/des-manufacturing` crate and are wrapped in Python by `des_manufacturing`:

- `Workstation`, `Buffer`, `AssemblyStation`, `QualityGate`, `ShiftWorkforce`
- `ParallelStation` (Pattern A: shared queue + `RoutingPolicy` -> `N` parallel workstation lanes -> unified output)
- `TaktLine` + `EndOfLineReworkBay` + `TaskGraph` (zero-polling pulsed assembly lines supporting `stop_and_fix`, `push_through` with `end_of_line_only` / `downstream_if_eligible` carryover, PERT `hard_precedence`, and `blocks_access` geometric/process constraints)

