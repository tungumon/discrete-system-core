"""End-to-end test suite exercising every runnable DES system in `examples/`."""

from __future__ import annotations

import importlib
import json
import subprocess
import sys
from pathlib import Path

import jsonschema
import pytest

from des_framework import CompiledModel, export_diagram

ROOT = Path(__file__).resolve().parents[2]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

EXAMPLES = [
    ("ev_battery_takt_factory", 400, 42),
    ("ecommerce_checkout_platform", 300, 11),
    ("llm_rag_serving_pipeline", 500, 7),
    ("hospital_emergency_department", 400, 19),
    ("warehouse_fulfillment_logistics", 300, 31),
    ("semiconductor_wafer_fab", 3 * 24 * 60, 23),
    ("fintech_payment_clearing", 350, 55),
    ("airport_baggage_security", 300, 101),
    ("contact_center", 400, 5),
    ("cicd_build_pipeline", 300, 3),
]


def _load_schema(filename: str) -> dict:
    return json.loads((ROOT / "docs" / "schema" / filename).read_text(encoding="utf-8"))


@pytest.mark.parametrize("module_name,stop_tick,seed", EXAMPLES)
def test_example_runs_as_standalone_script(module_name: str, stop_tick: int, seed: int):
    script = ROOT / "examples" / f"{module_name}.py"
    assert script.exists(), f"Missing example script: {script}"
    proc = subprocess.run(
        [sys.executable, str(script)],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=True,
    )
    assert "polling_events=0" in proc.stdout


@pytest.mark.parametrize("module_name,stop_tick,seed", EXAMPLES)
def test_example_ir_schema_determinism_viz_and_diagram(
    module_name: str, stop_tick: int, seed: int, tmp_path: Path
):
    mod = importlib.import_module(f"examples.{module_name}")
    model = mod.build_model()
    compiled = model.build()

    # 1. Validate exported ModelIR against canonical JSON Schema.
    ir_json = compiled.to_ir_json()
    jsonschema.validate(instance=json.loads(ir_json), schema=_load_schema("model-ir.schema.json"))

    # 2. Bit-for-bit deterministic parity between direct Python build and JSON-reloaded build.
    sim_direct = compiled.create_simulation(seed=seed)
    sim_direct.enable_viz_recording(keyframe_interval=100, start_tick=0, end_tick=stop_tick)
    sim_direct.run_until(stop_tick)

    sim_reloaded = CompiledModel.from_ir_json(ir_json).run(until=stop_tick, seed=seed)

    assert sim_direct.polling_events_count() == 0
    assert sim_direct.rejected_commands() == []
    assert sim_direct.all_kpis() == sim_reloaded.all_kpis()

    # 3. Export and schema-validate VizBundle.
    viz_path = tmp_path / f"{module_name}.desviz.json"
    bundle = sim_direct.export_viz_bundle(viz_path)
    jsonschema.validate(instance=bundle, schema=_load_schema("viz-bundle.schema.json"))
    assert bundle["end_tick"] == stop_tick

    # 4. Export static HTML architecture diagram (Block View + Process View).
    html_path = tmp_path / f"{module_name}.html"
    export_diagram(compiled, html_path)
    html = html_path.read_text(encoding="utf-8")
    assert module_name in html
    assert "Block View" in html and "Process View" in html


def test_ev_battery_takt_factory_domain_invariants():
    from examples import ev_battery_takt_factory

    res = ev_battery_takt_factory.run_example(stop_tick=400, seed=42)
    assert res["polling_events"] == 0
    # All 8 battery packs complete through shipped + rework + scrap.
    assert res["shipped"] + res["rework"] + res["scrap"] == 8
    assert res["scrap"] == 0
    # TaktLine completed all 8 packs (including carried-over wire_harness + teardown penalty at EOL rework).
    assert res["kpis"]["blocks"]["takt/takt"]["exits"] == 8


def test_ecommerce_checkout_platform_domain_invariants():
    from examples import ecommerce_checkout_platform

    res = ecommerce_checkout_platform.run_example(stop_tick=300, seed=11)
    assert res["polling_events"] == 0
    total = res["http_200"] + res["http_429"] + res["http_504"] + res["dlq"]
    assert total == 12
    assert res["http_200"] > 0
    # All 3 scatter-gather microservices processed every admitted request.
    assert res["kpis"]["blocks"]["auth_svc"]["exits"] == res["kpis"]["blocks"]["inventory_svc"]["exits"]
    assert res["kpis"]["blocks"]["inventory_svc"]["exits"] == res["kpis"]["blocks"]["pricing_svc"]["exits"]


def test_llm_rag_serving_pipeline_domain_invariants():
    from examples import llm_rag_serving_pipeline

    res = llm_rag_serving_pipeline.run_example(stop_tick=500, seed=7)
    assert res["polling_events"] == 0
    assert res["ttft_avg"] == pytest.approx(20.0)
    assert res["decode_avg"] == pytest.approx(50.0)
    # 10 prompts total; micro-batch size 4 means completed is a multiple of 4 (<= 8) + timed_out >= 0.
    assert res["completed"] >= 4
    assert res["completed"] % 4 == 0


