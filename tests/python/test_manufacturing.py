"""Tests for des_manufacturing domain library (TDD RED step for task 8.3)."""

import pytest


def test_manufacturing_blocks_compose_without_subclassing():
    from des_framework import CompositeBlueprint
    from des_manufacturing import AssemblyStation, Buffer, QualityGate, ShiftWorkforce, Workstation

    for builder in (Workstation, AssemblyStation, Buffer, QualityGate, ShiftWorkforce):
        assert callable(builder)

    ws = Workstation("ws_a", duration=20, queue_capacity=5)
    assert isinstance(ws, CompositeBlueprint)
    asm = AssemblyStation("asm_a", recipe={"frame": 1, "wheel": 2}, duration=30, output_entity_type="Bike")
    assert isinstance(asm, CompositeBlueprint)
    buf = Buffer("buf_a", capacity=10)
    assert isinstance(buf, CompositeBlueprint)
    qg = QualityGate("qg_a", defect_prob=0.2)
    assert isinstance(qg, CompositeBlueprint)
    wf = ShiftWorkforce("wf_a", operators=2)
    assert isinstance(wf.schedule, object)


def test_workstation_with_shift_break_vacation_and_breakdown():
    from des_framework import CalendarAnchor, Duration, FailureModel, Model, Sink, Source
    from des_manufacturing import ShiftWorkforce, Workstation

    workforce = ShiftWorkforce(
        "day_shift",
        operators=2,
        shift_start_minute=9 * 60,
        shift_end_minute=17 * 60,
        break_start_minute=12 * 60,
        break_end_minute=13 * 60,
        blackout_dates=["2026-01-06"],
    )
    ws = Workstation(
        "machining",
        duration=Duration(30),
        queue_capacity=10,
        schedule=workforce.schedule.id,
        failures=[FailureModel.busy_time("jam", mtbf=120, mttr=20, maintenance_pool="maint")],
    )

    # Start Monday 2026-01-05T09:00:00Z, 1 tick = 1 minute.
    m = Model("shift_demo", calendar_anchor=CalendarAnchor("2026-01-05T09:00:00Z", "minute"))
    m.schedule(workforce.schedule)
    m.pool("maint", capacity=1)
    m.add(Source("src", entity_type="Part", interarrival=Duration(30), max_entities=12))
    m.add(ws.instantiate("ws1"))
    m.add(Sink("sink"))
    m.connect("src", "out", "ws1", "in")
    m.connect("ws1", "out", "sink", "in")

    # Over 3 days (Mon, Tue vacation blackout, Wed), all 12 parts should finish with zero polling.
    sim = m.build().run(until=3 * 24 * 60, seed=11)
    assert sim.sink_count("sink") == 12
    assert sim.polling_events_count() == 0
    proc_kpis = sim.block_kpis("ws1/proc")
    assert proc_kpis is not None
    assert proc_kpis["down_ratio"] > 0.0
    assert proc_kpis["effective_efficiency"] > proc_kpis["utilization"]


def test_assembly_station_kitting_and_transform():
    from des_framework import Duration, Model, Sink, Source
    from des_manufacturing import AssemblyStation, Buffer

    buf_f = Buffer("FrameBuf", capacity=10)
    buf_w = Buffer("WheelBuf", capacity=10)
    asm = AssemblyStation(
        "BikeAsm",
        mode="transform",
        recipe={"frame": 1, "wheel": 2},
        output_entity_type="Bike",
        duration=Duration(25),
    )

    m = Model("assembly_demo")
    m.add(Source("src_frame", entity_type="frame", interarrival=Duration(40), max_entities=3))
    m.add(Source("src_wheel", entity_type="wheel", interarrival=Duration(20), max_entities=6))
    m.add(buf_f.instantiate("bf"))
    m.add(buf_w.instantiate("bw"))
    m.add(asm.instantiate("asm"))
    m.add(Sink("sink"))
    m.connect("src_frame", "out", "bf", "in")
    m.connect("src_wheel", "out", "bw", "in")
    m.connect("bf", "out", "asm", "frame")
    m.connect("bw", "out", "asm", "wheel")
    m.connect("asm", "out", "sink", "in")

    sim = m.build().run(until=500, seed=5)
    assert sim.sink_count("sink") == 3
    assert sim.polling_events_count() == 0


