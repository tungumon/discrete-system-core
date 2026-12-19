"""Tests for static HTML architecture diagram generation and `des diagram` CLI (TDD RED)."""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path

import pytest


def _sample_model():
    from des_framework import Duration, FailureModel, Model, RuntimeCommand, Sink, Source
    from des_manufacturing import AssemblyStation, Buffer, QualityGate, ShiftWorkforce, Workstation

    wf = ShiftWorkforce("ops", operators=2)
    bf = Buffer("FrameBuf", capacity=10)
    bw = Buffer("WheelBuf", capacity=20)
    asm = AssemblyStation(
        "BikeAsm",
        recipe={"frame": 1, "wheel": 2},
        output_entity_type="Bike",
        duration=Duration(20),
        schedule=wf.schedule.id,
        failures=[FailureModel.busy_time("jam", mtbf=100, mttr=15, maintenance_pool="maint")],
    )
    ws = Workstation("Paint", duration=Duration(15), queue_capacity=8, layout_unused=None) if False else Workstation(
        "Paint", duration=Duration(15), queue_capacity=8, schedule=wf.schedule.id
    )
    qg = QualityGate("QC", defect_prob=0.1)

    m = Model("bike_arch")
    wf.register(m)
    m.pool("maint", capacity=1)
    m.variable("target_rate", "int", 10)
    m.add(Source("src_frame", entity_type="frame", interarrival=Duration(20), layout=(40, 60)))
    m.add(Source("src_wheel", entity_type="wheel", interarrival=Duration(10), layout=(40, 180)))
    m.add(bf.instantiate("bf"))
    m.add(bw.instantiate("bw"))
    m.add(asm.instantiate("asm"))
    m.add(ws.instantiate("paint"))
    m.add(qg.instantiate("qc"))
    m.add(Sink("shipped"))
    m.add(Sink("rework"))
    m.connect("src_frame", "out", "bf", "in")
    m.connect("src_wheel", "out", "bw", "in")
    m.connect("bf", "out", "asm", "frame")
    m.connect("bw", "out", "asm", "wheel")
    m.connect("asm", "out", "paint", "in")
    m.connect("paint", "out", "qc", "in")
    m.connect("qc", "pass", "shipped", "in")
    m.connect("qc", "rework", "rework", "in", active=False)
    m.schedule_command(100, RuntimeCommand.connect("qc", "rework", "rework", "in"))
    return m


def test_render_and_export_diagram_from_model_and_compiled_model(tmp_path: Path):
    from des_framework import render_diagram_html

    m = _sample_model()
    html = render_diagram_html(m)
    assert "<!doctype html>" in html.lower()
    assert "<svg" in html
    assert "bike_arch" in html
    assert "BikeAsm" in html
    assert "src_frame" in html
    assert "shipped" in html
    # Zero external CDN dependencies (fully offline static HTML).
    assert "https://cdn" not in html and "unpkg.com" not in html

    out_model = tmp_path / "from_model.html"
    written = m.export_diagram(out_model)
    assert written == out_model
    assert out_model.exists()
    assert "bike_arch" in out_model.read_text(encoding="utf-8")

    out_compiled = tmp_path / "from_compiled.html"
    m.build().export_diagram(out_compiled)
    assert out_compiled.exists()


def test_diagram_highlights_validation_errors_on_incomplete_model(tmp_path: Path):
    from des_framework import Model, Sink, render_diagram_html

    broken = Model("wip_broken")
    broken.add(Sink("dangling_sink"))

    html = render_diagram_html(broken)
    assert "wip_broken" in html
    assert "DES-E105" in html
    assert "dangling_sink" in html

    html_no_val = render_diagram_html(broken, include_validation=False)
    assert "DES-E105" not in html_no_val


def test_diagram_rejects_invalid_source_type():
    from des_framework import render_diagram_html

    with pytest.raises(TypeError):
        render_diagram_html(12345)  # type: ignore[arg-type]


