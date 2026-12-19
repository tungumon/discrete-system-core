"""Tests for the PyO3 native bridge des_framework._native (TDD RED step for task 8.1)."""

import json


def _sample_ir() -> dict:
    return {
        "name": "py_bridge_demo",
        "blocks": [
            {
                "id": "src",
                "kind": {
                    "kind": "source",
                    "entity_type": "Part",
                    "interarrival": {"op": "lit", "value": {"type": "duration", "value": 100}},
                    "max_entities": 3,
                },
                "ports": [{"name": "out", "direction": "output"}],
            },
            {
                "id": "q",
                "kind": {"kind": "queue", "capacity": 10, "discipline": {"discipline": "fifo"}},
                "ports": [
                    {"name": "in", "direction": "input"},
                    {"name": "out", "direction": "output"},
                ],
            },
            {
                "id": "proc",
                "kind": {
                    "kind": "processor",
                    "capacity": 1,
                    "duration": {"op": "lit", "value": {"type": "duration", "value": 40}},
                },
                "ports": [
                    {"name": "in", "direction": "input"},
                    {"name": "out", "direction": "output"},
                ],
            },
            {
                "id": "sink",
                "kind": {"kind": "sink"},
                "ports": [{"name": "in", "direction": "input"}],
            },
        ],
        "edges": [
            {"from_block": "src", "from_port": "out", "to_block": "q", "to_port": "in"},
            {"from_block": "q", "from_port": "out", "to_block": "proc", "to_port": "in"},
            {"from_block": "proc", "from_port": "out", "to_block": "sink", "to_port": "in"},
        ],
    }


def test_native_bridge_validate_schema_run_and_kpis():
    from des_framework import _native

    schema = json.loads(_native.model_ir_schema_json())
    assert schema["title"] == "ModelIR"

    ir_json = json.dumps(_sample_ir())
    report = json.loads(_native.validate_ir_json(ir_json))
    assert all(d["severity"] != "error" for d in report["diagnostics"])

    sim = _native.PySimulation.from_ir_json(ir_json, 42)
    sim.enable_tracing(True)
    sim.run_until(1000)
    assert sim.now() == 1000
    assert sim.polling_events_count() == 0

    proc_kpis = json.loads(sim.block_kpis_json("proc"))
    assert proc_kpis["exits"] == 3
    assert abs(proc_kpis["utilization"] - 0.12) < 1e-6  # 120 / 1000

    root_kpis = json.loads(sim.module_kpis_json("root"))
    assert root_kpis["block_count"] == 4

    all_kpis = json.loads(sim.all_kpis_json())
    assert all_kpis["polling_events"] == 0
    assert "proc" in all_kpis["blocks"]

    trace = json.loads(sim.trace_json("proc", None, None))
    assert len(trace) > 0

    sim.reset_stats(1000)
    after_reset = json.loads(sim.block_kpis_json("proc"))
    assert after_reset["elapsed_ticks"] == 0
    assert after_reset["exits"] == 0

    # Runtime command enqueue works over JSON.
    sim.enqueue_command_json(
        json.dumps(
            {
                "cmd": "set_capacity",
                "target": "q",
                "is_pool": False,
                "capacity": 20,
                "transition_policy": "drain",
            }
        )
    )
    sim.run_until(1005)
    assert sim.now() == 1005


def test_native_bridge_rejects_invalid_ir_with_structured_diagnostics():
    from des_framework import _native

    bad = {"name": "bad", "blocks": [{"id": "s", "kind": {"kind": "sink"}, "ports": [{"name": "in", "direction": "input"}]}], "edges": []}
    report = json.loads(_native.validate_ir_json(json.dumps(bad)))
    assert any(d["code_str"] == "DES-E105" for d in report["diagnostics"])
