"""Comprehensive unit tests for Python SDK, manufacturing, and CLI edge cases & error handling."""

from __future__ import annotations

import json
from pathlib import Path

import pytest


def test_expr_dsl_all_operators_immutability_and_errors():
    from des_framework import (
        Duration,
        Effect,
        Expr,
        RuntimeCommand,
        block,
        clamp,
        entity,
        exponential,
        global_,
        if_,
        lit,
        local,
        max_,
        min_,
        normal,
        now,
        pool,
        port,
        triangular,
        uniform,
    )

    x = local.var("x")
    y = global_.var("y")

    # Immutability and bool coercion rejection.
    with pytest.raises(AttributeError):
        x.foo = 1  # type: ignore[attr-defined]
    with pytest.raises(TypeError, match="Python bool"):
        bool(x)
    with pytest.raises(TypeError):
        lit(object())
    with pytest.raises(TypeError):
        Duration(True)  # type: ignore[arg-type]
    with pytest.raises(ValueError):
        Duration(-1)

    # Arithmetic, reverse ops, comparisons, boolean, unary, math, distributions, refs.
    exprs = [
        x + 1,
        1 + x,
        x - 2,
        2 - x,
        x * 3,
        3 * x,
        x / 4,
        4 / x,
        x % 5,
        5 % x,
        x == y,
        x != y,
        x <= y,
        x > y,
        x >= y,
        (x == 1) | (y == 2),
        True & (x == 1),
        False | (x == 1),
        -x,
        ~x,
        abs(x),
        x.floor(),
        x.ceil(),
        x.round(),
        x.clamp(0, 10),
        min_(x, y),
        max_(x, y),
        clamp(x, 0, 5),
        if_(x > 0, lit("pos"), lit("neg")),
        now(),
        uniform(1, 2),
        normal(10, 2),
        exponential(5),
        triangular(1, 3, 5),
        pool.in_use("ops"),
        pool.capacity("ops"),
        block.occupancy("q"),
        block.state_is("p", "busy"),
        port.ready("p", "in"),
        entity.attr("a"),
    ]
    for e in exprs:
        assert isinstance(e, Expr)
        assert "op" in e.to_ir()
    assert "Expr(" in repr(x)

    # Effects immutability and scope validation.
    eff = Effect.set_var("local", "x", 1)
    with pytest.raises(AttributeError):
        eff.bad = 2  # type: ignore[attr-defined]
    with pytest.raises(ValueError, match="scope"):
        Effect.set_var("invalid", "x", 1)
    assert Effect.raise_exception("E1", "boom").to_ir()["action"] == "raise_exception"
    assert Effect.command(RuntimeCommand.set_enabled("p", False)).to_ir()["action"] == "command"
    assert Effect.conditional(x > 0, [eff]).to_ir()["action"] == "conditional"


def test_blocks_availability_blueprint_and_layout_edge_cases():
    from des_framework import (
        Combiner,
        CompositeBlueprint,
        Duration,
        FailureModel,
        Model,
        Processor,
        Queue,
        QueueDiscipline,
        Release,
        RoutingPolicy,
        RuntimeCommand,
        Schedule,
        Seize,
        Sink,
        Source,
        Splitter,
    )
    from des_framework.sealed import normalize_layout

    # Layout normalization edge cases.
    assert normalize_layout((1, 2)) == {"x": 1.0, "y": 2.0}
    assert normalize_layout({"x": 3, "y": 4}) == {"x": 3.0, "y": 4.0}
    with pytest.raises(TypeError):
        normalize_layout("bad")  # type: ignore[arg-type]

    # Queue disciplines & routing policies.
    assert QueueDiscipline.lifo().to_ir()["discipline"] == "lifo"
    assert QueueDiscipline.shortest_processing_time("dur").to_ir()["discipline"] == "shortest_processing_time"
    assert RoutingPolicy.first_available().to_ir()["policy"] == "first_available"
    assert RoutingPolicy.round_robin().to_ir()["policy"] == "round_robin"
    assert RoutingPolicy.shortest_queue().to_ir()["policy"] == "shortest_queue"
    assert RoutingPolicy.weighted([1.0, 2.0]).to_ir()["policy"] == "weighted"
    assert RoutingPolicy.by_entity_attr("k", {"a": 0}, fallback=1).to_ir()["policy"] == "by_entity_attr"

    # Schedules & failures & runtime commands.
    sched = Schedule("s").blackout_range(10, 20).periodic_interval(50, 10, offset_ticks=5)
    assert len(sched.to_ir()["rules"]) == 2
    assert FailureModel.calendar_time("f1", 100, 10).to_ir()["trigger"]["kind"] == "calendar_time"
    assert FailureModel.cycle_count("f2", 5, 10).to_ir()["trigger"]["kind"] == "cycle_count"
    assert RuntimeCommand.swap_schedule("p", None).to_ir()["cmd"] == "swap_schedule"
    assert RuntimeCommand.swap_routing("q", "out", RoutingPolicy.round_robin()).to_ir()["cmd"] == "swap_routing"
    assert RuntimeCommand.swap_discipline("q", QueueDiscipline.lifo()).to_ir()["cmd"] == "swap_discipline"

    # Combiner / Splitter validation errors & disassemble mode.
    with pytest.raises(ValueError):
        Combiner("c", mode="transform")
    with pytest.raises(ValueError):
        Combiner("c", mode="bogus")
    with pytest.raises(ValueError):
        Splitter("sp", mode="disassemble")
    with pytest.raises(ValueError):
        Splitter("sp", mode="bogus")
    sp_dis = Splitter("sp_dis", mode="disassemble", outputs=[{"port": "a", "entity_type": "A", "count": 2}])
    assert sp_dis.id == "sp_dis"
    assert len(sp_dis.to_ir()["ports"]) == 2

    # Block .id accessors.
    assert Source("s", entity_type="P", interarrival=Duration(5)).id == "s"
    assert Queue("q").id == "q"
    assert Processor("p", duration=Duration(5)).id == "p"
    assert Sink("k").id == "k"
    assert Combiner("c").id == "c"
    assert Seize("sz", pool="ops").id == "sz"
    assert Release("rl", pool="ops").id == "rl"

    # Blueprint local pool, local schedule, nested blueprint.
    inner = CompositeBlueprint("Inner")
    inner.pool("local_p", capacity=1)
    inner.schedule(sched)
    inner.add(Queue("iq"))
    inner.expose_input("in", "iq", "in")
    inner.expose_output("out", "iq", "out")

    outer = CompositeBlueprint("Outer")
    inst = inner.instantiate("sub")
    assert inst.id == "sub"
    outer.add(inst)
    outer.expose_input("in", "sub", "in")
    outer.expose_output("out", "sub", "out")
    assert "Inner" in outer.nested_blueprints()

    m = Model("nested_demo")
    m.entity_schema("P", {"prio": "int"})
    m.add(Source("src", entity_type="P", interarrival=Duration(10), max_entities=1))
    m.add(outer.instantiate("o1"))
    m.add(Sink("sink"))
    m.connect("src", "out", "o1", "in")
    m.connect("o1", "out", "sink", "in")
    assert m.validate()["diagnostics"] == []