def test_cli_diagram_from_json_and_python_script(tmp_path: Path, capsys):
    from des_framework.cli import main

    m = _sample_model()
    ir_path = tmp_path / "bike.ir.json"
    ir_path.write_text(m.to_ir_json(), encoding="utf-8")

    # 1. From ModelIR JSON file.
    out_json_html = tmp_path / "from_json.html"
    rc = main(["diagram", str(ir_path), "-o", str(out_json_html)])
    assert rc == 0
    assert out_json_html.exists()
    assert "bike_arch" in out_json_html.read_text(encoding="utf-8")
    assert str(out_json_html) in capsys.readouterr().out

    # 2. From Python script (auto-discover Model variable).
    py_script = tmp_path / "my_line.py"
    py_script.write_text(
        "\n".join(
            [
                "from des_framework import Duration, Model, Processor, Queue, Sink, Source",
                "def build_model():",
                "    m = Model('script_line')",
                "    m.add(Source('s', entity_type='P', interarrival=Duration(10)))",
                "    m.add(Queue('q'))",
                "    m.add(Processor('p', duration=Duration(5)))",
                "    m.add(Sink('k'))",
                "    m.connect('s', 'out', 'q', 'in')",
                "    m.connect('q', 'out', 'p', 'in')",
                "    m.connect('p', 'out', 'k', 'in')",
                "    return m",
                "model = build_model()",
            ]
        ),
        encoding="utf-8",
    )
    out_py_html = tmp_path / "from_py.html"
    rc = main(["diagram", str(py_script), "-o", str(out_py_html)])
    assert rc == 0
    assert "script_line" in out_py_html.read_text(encoding="utf-8")

    # 3. From Python script with explicit factory function (:build_model).
    out_factory_html = tmp_path / "from_factory.html"
    rc = main(["diagram", f"{py_script}:build_model", "-o", str(out_factory_html)])
    assert rc == 0
    assert "script_line" in out_factory_html.read_text(encoding="utf-8")

    # 4. Error paths: missing file, unknown attribute, empty script.
    assert main(["diagram", str(tmp_path / "nope.json")]) == 2
    assert main(["diagram", f"{py_script}:missing_attr"]) == 2
    empty_py = tmp_path / "empty.py"
    empty_py.write_text("x = 1\n", encoding="utf-8")
    assert main(["diagram", str(empty_py)]) == 2

    # 5. Subprocess invocation via installed `des` console script.
    des_bin = Path(sys.executable).parent / "des"
    out_cli = tmp_path / "via_bin.html"
    res = subprocess.run(
        [str(des_bin), "diagram", str(ir_path), "--view", "process", "-o", str(out_cli)],
        capture_output=True,
        text=True,
        check=False,
    )
    assert res.returncode == 0
    assert out_cli.exists()
    html_text = out_cli.read_text(encoding="utf-8")
    assert "Block View" in html_text
    assert "Process View" in html_text
    assert '"default_view": "process"' in html_text


def test_process_view_unrolls_rework_cycles_strictly_left_to_right():
    from des_framework import Duration, Model, Processor, Queue, RoutingPolicy, Sink, Source, render_diagram_html
    from des_framework.diagram import build_process_view

    # Rework loop: src -> ws -> qc -> (pass: sink, rework: ws)
    m = Model("rework_vsm")
    m.add(Source("src", entity_type="Part", interarrival=Duration(10)))
    m.add(Queue("q"))
    m.add(Processor("ws", duration=Duration(15)))
    m.add(Processor("qc", duration=Duration(5), routing=RoutingPolicy.round_robin()))
    m.add(Sink("sink"))
    m.connect("src", "out", "q", "in")
    m.connect("q", "out", "ws", "in")
    m.connect("ws", "out", "qc", "in")
    m.connect("qc", "out", "sink", "in")
    m.connect("qc", "out", "q", "in")

    ir = m.to_ir()
    pv = build_process_view(ir["blocks"], ir["edges"], max_revisits=2)

    # Reused blocks (q, ws, qc) appear multiple times in process view.
    ws_nodes = [n for n in pv["nodes"] if n["block_id"] == "ws"]
    q_nodes = [n for n in pv["nodes"] if n["block_id"] == "q"]
    assert len(ws_nodes) == 2
    assert len(q_nodes) == 2

    # Every edge goes strictly left-to-right (col(from) < col(to)).
    col_by_step = {n["step_id"]: n["col"] for n in pv["nodes"]}
    assert pv["edges"]
    for edge in pv["edges"]:
        assert col_by_step[edge["from_step"]] < col_by_step[edge["to_step"]]

    # Invalid view raises ValueError.
    with pytest.raises(ValueError, match="block|process"):
        render_diagram_html(m, view="invalid")

    html = render_diagram_html(m, view="process")
    assert "Block View" in html and "Process View" in html
    assert '"default_view": "process"' in html


