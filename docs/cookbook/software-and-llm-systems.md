# Software, Streaming, GPU Cluster & LLM Inference Cookbook

Copy-pasteable, zero-polling recipes built strictly from `des_software` blueprints (`ApiGateway`, `AppService`, `LoadBalancer`, `RateLimiter`, `CircuitBreaker`, `CacheLayer`, `Database`, `ReplicatedDatabase`, `MessageBroker`, `StreamProcessor`, `GpuCluster`, `LlmInferenceEngine`).

## Recipe 1: API Gateway with Ingress Timeout, Scatter-Gather RPC & Replicated Database

Fans out each authenticated HTTP request in parallel to `auth` and `pricing` services while preserving `request_id` and merging both responses before hitting a cache-aside layer and primary/read-replica database.

```python
from des_framework import Duration, Effect, Model, Processor, Sink, Source
from des_software import ApiGateway, CacheLayer, RateLimiter, ReplicatedDatabase

m = Model("api_gateway_scatter_gather")
m.add(
    Source(
        "clients",
        entity_type="HttpRequest",
        interarrival=Duration(10),
        max_entities=6,
        attrs={"request_id": 101, "is_write": False},
    )
)
m.add(RateLimiter("IngressRL", max_in_flight=8).instantiate("rl"))
m.add(
    ApiGateway(
        "EdgeGw",
        gateway_latency=2,
        concurrency=4,
        request_timeout=50,
        scatter_branches=["auth", "pricing"],
        output_entity_type="AggregatedResponse",
    ).instantiate("gw")
)
m.add(Processor("auth_svc", duration=Duration(5), capacity=4, on_complete=[Effect.set_entity_attr("auth_ok", True)]))
m.add(Processor("pricing_svc", duration=Duration(8), capacity=4, on_complete=[Effect.set_entity_attr("price", 49)]))
m.add(CacheLayer("Redis", hit_rate=0.5, lookup_latency=2).instantiate("cache"))
m.add(ReplicatedDatabase("OrdersDB", replicas=2, write_latency=20, read_latency=6).instantiate("db"))
m.add(Sink("http_200"))
m.add(Sink("http_429"))
m.add(Sink("http_504"))

m.connect("clients", "out", "rl", "in")
m.connect("rl", "accepted", "gw", "in")
m.connect("rl", "rejected", "http_429", "in")
m.connect("gw", "timeout", "http_504", "in")
m.connect("gw", "call_auth", "auth_svc", "in")
m.connect("gw", "call_pricing", "pricing_svc", "in")
m.connect("auth_svc", "out", "gw", "resp_auth")
m.connect("pricing_svc", "out", "gw", "resp_pricing")
m.connect("gw", "out", "cache", "in")
m.connect("cache", "hit", "http_200", "in")
m.connect("cache", "miss", "db", "in")
m.connect("db", "out", "http_200", "in")

sim = m.build().run(until=300, seed=42)
assert sim.sink_count("http_200") == 6
assert sim.sink_count("http_504") == 0
assert sim.polling_events_count() == 0
```

## Recipe 2: Streaming Micro-Batch Pipeline & Message Broker with Dead-Letter Queue

Micro-batches telemetry events into windows of 4 without losing per-event attributes, then dispatches processed records through a Kafka-style `MessageBroker` with bounded retries and a Dead-Letter Queue (`dlq`).

```python
from des_framework import Duration, Model, Sink, Source
from des_software import MessageBroker, StreamProcessor

m = Model("streaming_and_broker")
m.add(
    Source(
        "telemetry",
        entity_type="TelemetryEvent",
        interarrival=Duration(2),
        max_entities=12,
        attrs={"partition": 1, "retries": 0},
    )
)
m.add(
    StreamProcessor(
        "FlinkWindow",
        batch_size=4,
        batch_latency=10,
        concurrency=2,
        event_timeout=100,
    ).instantiate("stream")
)
m.add(
    MessageBroker(
        "KafkaConsumer",
        consumers=2,
        process_latency=5,
        failure_prob=0.0,
        max_retries=3,
    ).instantiate("broker")
)
m.add(Sink("processed"))
m.add(Sink("dlq"))

m.connect("telemetry", "out", "stream", "in")
m.connect("stream", "out", "broker", "in")
m.connect("broker", "out", "processed", "in")
m.connect("broker", "dlq", "dlq", "in")

sim = m.build().run(until=200, seed=7)
assert sim.sink_count("processed") == 12
assert sim.sink_count("dlq") == 0
assert sim.polling_events_count() == 0
```

## Recipe 3: Two-Phase LLM Inference Engine (TTFT / KV-Cache / Decode) & GPU Cluster

Models an LLM serving node where each prompt incurs `Prefill` (TTFT proportional to `prompt_tokens`), holds a KV-cache slot across `Decode` (TPOT proportional to `output_tokens` under continuous batching), evicts requests that wait longer than `request_timeout`, and routes completed generations through a multi-GPU post-processing cluster.

```python
from des_framework import Duration, Model, Sink, Source, entity
from des_software import GpuCluster, LlmInferenceEngine

m = Model("llm_serving_stack")
m.add(
    Source(
        "prompts",
        entity_type="Prompt",
        interarrival=Duration(500),
        max_entities=2,
        batch_size=2,
        attrs={"prompt_tokens": 20, "output_tokens": 30},
    )
)
m.add(
    LlmInferenceEngine(
        "VllmNode",
        prefill_duration=entity.attr("prompt_tokens") * 1,
        decode_duration=entity.attr("output_tokens") * 2,
        kv_cache_slots=1,
        prefill_concurrency=1,
        max_batch_size=4,
        request_timeout=30,
    ).instantiate("llm")
)
m.add(
    GpuCluster(
        "H100Cluster",
        gpu_replicas=2,
        kv_cache_slots=4,
        inference_latency=15,
    ).instantiate("gpu")
)
m.add(Sink("completed"))
m.add(Sink("timed_out"))

m.connect("prompts", "out", "llm", "in")
m.connect("llm", "out", "gpu", "in")
m.connect("llm", "timeout", "timed_out", "in")
m.connect("gpu", "out", "completed", "in")

sim = m.build().run(until=200, seed=1)
assert sim.sink_count("completed") == 1
assert sim.sink_count("timed_out") == 1
assert sim.block_kpis("llm/prefill")["latency_avg"] == 20.0
assert sim.block_kpis("llm/decode")["latency_avg"] == 60.0
assert sim.polling_events_count() == 0
```
