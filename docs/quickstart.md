# Quickstart

Build a validated, deterministic discrete-event simulation in Python in under 20 lines. All models compile to a language-agnostic `ModelIR` JSON document and execute inside the zero-polling Rust kernel (`des-core`).

## 1. Your First Simulation

```python
from des_framework import Duration, Model, Processor, Queue, Sink, Source

m = Model("single_machine")
m.add(Source("src", entity_type="Part", interarrival=Duration(30), max_entities=5))
m.add(Queue("q", capacity=10))
m.add(Processor("proc", duration=Duration(20)))
m.add(Sink("sink"))
m.connect("src", "out", "q", "in")
m.connect("q", "out", "proc", "in")
m.connect("proc", "out", "sink", "in")

sim = m.build().run(until=500, seed=42)
assert sim.sink_count("sink") == 5
assert sim.polling_events_count() == 0
kpis = sim.block_kpis("proc")
assert kpis["exits"] == 5
```

## 2. Export & Reload Portable `ModelIR` JSON

```python
from des_framework import CompiledModel, Duration, Model, Processor, Queue, Sink, Source

m = Model("portable_line")
m.add(Source("src", entity_type="Order", interarrival=Duration(25), max_entities=4))
m.add(Queue("q"))
m.add(Processor("proc", duration=Duration(15)))
m.add(Sink("sink"))
m.connect("src", "out", "q", "in")
m.connect("q", "out", "proc", "in")
m.connect("proc", "out", "sink", "in")

ir_json = m.build().to_ir_json()
reloaded = CompiledModel.from_ir_json(ir_json)
sim = reloaded.run(until=300, seed=7)
assert sim.sink_count("sink") == 4
```

Minimal standalone `ModelIR` JSON validated against `docs/schema/model-ir.schema.json`:

```json
{
  "schema_version": "1.0.0",
  "name": "minimal_json",
  "blocks": [
    {
      "id": "src",
      "kind": {
        "kind": "source",
        "entity_type": "Part",
        "interarrival": {"op": "lit", "value": {"type": "duration", "value": 20}},
        "max_entities": 3
      },
      "ports": [{"name": "out", "direction": "output", "entity_type": "Part"}]
    },
    {
      "id": "sink",
      "kind": {"kind": "sink"},
      "ports": [{"name": "in", "direction": "input", "entity_type": "Part"}]
    }
  ],
  "edges": [
    {"from_block": "src", "from_port": "out", "to_block": "sink", "to_port": "in"}
  ]
}
```

## 3. Core Rules

1. **Composition only**: Never subclass `Source`, `Queue`, `Processor`, `Sink`, `Combiner`, `Splitter`, `Seize`, `Release`, `Model`, `CompiledModel`, or `Expr`. Build reusable domain blocks with `CompositeBlueprint`.
2. **Zero Python callbacks**: Never pass lambdas or functions to ports, guards, durations, or interarrivals. Use the compiled Expression DSL (`Duration`, `local`, `global_`, `entity`, `pool`, `block`, `port`, `uniform`, `normal`, `exponential`, `triangular`, `bernoulli`, `if_`).
3. **Slash-delimited paths**: Flattened composite child blocks are addressed with `/` (for example, `ws1/proc`, `ws1/q`).
4. **Read-only inspection**: Read KPIs through `sim.block_kpis(path)`, `sim.module_kpis(path)`, `sim.pool_kpis(key)`, and `sim.all_kpis()`.
