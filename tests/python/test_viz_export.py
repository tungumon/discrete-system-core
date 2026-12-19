"""Tests for VizBundle export through PyO3 and Python SDK (TDD RED for task 9.2)."""

import json
from pathlib import Path

import jsonschema

ROOT = Path(__file__).resolve().parents[2]


def test_python_export_viz_bundle_validates_against_schema(tmp_path: Path):
    from des_framework import Duration, Model, Sink, Source
    from des_manufacturing import Workstation

    ws = Workstation("WS", duration=Duration(20), queue_capacity=10)
    m = Model("viz_py_demo")
    m.add(Source("src", entity_type="Part", interarrival=Duration(30), max_entities=5))
    m.add(ws.instantiate("ws1"))
    m.add(Sink("sink"))
    m.connect("src", "out", "ws1", "in")
    m.connect("ws1", "out", "sink", "in")

    sim = m.build().create_simulation(seed=42)
    sim.enable_viz_recording(keyframe_interval=50, start_tick=0, end_tick=300)
    sim.run_until(300)

    out_file = tmp_path / "sample.desviz.json"
    bundle = sim.export_viz_bundle(out_file)
    assert out_file.exists()
    assert bundle["model_name"] == "viz_py_demo"
    assert bundle["end_tick"] == 300
    assert len(bundle["keyframes"]) >= 2

    schema = json.loads((ROOT / "docs" / "schema" / "viz-bundle.schema.json").read_text(encoding="utf-8"))
    jsonschema.validate(instance=bundle, schema=schema)