def test_process_view_handles_dual_entry_cycles_and_disconnected_blocks():
    from des_framework import build_process_view, render_diagram_html

    # Dual-entry cycle: src -> b, src -> c, b <-> c, plus an orphan block.
    blocks = [
        {"id": "src", "kind": {"kind": "source"}},
        {"id": "b", "kind": {"kind": "processor"}},
        {"id": "c", "kind": {"kind": "processor"}},
        {"id": "orphan", "kind": {"kind": "queue"}},
    ]
    edges = [
        {"from_block": "src", "from_port": "out", "to_block": "b", "to_port": "in", "active": True},
        {"from_block": "src", "from_port": "out", "to_block": "c", "to_port": "in", "active": True},
        {"from_block": "b", "from_port": "out", "to_block": "c", "to_port": "in", "active": True},
        {"from_block": "c", "from_port": "out", "to_block": "b", "to_port": "in", "active": True},
    ]
    pv = build_process_view(blocks, edges, max_revisits=2)
    col_by_step = {n["step_id"]: n["col"] for n in pv["nodes"]}
    assert any(n["block_id"] == "orphan" for n in pv["nodes"])
    for edge in pv["edges"]:
        assert col_by_step[edge["from_step"]] < col_by_step[edge["to_step"]]

    # Pure cycle with no source / no zero-in-degree block.
    pure_blocks = [
        {"id": "x", "kind": {"kind": "processor"}},
        {"id": "y", "kind": {"kind": "processor"}},
    ]
    pure_edges = [
        {"from_block": "x", "from_port": "out", "to_block": "y", "to_port": "in", "active": True},
        {"from_block": "y", "from_port": "out", "to_block": "x", "to_port": "in", "active": True},
    ]
    pv_pure = build_process_view(pure_blocks, pure_edges, max_revisits=2)
    pure_cols = {n["step_id"]: n["col"] for n in pv_pure["nodes"]}
    assert pv_pure["edges"]
    for edge in pv_pure["edges"]:
        assert pure_cols[edge["from_step"]] < pure_cols[edge["to_step"]]

    # JSON string input coercion path.
    ir_json = json.dumps({"schema_version": "1.0.0", "name": "json_str_test", "blocks": pure_blocks, "edges": pure_edges})
    html = render_diagram_html(ir_json, include_validation=False, view="process")
    assert "json_str_test" in html


def test_diagram_renders_parallel_station_and_takt_line():
    from des_framework import Duration, Model, Sink, Source, render_diagram_html
    from des_manufacturing import CarryoverPolicy, EndOfLineReworkBay, ParallelStation, TaktLine

    ps = ParallelStation("CncBank", lanes=2, duration=20)
    tl = TaktLine(
        "FinalTakt",
        takt_time=60,
        stations=[{"id": "s1", "duration": 45}, {"id": "s2", "duration": 50}],
        mode="push_through",
        carryover=CarryoverPolicy.DOWNSTREAM_IF_ELIGIBLE,
        eol_rework=EndOfLineReworkBay(capacity=1),
    )
    m = Model("parallel_and_takt_diagram")
    m.add(Source("src", entity_type="Unit", interarrival=Duration(30)))
    m.add(ps.instantiate("cnc"))
    m.add(tl.instantiate("takt"))
    m.add(Sink("sink"))
    m.connect("src", "out", "cnc", "in")
    m.connect("cnc", "out", "takt", "in")
    m.connect("takt", "out", "sink", "in")

    html_block = render_diagram_html(m, view="block")
    assert "takt_line" in html_block
    assert "CncBank" in html_block
    assert "FinalTakt" in html_block

    html_proc = render_diagram_html(m, view="process")
    assert '"default_view": "process"' in html_proc
    assert "bp:CncBank" in html_proc
    assert "bp:FinalTakt" in html_proc



