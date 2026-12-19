"""End-to-end multi-stage manufacturing + logistics benchmark (task 11.1)."""

from __future__ import annotations

import json
import subprocess
from pathlib import Path

import jsonschema

ROOT = Path(__file__).resolve().parents[2]


def test_e2e_manufacturing_logistics_benchmark(tmp_path: Path):
    from des_framework import (
        CalendarAnchor,
        Combiner,
        CompiledModel,
        Duration,
        FailureModel,
        InterruptPolicy,
        Model,
        Processor,
        RuntimeCommand,
        Sink,
        Source,
        Splitter,
    )
    from des_manufacturing import AssemblyStation, Buffer, QualityGate, ShiftWorkforce, Workstation

    # Start Monday 2026-01-05T09:00:00Z, 1 tick = 1 minute.
    workforce = ShiftWorkforce(
        "ops",
        operators=2,
        shift_start_minute=9 * 60,
        shift_end_minute=17 * 60,
        break_start_minute=12 * 60,
        break_end_minute=13 * 60,
        blackout_dates=["2026-01-06"],
    )

    frame_buf = Buffer("FrameBuf", capacity=20)
    wheel_buf = Buffer("WheelBuf", capacity=40)
    asm = AssemblyStation(
        "BikeAsm",
        mode="transform",
        recipe={"frame": 1, "wheel": 2},
        output_entity_type="Bike",
        duration=Duration(20),
        schedule=workforce.schedule.id,
        failures=[FailureModel.busy_time("tool_wear", mtbf=80, mttr=15, maintenance_pool="maint")],
        interrupt_policy=InterruptPolicy.PAUSE_AND_RESUME,
    )
    paint_a = Workstation(
        "PaintA",
        duration=Duration(15),
        queue_capacity=15,
        schedule=workforce.schedule.id,
    )
    paint_b = Workstation(
        "PaintB",
        duration=Duration(15),
        queue_capacity=15,
        schedule=workforce.schedule.id,
    )
    qc = QualityGate("FinalQC", defect_prob=0.25, inspection_duration=Duration(5))

    m = Model("e2e_factory", calendar_anchor=CalendarAnchor("2026-01-05T09:00:00Z", "minute"))
    workforce.register(m)
    m.pool("maint", capacity=1)

    m.add(Source("src_frame", entity_type="frame", interarrival=Duration(25), max_entities=6, attrs={"batch": 7}))
    m.add(Source("src_wheel", entity_type="wheel", interarrival=Duration(12), max_entities=12))
    m.add(frame_buf.instantiate("bf"))
    m.add(wheel_buf.instantiate("bw"))
    m.add(asm.instantiate("asm"))
    # Kit bike into container, then unpack losslessly before painting.
    m.add(Combiner("kitter", mode="container", recipe={"in": 1}))
    m.add(Splitter("unpacker", mode="unpack"))
    m.add(paint_a.instantiate("paint_a"))
    m.add(paint_b.instantiate("paint_b"))
    # Downstream processor demonstrating AbortToException routing on a scheduled blackout.
    m.add(
        Processor(
            "cure",
            duration=Duration(10),
            schedule=workforce.schedule.id,
            interrupt_policy=InterruptPolicy.ABORT_TO_EXCEPTION,
            exception_port=True,
        )
    )
    m.add(qc.instantiate("qc"))
    m.add(Sink("shipped"))
    m.add(Sink("rework"))
    m.add(Sink("scrap"))

    m.connect("src_frame", "out", "bf", "in")
    m.connect("src_wheel", "out", "bw", "in")
    m.connect("bf", "out", "asm", "frame")
    m.connect("bw", "out", "asm", "wheel")
    m.connect("asm", "out", "kitter", "in")
    m.connect("kitter", "out", "unpacker", "in")
    m.connect("unpacker", "out", "paint_a", "in")
    m.connect("unpacker", "out", "paint_b", "in", active=False)
    m.connect("paint_a", "out", "cure", "in")
    m.connect("paint_b", "out", "cure", "in")
    m.connect("cure", "out", "qc", "in")
    m.connect("cure", "exception", "scrap", "in")
    m.connect("qc", "pass", "shipped", "in")
    m.connect("qc", "rework", "rework", "in")

    # Dynamic rewiring + capacity resize.
    m.schedule_command(120, RuntimeCommand.disconnect("unpacker", "out", "paint_a", "in"))
    m.schedule_command(120, RuntimeCommand.connect("unpacker", "out", "paint_b", "in"))
    m.schedule_command(150, RuntimeCommand.set_capacity("paint_b/q", 25))

    compiled = m.build()
    ir_json = compiled.to_ir_json()
    reloaded = CompiledModel.from_ir_json(ir_json)

    # Warm-up reset check + VizBundle export.
    stop_tick = 3 * 24 * 60
    sim_py = compiled.create_simulation(seed=77)
    sim_py.enable_viz_recording(keyframe_interval=120, start_tick=0, end_tick=stop_tick)
    sim_py.run_until(stop_tick)

    sim_json = reloaded.run(until=stop_tick, seed=77)

    # Bit-for-bit deterministic parity between Python-authored and JSON-reloaded models.
    assert sim_py.all_kpis() == sim_json.all_kpis()
    assert sim_py.polling_events_count() == 0
    assert sim_py.rejected_commands() == []
    total_out = (sim_py.sink_count("shipped") or 0) + (sim_py.sink_count("rework") or 0) + (sim_py.sink_count("scrap") or 0)
    assert total_out == 6

    # Warm-up reset sanity check on a fresh run.
    sim_wu = compiled.run(until=stop_tick, seed=77, warmup_until=60)
    assert sim_wu.polling_events_count() == 0
    assert sim_wu.block_kpis("asm/proc")["elapsed_ticks"] == stop_tick - 60

    # Schema-valid VizBundle export.
    viz_path = tmp_path / "e2e.desviz.json"
    bundle = sim_py.export_viz_bundle(viz_path)
    viz_schema = json.loads((ROOT / "docs" / "schema" / "viz-bundle.schema.json").read_text(encoding="utf-8"))
    jsonschema.validate(instance=bundle, schema=viz_schema)
    assert bundle["end_tick"] == stop_tick
    assert any(e["kind"] == "edge_toggled" for e in bundle["events"])
    assert any(e["kind"] == "capacity_changed" for e in bundle["events"])

    # Verify des-mcp parity (when binary exists in target/debug).
    mcp_bin = ROOT / "target" / "debug" / "des-mcp"
    if not mcp_bin.exists():
        subprocess.run(["cargo", "build", "-p", "des-mcp"], cwd=ROOT, check=True)
    proc = subprocess.Popen(
        [str(mcp_bin)],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        text=True,
    )
    assert proc.stdin is not None and proc.stdout is not None
    req_val = {
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {"name": "des_validate_model", "arguments": {"model": json.loads(ir_json)}},
    }
    proc.stdin.write(json.dumps(req_val) + "\n")
    proc.stdin.flush()
    val_resp = json.loads(proc.stdout.readline())
    val_payload = json.loads(val_resp["result"]["content"][0]["text"])
    assert val_payload["valid"] is True

    mcp_viz = tmp_path / "mcp.desviz.json"
    req_run = {
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {
            "name": "des_run_simulation",
            "arguments": {
                "model": json.loads(ir_json),
                "stop_tick": stop_tick,
                "seed": 77,
                "viz_output_path": str(mcp_viz),
                "keyframe_interval": 240,
            },
        },
    }
    proc.stdin.write(json.dumps(req_run) + "\n")
    proc.stdin.flush()
    run_resp = json.loads(proc.stdout.readline())
    run_payload = json.loads(run_resp["result"]["content"][0]["text"])
    proc.stdin.close()
    proc.wait(timeout=10)

    assert run_payload["kpis"] == sim_py.all_kpis()
    assert mcp_viz.exists()
