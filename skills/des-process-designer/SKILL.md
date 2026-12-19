---
name: des-process-designer
description: Collaboratively design, formalize, statically validate, simulate, and formally verify any process (manufacturing lines, business workflows, service ops, approval pipelines) against user requirements using des-mcp.
---

# Process Design & Formal Verification Workflow

Use this skill when a user wants to **design, analyze, or validate a process** (manufacturing, logistics, business/approval workflows, support queues, software pipelines, healthcare triage, etc.) and check whether it meets their timing, throughput, capacity, and quality requirements.

## 1. Elicit Process & Requirements

Before building the model, clarify (or explicitly state reasonable assumptions for) these 6 dimensions:
1. **Work items & arrivals**: What enters the process and how often? Choose a consistent integer tick unit (e.g., `1 tick = 1 minute` or `1 second`).
2. **Steps & durations**: What are the steps, their processing times (constant or stochastic `normal`/`triangular`/`exponential`/`uniform`), and parallel capacities?
3. **Shared resources & shifts**: Which roles, teams, or machines are shared across steps (`ResourcePool` + `Seize`/`Release`), and do they follow shift/break `Schedule`s?
4. **Handoffs, branches & exceptions**: Are there approval gates, rework loops, parallel fork/join branches, or equipment failures?
5. **User requirements (SLAs & goals)**:
   - End-to-end timing (`lead_time_avg`, `lead_time_p50`, `lead_time_p95`, `lead_time_max`, `makespan`)
   - Throughput / volume (`exits`, `throughput`)
   - Resource / WIP bounds (`utilization`, `max_wip`, `avg_wip`, `avg_wait_ticks`, `oee`, `yield_rate`)
   - Severity (`must` = hard requirement, `should` = stretch target) and replication rule (`mean`, `all_seeds`, `pass_rate`, `p95`, `worst_case`).
6. **Horizon & warm-up**: Simulation duration (`stop_tick`), steady-state warm-up (`warmup_tick`), and number of seeds (`num_seeds`, e.g. `5`–`10` for stochastic models).

## 2. Choose Domain Building Blocks

Call `des_list_blocks` and `des_get_schema` (`model_ir` and `requirements_spec`) as needed.
- **Manufacturing** (`des-manufacturing` / `des_manufacturing`): `Workstation`, `AssemblyStation`, `Buffer`, `QualityGate`, `ShiftWorkforce`, `ParallelStation`, `TaktLine`, `EndOfLineReworkBay`.
- **General Workflows** (`des-workflow` / `des_workflow`): `HumanTask` (`Queue` → `Seize` → `Processor` → `Release`), `ApprovalGate` (pass/reject rework routing + optional reviewer pool), `BatchStep` (`Combiner` → `Processor` → `Splitter`), `PriorityTriage` (`expedite`/`standard` routing), plus `ParallelForkJoin` (`Splitter` → concurrent branches → `Combiner`).

## 3. Formalize, Validate & Verify Loop

1. **Build `ModelIR` + `RequirementsSpec`**: Express the process in `ModelIR` JSON and every user goal in `RequirementsSpec` JSON.
2. **Static Formal Check**: Call `des_validate_model`. Fix every `DES-E101`–`DES-E303` diagnostic (dangling ports, type/scope errors, unbalanced `Seize`/`Release`, static deadlocks, zero-time cycles) using the returned `hint`.
3. **Verify Requirements**: Call `des_verify_requirements` with `stop_tick`, optional `warmup_tick`, and `num_seeds` (use `>= 5` whenever the model has stochastic distributions or failures).
   - If the user has not given formal targets yet, call `des_diagnose_bottlenecks` to measure baseline lead time, value-add vs. wait vs. blocked time, and top bottlenecks.
4. **Compare Requirements vs. Actuals**: Present a clear scorecard to the user:
   - Overall verdict (`pass` / `fail`) and per-requirement **Target vs. Observed (mean, min–max, p95, seed pass rate, margin)**.
   - End-to-end **lead-time breakdown** (active processing vs. waiting vs. downstream blocking).
   - Ranked **bottlenecks** explaining *why* any requirement failed.
5. **Test Redesigns & Right-Size Resources**:
   - Use `des_parameter_sweep` to automatically find the minimum pool capacity, block capacity, or cycle time that satisfies all `must` requirements.
   - Use `des_compare_scenarios` to compare structural redesigns side-by-side and present exact metric deltas and trade-offs.
6. **Optional Visual Replay**: Call `des_run_simulation` with `viz_output_path` to export a `.desviz.json` bundle, and load both the `.desviz.json` bundle and the `VerificationReport` JSON in `viz-viewer/` for visual replay, pass/fail badges, and bottleneck heat-maps.
