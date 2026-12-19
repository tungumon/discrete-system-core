"""Unit and end-to-end tests for Queue timeout, attribute-preserving scatter-gather, and `des_software`."""

from __future__ import annotations

import pytest

from des_framework import (
    Combiner,
    Duration,
    Effect,
    Model,
    Processor,
    Queue,
    Sink,
    Source,
    Splitter,
    entity,
)
from des_software import (
    ApiGateway,
    AppService,
    CacheLayer,
    CircuitBreaker,
    Database,
    GpuCluster,
    LlmInferenceEngine,
    LoadBalancer,
    MessageBroker,
    RateLimiter,
    ReplicatedDatabase,
    StreamProcessor,
)


def test_python_queue_timeout_evicts_waiting_request():
    m = Model("py_queue_timeout")
    m.add(Source("src", entity_type="Req", interarrival=Duration(100), max_entities=2, batch_size=2))
    m.add(Queue("q", timeout=Duration(30)))
    m.add(Processor("proc", duration=Duration(80), capacity=1))
    m.add(Sink("ok"))
    m.add(Sink("timed_out"))

    m.connect("src", "out", "q", "in")
    m.connect("q", "out", "proc", "in")
    m.connect("q", "timeout", "timed_out", "in")
    m.connect("proc", "out", "ok", "in")

    sim = m.build().run(until=200, seed=1)

    assert sim.polling_events_count() == 0
    assert sim.sink_count("ok") == 1
    assert sim.sink_count("timed_out") == 1
    assert sim.block_kpis("q")["exceptions"] == 1


def test_python_scatter_gather_preserves_and_merges_attributes():
    m = Model("py_scatter_gather")
    m.add(
        Source(
            "src",
            entity_type="Req",
            interarrival=Duration(50),
            max_entities=1,
            attrs={"trace_id": 42},
        )
    )
    m.add(
        Splitter(
            "fanout",
            mode="disassemble",
            outputs=[
                {"port": "a", "entity_type": "SubReqA", "count": 1},
                {"port": "b", "entity_type": "SubReqB", "count": 1},
            ],
            preserve_attrs=True,
        )
    )
    m.add(Processor("svc_a", duration=Duration(5), on_complete=[Effect.set_entity_attr("from_a", 10)]))
    m.add(Processor("svc_b", duration=Duration(12), on_complete=[Effect.set_entity_attr("from_b", 20)]))
    m.add(
        Combiner(
            "join",
            mode="transform",
            recipe={"a": 1, "b": 1},
            output_entity_type="Resp",
            merge_attrs=True,
        )
    )
    m.add(
        Processor(
            "check",
            duration=entity.attr("trace_id") + entity.attr("from_a") + entity.attr("from_b"),
        )
    )
    m.add(Sink("sink"))

    m.connect("src", "out", "fanout", "in")
    m.connect("fanout", "a", "svc_a", "in")
    m.connect("fanout", "b", "svc_b", "in")
    m.connect("svc_a", "out", "join", "a")
    m.connect("svc_b", "out", "join", "b")
    m.connect("join", "out", "check", "in")
    m.connect("check", "out", "sink", "in")

    sim = m.build().run(until=200, seed=1)

    assert sim.sink_count("sink") == 1
    # trace_id(42) + from_a(10) + from_b(20) = 72
    assert sim.block_kpis("check")["latency_avg"] == pytest.approx(72.0)


def test_des_software_core_web_stack():
    m = Model("py_web_stack")
    m.add(
        Source(
            "src",
            entity_type="HttpReq",
            interarrival=Duration(10),
            max_entities=4,
            attrs={"is_write": False, "trip_failure": False},
        )
    )
    m.add(RateLimiter("RateLim", max_in_flight=4).instantiate("rl"))
    m.add(CircuitBreaker("Cb", failure_threshold=2).instantiate("cb"))
    m.add(LoadBalancer("Lb", backends=2, backend_latency=10).instantiate("lb"))
    m.add(CacheLayer("Redis", hit_rate=1.0, lookup_latency=2).instantiate("cache"))
    m.add(AppService("App", latency=15, concurrency=2, request_timeout=100).instantiate("app"))
    m.add(Database("PgDb", max_connections=2, query_latency=20, request_timeout=100).instantiate("db"))
    m.add(ReplicatedDatabase("RepDb", replicas=2, write_latency=25, read_latency=8).instantiate("rdb"))
    m.add(Sink("sink"))

    m.connect("src", "out", "rl", "in")
    m.connect("rl", "accepted", "cb", "in")
    m.connect("cb", "out", "lb", "in")
    m.connect("lb", "out", "cache", "in")
    m.connect("cache", "hit", "app", "in")
    m.connect("app", "out", "db", "in")
    m.connect("db", "out", "rdb", "in")
    m.connect("rdb", "out", "sink", "in")

    sim = m.build().run(until=300, seed=1)

    assert sim.polling_events_count() == 0
    assert sim.sink_count("sink") == 4


