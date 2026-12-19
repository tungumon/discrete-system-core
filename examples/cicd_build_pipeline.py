"""End-to-End Example 10: CI/CD Build Pipeline with Parallel Fan-Out / Fan-In.

Models a continuous-integration pipeline using core `des_framework` blocks:
- Commits fan out via `Splitter(mode="disassemble", preserve_attrs=True)` into
  parallel `unit_tests` and `lint` jobs, each carrying the commit metadata.
- Jobs rejoin at `Combiner(mode="transform", merge_attrs=True)` producing a single
  `BuildArtifact` that carries both job results.
- A shared `build_runners` `ResourcePool` (`Seize`/`Release`) limits concurrency
  and a `Processor` deploy stage computes duration from merged attributes.
"""

from __future__ import annotations

from typing import Any

from des_framework import (
    Combiner,
    Duration,
    Effect,
    Model,
    Processor,
    Release,
    Seize,
    Sink,
    Source,
    Splitter,
    entity,
)


def build_model() -> Model:
    m = Model("cicd_build_pipeline")
    m.pool("build_runners", capacity=2)

    m.add(
        Source(
            "commits",
            entity_type="Commit",
            interarrival=Duration(10),
            max_entities=6,
            attrs={"commit_id": 7, "deploy_cost": 4},
        )
    )
    m.add(Seize("seize_runner", pool="build_runners", units=1))
    m.add(
        Splitter(
            "fan_out",
            mode="disassemble",
            outputs=[
                {"port": "tests", "entity_type": "TestJob", "count": 1},
                {"port": "lint", "entity_type": "LintJob", "count": 1},
            ],
            preserve_attrs=True,
        )
    )
    m.add(
        Processor(
            "unit_tests",
            capacity=2,
            duration=Duration(15),
            on_complete=[Effect.set_entity_attr("tests_passed", 1)],
        )
    )
    m.add(
        Processor(
            "lint",
            capacity=2,
            duration=Duration(5),
            on_complete=[Effect.set_entity_attr("lint_passed", 1)],
        )
    )
    m.add(
        Combiner(
            "fan_in",
            mode="transform",
            recipe={"tests": 1, "lint": 1},
            output_entity_type="BuildArtifact",
            merge_attrs=True,
        )
    )
    m.add(
        Processor(
            "deploy",
            capacity=1,
            duration=entity.attr("deploy_cost") + entity.attr("tests_passed") + entity.attr("lint_passed"),
        )
    )
    m.add(Release("release_runner", pool="build_runners", units=1))
    m.add(Sink("deployed"))

    m.connect("commits", "out", "seize_runner", "in")
    m.connect("seize_runner", "out", "fan_out", "in")
    m.connect("fan_out", "tests", "unit_tests", "in")
    m.connect("fan_out", "lint", "lint", "in")
    m.connect("unit_tests", "out", "fan_in", "tests")
    m.connect("lint", "out", "fan_in", "lint")
    m.connect("fan_in", "out", "deploy", "in")
    m.connect("deploy", "out", "release_runner", "in")
    m.connect("release_runner", "out", "deployed", "in")
    return m


def run_example(stop_tick: int = 300, seed: int = 3) -> dict[str, Any]:
    sim = build_model().build().run(until=stop_tick, seed=seed)
    return {
        "deployed": sim.sink_count("deployed") or 0,
        "deploy_latency": sim.block_kpis("deploy")["latency_avg"],
        "polling_events": sim.polling_events_count(),
        "kpis": sim.all_kpis(),
    }


if __name__ == "__main__":
    summary = run_example()
    print(
        f"CI/CD Pipeline -> deployed={summary['deployed']}, "
        f"deploy_latency={summary['deploy_latency']}, polling_events={summary['polling_events']}"
    )