def test_hospital_emergency_department_domain_invariants():
    from examples import hospital_emergency_department

    res = hospital_emergency_department.run_example(stop_tick=400, seed=19)
    assert res["polling_events"] == 0
    assert res["rejected_commands"] == []
    # 8 walk-in + 4 ambulance = 12 patients total.
    assert res["discharged"] == 12
    assert res["mri_scans"] == 4
    assert res["fast_track"] == 8


def test_warehouse_fulfillment_logistics_domain_invariants():
    from examples import warehouse_fulfillment_logistics

    res = warehouse_fulfillment_logistics.run_example(stop_tick=300, seed=31)
    assert res["polling_events"] == 0
    assert res["rejected_commands"] == []
    # 15 items = 5 totes of 3 items -> unpacked losslessly -> 15 items dispatched across both pack lines.
    assert res["dispatched"] == 15
    assert res["pack_a_exits"] > 0
    assert res["pack_b_exits"] > 0
    assert res["pack_a_exits"] + res["pack_b_exits"] == 15


def test_semiconductor_wafer_fab_domain_invariants():
    from examples import semiconductor_wafer_fab

    res = semiconductor_wafer_fab.run_example(stop_tick=3 * 24 * 60, seed=23)
    assert res["polling_events"] == 0
    # All 10 wafer lots eventually pass metrology QC; re-entrant rework means etch_runs >= 10.
    assert res["qualified"] == 10
    assert res["etch_runs"] >= 10
    assert res["etch_runs"] > 10


def test_fintech_payment_clearing_domain_invariants():
    from examples import fintech_payment_clearing

    res = fintech_payment_clearing.run_example(stop_tick=350, seed=55)
    assert res["polling_events"] == 0
    total = res["settled"] + res["fallback"] + res["timed_out"] + res["dlq"]
    assert total == 12
    assert res["settled"] > 0


def test_airport_baggage_security_domain_invariants():
    from examples import airport_baggage_security

    res = airport_baggage_security.run_example(stop_tick=300, seed=101)
    assert res["polling_events"] == 0
    assert res["rejected_commands"] == []
    # All 16 passengers clear either primary customs or secondary inspection.
    assert res["cleared"] + res["secondary_cleared"] == 16
    assert res["cleared"] > 0
    assert res["secondary_cleared"] > 0


def test_contact_center_domain_invariants():
    from examples import contact_center

    res = contact_center.run_example(stop_tick=400, seed=5)
    assert res["polling_events"] == 0
    # All 20 callers are either resolved by agents or abandon after the 30-tick hold timeout.
    assert res["resolved"] + res["abandoned"] == 20
    assert res["resolved"] > 0
    assert res["abandoned"] > 0


def test_cicd_build_pipeline_domain_invariants():
    from examples import cicd_build_pipeline

    res = cicd_build_pipeline.run_example(stop_tick=300, seed=3)
    assert res["polling_events"] == 0
    # All 6 commits fan out, rejoin with merged attrs (deploy_cost=4 + tests_passed=1 + lint_passed=1 = 6), and deploy.
    assert res["deployed"] == 6
    assert res["deploy_latency"] == pytest.approx(6.0)


def test_examples_verify_requirements_and_diagnose_bottlenecks_via_mcp():
    from examples import hospital_emergency_department

    mcp_bin = ROOT / "target" / "debug" / "des-mcp"
    if not mcp_bin.exists():
        subprocess.run(["cargo", "build", "-p", "des-mcp"], cwd=ROOT, check=True)

    ir = json.loads(hospital_emergency_department.build_model().build().to_ir_json())

    proc = subprocess.Popen(
        [str(mcp_bin)],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        text=True,
    )
    assert proc.stdin is not None and proc.stdout is not None

    verify_req = {
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": "des_verify_requirements",
            "arguments": {
                "model": ir,
                "stop_tick": 400,
                "num_seeds": 2,
                "requirements": {
                    "name": "hospital_ed_sla",
                    "requirements": [
                        {
                            "id": "REQ-ED-01",
                            "description": "All 12 patients discharged within 400 ticks",
                            "target": {"kind": "sink", "path": "discharged"},
                            "metric": "exits",
                            "op": "gte",
                            "target_value": 12.0,
                        }
                    ],
                },
            },
        },
    }
    proc.stdin.write(json.dumps(verify_req) + "\n")
    proc.stdin.flush()
    verify_resp = json.loads(proc.stdout.readline())
    verify_payload = json.loads(verify_resp["result"]["content"][0]["text"])
    assert verify_payload["overall_status"] == "pass"

    diag_req = {
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {
            "name": "des_diagnose_bottlenecks",
            "arguments": {"model": ir, "stop_tick": 400, "seed": 19, "top_n": 3},
        },
    }
    proc.stdin.write(json.dumps(diag_req) + "\n")
    proc.stdin.flush()
    diag_resp = json.loads(proc.stdout.readline())
    diag_payload = json.loads(diag_resp["result"]["content"][0]["text"])
    proc.stdin.close()
    proc.wait(timeout=10)

    assert len(diag_payload["bottlenecks"]) > 0
