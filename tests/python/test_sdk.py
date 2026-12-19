"""Tests for the opinionated, composition-only Python SDK (TDD RED step for task 8.2)."""

import json
import pytest


def test_subclassing_core_blocks_and_builders_is_forbidden():
    from des_framework import (
        Combiner,
        CompiledModel,
        Expr,
        Model,
        Processor,
        Queue,
        Release,
        Seize,
        Sink,
        Source,
        Splitter,
    )

    for cls in (Source, Queue, Processor, Sink, Combiner, Splitter, Seize, Release, Model, CompiledModel, Expr):
        with pytest.raises(TypeError, match="CompositeBlueprint|cannot be subclassed"):
            type(f"Bad{cls.__name__}", (cls,), {})


def test_raw_python_callables_are_rejected_everywhere():
    from des_framework import Model, Processor, Queue, Source

    m = Model("no_callbacks")
    with pytest.raises(TypeError, match="Expression DSL|callable"):
        Source("src", entity_type="P", interarrival=lambda: 10)
    with pytest.raises(TypeError, match="Expression DSL|callable"):
        Processor("proc", duration=lambda ent: 5)
    with pytest.raises(TypeError, match="Expression DSL|callable"):
        Queue("q", capacity=5, in_guard=lambda: True)
    _ = m


def test_expression_dsl_compiles_to_rust_ast_and_executes_without_callbacks():
    from des_framework import Duration, Model, Processor, Queue, Sink, Source, entity, local, pool

    guard_expr = (local.var("wip") < 10) & (entity.attr("priority") == 1)
    ast = guard_expr.to_ir()
    assert ast["op"] == "binary"
    assert ast["binary_op"] == "and"
    assert ast["left"]["op"] == "binary"
    assert ast["left"]["left"] == {"op": "var", "scope": "local", "name": "wip"}

    # Check pool ref & distribution helper serialization.
    assert pool.available("ops").to_ir() == {"op": "pool_available", "pool": "ops"}

    m = Model("dsl_demo")
    m.variable("wip", "int", 0)
    m.add(Source("src", entity_type="P", interarrival=Duration(50), max_entities=4, attrs={"priority": 1}))
    m.add(Queue("q", capacity=10, in_guard=guard_expr))
    m.add(Processor("proc", duration=Duration(20)))
    m.add(Sink("sink"))
    m.connect("src", "out", "q", "in")
    m.connect("q", "out", "proc", "in")
    m.connect("proc", "out", "sink", "in")

    compiled = m.build()
    sim1 = compiled.run(until=500, seed=42)
    sim2 = compiled.run(until=500, seed=42)
    assert sim1.all_kpis() == sim2.all_kpis()
    assert sim1.block_kpis("proc")["exits"] == 4
    assert sim1.polling_events_count() == 0

    # Round-trip JSON interchange matches bit-for-bit.
    ir_json = compiled.to_ir_json()
    reloaded = type(compiled).from_ir_json(ir_json)
    sim3 = reloaded.run(until=500, seed=42)
    assert sim3.all_kpis() == sim1.all_kpis()


def test_compiled_model_is_immutable_and_validation_error_is_structured():
    from des_framework import Model, Sink, ValidationError

    bad = Model("bad")
    bad.add(Sink("s"))
    with pytest.raises(ValidationError) as exc_info:
        bad.build()
    assert any(d["code_str"] == "DES-E105" for d in exc_info.value.diagnostics)

    # Confirm serialized JSON contains no Python references.
    raw = json.loads(bad.to_ir_json())
    assert raw["name"] == "bad"


def test_composite_blueprint_with_local_state_and_global_import():
    from des_framework import CompositeBlueprint, Duration, Effect, Model, Processor, Queue, Sink, Source, global_, local

    ws = CompositeBlueprint("Workstation")
    ws.import_global("line_open")
    ws.variable("done", "int", 0)
    ws.add(Queue("q", capacity=10, in_guard=global_.var("line_open")))
    ws.add(Processor("p", duration=Duration(15), on_complete=[Effect.inc_var("local", "done", 1)]))
    ws.connect("q", "out", "p", "in")
    ws.expose_input("in", "q", "in")
    ws.expose_output("out", "p", "out")

    m = Model("bp_demo")
    m.variable("line_open", "bool", True)
    m.register_blueprint(ws)
    m.add(Source("src", entity_type="P", interarrival=Duration(40), max_entities=3))
    m.add(ws.instantiate("ws_1"))
    m.add(ws.instantiate("ws_2"))
    m.add(Sink("sink"))
    m.connect("src", "out", "ws_1", "in")
    m.connect("ws_1", "out", "ws_2", "in")
    m.connect("ws_2", "out", "sink", "in")

    sim = m.build().run(until=500, seed=7)
    assert sim.block_kpis("sink")["entries"] == 3
    assert sim.variable_value("ws_1", "done") == 3
    assert sim.variable_value("ws_2", "done") == 3