def test_des_software_api_gateway_scatter_gather_and_message_broker_dlq():
    m = Model("py_gw_and_broker")
    m.add(
        Source(
            "src",
            entity_type="Req",
            interarrival=Duration(50),
            max_entities=1,
            attrs={"request_id": 99, "retries": 0},
        )
    )
    m.add(
        ApiGateway(
            "ApiGw",
            gateway_latency=2,
            request_timeout=50,
            scatter_branches=["auth", "pricing"],
            output_entity_type="GatewayResp",
        ).instantiate("gw")
    )
    m.add(Processor("auth_svc", duration=Duration(5), on_complete=[Effect.set_entity_attr("auth_ok", True)]))
    m.add(Processor("price_svc", duration=Duration(8), on_complete=[Effect.set_entity_attr("price", 55)]))
    m.add(
        MessageBroker("Kafka", consumers=1, process_latency=5, failure_prob=1.0, max_retries=2).instantiate(
            "broker"
        )
    )
    m.add(Sink("ok_sink"))
    m.add(Sink("dlq_sink"))

    m.connect("src", "out", "gw", "in")
    m.connect("gw", "call_auth", "auth_svc", "in")
    m.connect("gw", "call_pricing", "price_svc", "in")
    m.connect("auth_svc", "out", "gw", "resp_auth")
    m.connect("price_svc", "out", "gw", "resp_pricing")
    m.connect("gw", "out", "broker", "in")
    m.connect("broker", "out", "ok_sink", "in")
    m.connect("broker", "dlq", "dlq_sink", "in")

    sim = m.build().run(until=200, seed=7)

    assert sim.sink_count("ok_sink") == 0
    assert sim.sink_count("dlq_sink") == 1


def test_des_software_stream_processor_microbatch():
    m = Model("py_stream")
    m.add(
        Source(
            "src",
            entity_type="Event",
            interarrival=Duration(2),
            max_entities=8,
            attrs={"partition": 3},
        )
    )
    m.add(
        StreamProcessor("FlinkJob", batch_size=4, batch_latency=10, concurrency=2, event_timeout=100).instantiate(
            "stream"
        )
    )
    m.add(Sink("sink"))

    m.connect("src", "out", "stream", "in")
    m.connect("stream", "out", "sink", "in")

    sim = m.build().run(until=100, seed=1)

    assert sim.sink_count("sink") == 8


def test_des_software_llm_inference_and_gpu_cluster():
    m = Model("py_llm_serving")
    m.add(
        Source(
            "src",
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
            request_timeout=100,
        ).instantiate("gpu")
    )
    m.add(Sink("ok_sink"))
    m.add(Sink("timeout_sink"))

    m.connect("src", "out", "llm", "in")
    m.connect("llm", "out", "gpu", "in")
    m.connect("llm", "timeout", "timeout_sink", "in")
    m.connect("gpu", "out", "ok_sink", "in")

    sim = m.build().run(until=200, seed=1)

    assert sim.polling_events_count() == 0
    assert sim.sink_count("ok_sink") == 1
    assert sim.sink_count("timeout_sink") == 1
    assert sim.block_kpis("llm/prefill")["latency_avg"] == pytest.approx(20.0)
    assert sim.block_kpis("llm/decode")["latency_avg"] == pytest.approx(60.0)


def test_des_software_llm_prefix_cache_bypass():
    m = Model("py_llm_prefix_cache")
    m.add(
        Source(
            "src",
            entity_type="Prompt",
            interarrival=Duration(50),
            max_entities=2,
            attrs={"prompt_tokens": 100, "output_tokens": 10},
        )
    )
    m.add(
        LlmInferenceEngine(
            "CachedVllm",
            prefill_duration=entity.attr("prompt_tokens") * 1,
            decode_duration=entity.attr("output_tokens") * 2,
            kv_cache_slots=2,
            prefix_cache_hit_rate=1.0,
        ).instantiate("llm")
    )
    m.add(Sink("sink"))

    m.connect("src", "out", "llm", "in")
    m.connect("llm", "out", "sink", "in")

    sim = m.build().run(until=200, seed=1)

    assert sim.sink_count("sink") == 2
    assert sim.block_kpis("llm/prefill")["exits"] == 0
    assert sim.block_kpis("llm/decode")["exits"] == 2
    assert sim.block_kpis("llm/decode")["latency_avg"] == pytest.approx(20.0)
