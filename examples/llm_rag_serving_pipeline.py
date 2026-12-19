"""End-to-End Example 3: LLM RAG Serving & Streaming Telemetry Pipeline.

Models an AI/LLM serving stack using `des_software`:
- Prompt traffic carrying `prompt_tokens` and `output_tokens` attributes.
- `LoadBalancer` fronting a two-phase `LlmInferenceEngine` (Prefill/TTFT ->
  KV-Cache Seize -> Decode/TPOT under continuous batching) with queue timeout
  SLA eviction (`llm_timeout`).
- Multi-GPU `GpuCluster` for guardrail / embedding post-processing.
- Lossless micro-batching `StreamProcessor` aggregating usage telemetry events
  in batches of 4 before sinking to `telemetry_sink`.
"""

from __future__ import annotations

from typing import Any

from des_framework import Duration, Model, Sink, Source, entity
from des_software import (
    GpuCluster,
    LlmInferenceEngine,
    LoadBalancer,
    StreamProcessor,
)


def build_model() -> Model:
    m = Model("llm_rag_serving_pipeline")

    m.add(
        Source(
            "prompt_stream",
            entity_type="PromptRequest",
            interarrival=Duration(25),
            max_entities=10,
            attrs={"prompt_tokens": 20, "output_tokens": 25},
        )
    )
    m.add(
        LoadBalancer(
            "InferenceLb",
            backends=2,
            backend_latency=3,
            backend_concurrency=4,
        ).instantiate("lb")
    )
    m.add(
        LlmInferenceEngine(
            "VllmEngine",
            prefill_duration=entity.attr("prompt_tokens") * 1,
            decode_duration=entity.attr("output_tokens") * 2,
            kv_cache_slots=2,
            prefill_concurrency=1,
            max_batch_size=4,
            request_timeout=45,
        ).instantiate("llm")
    )
    m.add(
        GpuCluster(
            "GuardrailCluster",
            gpu_replicas=2,
            kv_cache_slots=4,
            replica_concurrency=2,
            inference_latency=8,
        ).instantiate("gpu")
    )
    m.add(
        StreamProcessor(
            "UsageTelemetry",
            batch_size=4,
            batch_latency=5,
            concurrency=2,
        ).instantiate("telemetry")
    )
    m.add(Sink("completed"))
    m.add(Sink("llm_timeout"))

    m.connect("prompt_stream", "out", "lb", "in")
    m.connect("lb", "out", "llm", "in")
    m.connect("llm", "out", "gpu", "in")
    m.connect("llm", "timeout", "llm_timeout", "in")
    m.connect("gpu", "out", "telemetry", "in")
    m.connect("telemetry", "out", "completed", "in")
    return m


def run_example(stop_tick: int = 500, seed: int = 7) -> dict[str, Any]:
    sim = build_model().build().run(until=stop_tick, seed=seed)
    return {
        "completed": sim.sink_count("completed") or 0,
        "timed_out": sim.sink_count("llm_timeout") or 0,
        "ttft_avg": sim.block_kpis("llm/prefill")["latency_avg"],
        "decode_avg": sim.block_kpis("llm/decode")["latency_avg"],
        "polling_events": sim.polling_events_count(),
        "kpis": sim.all_kpis(),
    }


if __name__ == "__main__":
    summary = run_example()
    print(
        f"LLM RAG Serving -> completed={summary['completed']}, timed_out={summary['timed_out']}, "
        f"ttft_avg={summary['ttft_avg']}, decode_avg={summary['decode_avg']}, "
        f"polling_events={summary['polling_events']}"
    )