def test_quality_gate_and_dynamic_rerouting():
    from des_framework import Duration, Model, RuntimeCommand, Sink, Source
    from des_manufacturing import QualityGate, Workstation

    ws_main = Workstation("MainWS", duration=Duration(15), queue_capacity=10)
    ws_alt = Workstation("AltWS", duration=Duration(15), queue_capacity=10)
    qg = QualityGate("InspGate", defect_prob=0.5)

    m = Model("quality_reroute")
    m.add(Source("src", entity_type="Part", interarrival=Duration(10), max_entities=10))
    m.add(ws_main.instantiate("main"))
    m.add(ws_alt.instantiate("alt"))
    m.add(qg.instantiate("gate"))
    m.add(Sink("good_sink"))
    m.add(Sink("scrap_sink"))
    m.connect("src", "out", "main", "in")
    m.connect("src", "out", "alt", "in", active=False)
    m.connect("main", "out", "gate", "in")
    m.connect("alt", "out", "gate", "in")
    m.connect("gate", "pass", "good_sink", "in")
    m.connect("gate", "rework", "scrap_sink", "in")

    # Dynamically shift flow from main to alt at tick 45.
    m.schedule_command(45, RuntimeCommand.disconnect("src", "out", "main", "in"))
    m.schedule_command(45, RuntimeCommand.connect("src", "out", "alt", "in"))

    sim = m.build().run(until=500, seed=99)
    total_out = (sim.sink_count("good_sink") or 0) + (sim.sink_count("scrap_sink") or 0)
    assert total_out == 10
    assert sim.rejected_commands() == []
    assert sim.block_kpis("main/proc")["exits"] > 0
    assert sim.block_kpis("alt/proc")["exits"] > 0
    assert sim.polling_events_count() == 0


def test_parallel_station_and_takt_line_python_wrappers():
    from des_framework import Duration, Model, Sink, Source
    from des_manufacturing import (
        CarryoverPolicy,
        EndOfLineReworkBay,
        ParallelStation,
        TaktLine,
        TaskGraph,
        ViolationPolicy,
    )

    # 1. ParallelStation (Pattern A)
    cnc = ParallelStation("CncBank", lanes=3, duration=30, exception_port=True)
    m_par = Model("py_parallel")
    m_par.add(Source("src", entity_type="Part", interarrival=Duration(10), max_entities=6))
    m_par.add(cnc.instantiate("cnc"))
    m_par.add(Sink("sink"))
    m_par.connect("src", "out", "cnc", "in")
    m_par.connect("cnc", "out", "sink", "in")
    sim_par = m_par.build().run(until=95, seed=1)
    assert sim_par.sink_count("sink") == 6
    assert sim_par.polling_events_count() == 0

    # 2. TaktLine with PERT TaskGraph + TeardownPenalty + EndOfLineReworkBay
    tg = (
        TaskGraph()
        .task("wiring", station="s1", duration=80)
        .task("panel", station="s2", duration=30)
        .blocks_access("panel", "wiring", on_violation=ViolationPolicy.teardown_penalty(25))
    )
    takt = TaktLine(
        "FinalLine",
        takt_time=60,
        stations=["s1", "s2"],
        mode="push_through",
        carryover=CarryoverPolicy.END_OF_LINE_ONLY,
        task_graph=tg,
        eol_rework=EndOfLineReworkBay(capacity=2),
    )
    m_takt = Model("py_takt")
    m_takt.add(Source("src", entity_type="Car", interarrival=Duration(60), max_entities=2))
    m_takt.add(takt.instantiate("line"))
    m_takt.add(Sink("sink"))
    m_takt.connect("src", "out", "line", "in")
    m_takt.connect("line", "out", "sink", "in")
    sim_takt = m_takt.build().run(until=400, seed=1)
    assert sim_takt.sink_count("sink") == 2
    tk = sim_takt.all_kpis()["takt_lines"]["line/takt"]
    assert tk["constraint_violations"] == 2
    assert tk["eol_rework_ticks"] == 90
    assert sim_takt.polling_events_count() == 0

