# Manufacturing & Logistics Cookbook

Copy-pasteable recipes built strictly from `des_manufacturing` blueprints (`Workstation`, `AssemblyStation`, `Buffer`, `QualityGate`, `ShiftWorkforce`).

## Recipe 1: Assembly Line with Shifts, Lunch Break & Vacation Blackout

```python
from des_framework import CalendarAnchor, Duration, FailureModel, Model, Sink, Source
from des_manufacturing import AssemblyStation, Buffer, ShiftWorkforce, Workstation

workforce = ShiftWorkforce(
    "ops",
    operators=2,
    shift_start_minute=9 * 60,
    shift_end_minute=17 * 60,
    break_start_minute=12 * 60,
    break_end_minute=13 * 60,
    blackout_dates=["2026-01-06"],
)

frame_buf = Buffer("FrameBuf", capacity=10)
wheel_buf = Buffer("WheelBuf", capacity=20)
asm = AssemblyStation(
    "BikeAsm",
    recipe={"frame": 1, "wheel": 2},
    output_entity_type="Bike",
    duration=Duration(20),
    schedule=workforce.schedule.id,
)
paint = Workstation(
    "Paint",
    duration=Duration(15),
    queue_capacity=10,
    schedule=workforce.schedule.id,
    failures=[FailureModel.busy_time("nozzle_clog", mtbf=100, mttr=15, maintenance_pool="maint")],
)

m = Model("bike_factory", calendar_anchor=CalendarAnchor("2026-01-05T09:00:00Z", "minute"))
workforce.register(m)
m.pool("maint", capacity=1)
m.add(Source("src_frame", entity_type="frame", interarrival=Duration(30), max_entities=4))
m.add(Source("src_wheel", entity_type="wheel", interarrival=Duration(15), max_entities=8))
m.add(frame_buf.instantiate("bf"))
m.add(wheel_buf.instantiate("bw"))
m.add(asm.instantiate("asm"))
m.add(paint.instantiate("paint"))
m.add(Sink("shipped"))
m.connect("src_frame", "out", "bf", "in")
m.connect("src_wheel", "out", "bw", "in")
m.connect("bf", "out", "asm", "frame")
m.connect("bw", "out", "asm", "wheel")
m.connect("asm", "out", "paint", "in")
m.connect("paint", "out", "shipped", "in")

sim = m.build().run(until=3 * 24 * 60, seed=12)
assert sim.sink_count("shipped") == 4
assert sim.polling_events_count() == 0
```

## Recipe 2: Quality Gate & Dynamic Rerouting

```python
from des_framework import Duration, Model, RuntimeCommand, Sink, Source
from des_manufacturing import QualityGate, Workstation

ws_a = Workstation("LineA", duration=Duration(15), queue_capacity=10)
ws_b = Workstation("LineB", duration=Duration(15), queue_capacity=10)
qg = QualityGate("FinalQC", defect_prob=0.25, inspection_duration=Duration(5))

m = Model("qc_reroute")
m.add(Source("src", entity_type="Part", interarrival=Duration(10), max_entities=8))
m.add(ws_a.instantiate("line_a"))
m.add(ws_b.instantiate("line_b"))
m.add(qg.instantiate("qc"))
m.add(Sink("good"))
m.add(Sink("rework"))
m.connect("src", "out", "line_a", "in")
m.connect("src", "out", "line_b", "in", active=False)
m.connect("line_a", "out", "qc", "in")
m.connect("line_b", "out", "qc", "in")
m.connect("qc", "pass", "good", "in")
m.connect("qc", "rework", "rework", "in")

m.schedule_command(35, RuntimeCommand.disconnect("src", "out", "line_a", "in"))
m.schedule_command(35, RuntimeCommand.connect("src", "out", "line_b", "in"))

sim = m.build().run(until=400, seed=21)
assert (sim.sink_count("good") or 0) + (sim.sink_count("rework") or 0) == 8
assert sim.rejected_commands() == []
assert sim.block_kpis("line_a/proc")["exits"] > 0
assert sim.block_kpis("line_b/proc")["exits"] > 0
```