def test_simulation_model_and_manufacturing_operator_pool_edge_cases(tmp_path: Path):
    from des_framework import (
        CompiledModel,
        Duration,
        Model,
        RuntimeCommand,
        Sink,
        Source,
        model_ir_schema_json,
        validate_ir_json,
        viz_bundle_schema_json,
    )
    from des_manufacturing import Workstation

    # Top-level schema helpers.
    assert "ModelIR" in model_ir_schema_json()
    assert "VizBundle" in viz_bundle_schema_json()
    assert "diagnostics" in validate_ir_json(Model("empty").to_ir_json())

    # Workstation with operator_pool and exception_port.
    ws = Workstation("OpWS", duration=Duration(10), queue_capacity=5, operator_pool="ops", exception_port=True)
    m = Model("op_ws")
    m.pool("ops", capacity=1)
    m.add(Source("src", entity_type="P", interarrival=Duration(15), max_entities=2))
    m.add(ws.instantiate("ws1"))
    m.add(Sink("sink"))
    m.add(Sink("exc"))
    m.connect("src", "out", "ws1", "in")
    m.connect("ws1", "out", "sink", "in")
    m.connect("ws1", "exception", "exc", "in")

    compiled = m.build()
    with pytest.raises(AttributeError):
        compiled.x = 1  # type: ignore[attr-defined]
    assert isinstance(compiled.to_ir(), dict)
    assert isinstance(compiled.diagnostics(), list)

    sim = compiled.create_simulation(seed=3)
    # Exporting VizBundle without enabling recording raises RuntimeError.
    with pytest.raises(RuntimeError, match="enable_viz_recording"):
        sim.export_viz_bundle()

    sim.enable_tracing(True)
    sim.enqueue_command(RuntimeCommand.set_capacity("ws1/q", 8))
    sim.run_until(100)
    assert sim.now() == 100
    assert sim.exception_events_count() == 0
    assert sim.module_kpis("ws1") is not None
    assert sim.pool_kpis("global::ops") is not None
    assert sim.block_kpis("unknown") is None
    assert sim.variable_value("root", "missing") is None
    assert isinstance(sim.trace(), list)
    assert len(sim.trace()) > 0

    # Invalid JSON to CompiledModel.from_ir_json raises ValueError.
    with pytest.raises(ValueError):
        CompiledModel.from_ir_json("{invalid json")


def test_cli_error_and_all_target_paths(tmp_path: Path, capsys):
    from des_framework.cli import main

    # Unknown target returns exit code 2.
    assert main(["init-agent", "--target", "unknown-agent", "--dest", str(tmp_path)]) == 2
    assert "Unknown target" in capsys.readouterr().err

    # --target all installs all directories and handles overwriting existing skill dirs cleanly.
    assert main(["init-agent", "--target", "all", "--dest", str(tmp_path)]) == 0
    assert main(["init-agent", "--target", "all", "--dest", str(tmp_path)]) == 0
    out = capsys.readouterr().out
    assert "Antigravity" in out and "Claude Code" in out and "Codex" in out

    # check-env returns valid JSON.
    assert main(["check-env"]) == 0
    env = json.loads(capsys.readouterr().out)
    assert env["python"]["available"] is True
