"""Software, streaming, GPU cluster, and LLM inference blueprints backed by Rust `des-software`."""

from __future__ import annotations

import json
from typing import Any

from des_framework import (
    CompositeBlueprint,
    Duration,
    FailureModel,
    InterruptPolicy,
    QueueDiscipline,
    RoutingPolicy,
    _native,
)
from des_framework.blocks import _encode_failures
from des_framework.expr import coerce_expr

__version__ = "0.1.0"


def _dur_ir(value: Any, ctx: str) -> dict[str, Any]:
    if isinstance(value, int) and not isinstance(value, bool):
        return Duration(value).to_ir()
    return coerce_expr(value, ctx).to_ir()


def _build(payload: dict[str, Any]) -> CompositeBlueprint:
    raw = _native.build_software_blueprint_json(json.dumps(payload))
    return CompositeBlueprint.from_ir(json.loads(raw))


def AppService(
    name: str,
    *,
    latency: Any,
    concurrency: int = 1,
    queue_capacity: int | None = None,
    discipline: QueueDiscipline | None = None,
    request_timeout: Any = None,
    thread_pool: str | None = None,
    thread_units: int = 1,
    schedule: str | None = None,
    failures: list[FailureModel] | None = None,
    interrupt_policy: str = InterruptPolicy.ABORT_TO_EXCEPTION,
    exception_port: bool = False,
    entity_type: str | None = None,
) -> CompositeBlueprint:
    """Create a stateless microservice / API server blueprint via Rust ``des-software``."""
    return _build(
        {
            "blueprint_kind": "app_service",
            "name": name,
            "latency": _dur_ir(latency, f"AppService[{name!r}].latency"),
            "concurrency": int(concurrency),
            "queue_capacity": int(queue_capacity) if queue_capacity is not None else None,
            "discipline": (discipline or QueueDiscipline.fifo()).to_ir(),
            "request_timeout": _dur_ir(request_timeout, f"AppService[{name!r}].request_timeout")
            if request_timeout is not None
            else None,
            "thread_pool": thread_pool,
            "thread_units": int(thread_units),
            "schedule": schedule,
            "failures": _encode_failures(failures),
            "interrupt_policy": interrupt_policy,
            "exception_port": bool(exception_port),
            "entity_type": entity_type,
        }
    )


def LoadBalancer(
    name: str,
    *,
    backends: int = 2,
    backend_latency: Any = 10,
    backend_concurrency: int = 1,
    routing: RoutingPolicy | None = None,
    queue_capacity: int | None = None,
    request_timeout: Any = None,
    entity_type: str | None = None,
) -> CompositeBlueprint:
    """Create an L4/L7 load balancer blueprint fanning out across ``backends`` instances."""
    return _build(
        {
            "blueprint_kind": "load_balancer",
            "name": name,
            "backends": int(backends),
            "backend_latency": _dur_ir(backend_latency, f"LoadBalancer[{name!r}].backend_latency"),
            "backend_concurrency": int(backend_concurrency),
            "routing": (routing or RoutingPolicy.shortest_queue()).to_ir(),
            "queue_capacity": int(queue_capacity) if queue_capacity is not None else None,
            "request_timeout": _dur_ir(request_timeout, f"LoadBalancer[{name!r}].request_timeout")
            if request_timeout is not None
            else None,
            "entity_type": entity_type,
        }
    )


def ApiGateway(
    name: str,
    *,
    gateway_latency: Any = 2,
    concurrency: int = 8,
    request_timeout: Any = None,
    scatter_branches: list[str] | None = None,
    output_entity_type: str = "ApiResponse",
    entity_type: str | None = None,
) -> CompositeBlueprint:
    """Create an API Gateway blueprint with optional queue timeout and attribute-preserving scatter-gather."""
    return _build(
        {
            "blueprint_kind": "api_gateway",
            "name": name,
            "gateway_latency": _dur_ir(gateway_latency, f"ApiGateway[{name!r}].gateway_latency"),
            "concurrency": int(concurrency),
            "request_timeout": _dur_ir(request_timeout, f"ApiGateway[{name!r}].request_timeout")
            if request_timeout is not None
            else None,
            "scatter_branches": list(scatter_branches or []),
            "output_entity_type": output_entity_type,
            "entity_type": entity_type,
        }
    )


def RateLimiter(
    name: str,
    *,
    max_in_flight: int = 10,
    check_latency: Any = 1,
    entity_type: str | None = None,
) -> CompositeBlueprint:
    """Create an admission-control rate limiter exposing ``accepted`` and ``rejected`` (HTTP 429)."""
    return _build(
        {
            "blueprint_kind": "rate_limiter",
            "name": name,
            "max_in_flight": int(max_in_flight),
            "check_latency": _dur_ir(check_latency, f"RateLimiter[{name!r}].check_latency"),
            "entity_type": entity_type,
        }
    )


def CircuitBreaker(
    name: str,
    *,
    failure_threshold: int = 3,
    entity_type: str | None = None,
) -> CompositeBlueprint:
    """Create a circuit breaker fast-failing to ``open_fallback`` once failures hit ``failure_threshold``."""
    return _build(
        {
            "blueprint_kind": "circuit_breaker",
            "name": name,
            "failure_threshold": int(failure_threshold),
            "entity_type": entity_type,
        }
    )


def CacheLayer(
    name: str,
    *,
    hit_rate: float = 0.8,
    lookup_latency: Any = 2,
    concurrency: int = 16,
    entity_type: str | None = None,
) -> CompositeBlueprint:
    """Create a cache-aside (Redis/CDN) blueprint exposing ``hit`` and ``miss`` outputs."""
    return _build(
        {
            "blueprint_kind": "cache_layer",
            "name": name,
            "hit_rate": float(hit_rate),
            "lookup_latency": _dur_ir(lookup_latency, f"CacheLayer[{name!r}].lookup_latency"),
            "concurrency": int(concurrency),
            "entity_type": entity_type,
        }
    )


def Database(
    name: str,
    *,
    max_connections: int = 10,
    query_latency: Any = 15,
    io_concurrency: int | None = None,
    request_timeout: Any = None,
    failures: list[FailureModel] | None = None,
    entity_type: str | None = None,
) -> CompositeBlueprint:
    """Create a database blueprint with an encapsulated connection pool and optional query timeout."""
    return _build(
        {
            "blueprint_kind": "database",
            "name": name,
            "max_connections": int(max_connections),
            "query_latency": _dur_ir(query_latency, f"Database[{name!r}].query_latency"),
            "io_concurrency": int(io_concurrency) if io_concurrency is not None else int(max_connections),
            "request_timeout": _dur_ir(request_timeout, f"Database[{name!r}].request_timeout")
            if request_timeout is not None
            else None,
            "failures": _encode_failures(failures),
            "entity_type": entity_type,
        }
    )


def ReplicatedDatabase(
    name: str,
    *,
    replicas: int = 2,
    write_latency: Any = 20,
    read_latency: Any = 8,
    node_concurrency: int = 4,
    entity_type: str | None = None,
) -> CompositeBlueprint:
    """Create a Primary + Read-Replica database splitting writes (``is_write == True``) from reads."""
    return _build(
        {
            "blueprint_kind": "replicated_database",
            "name": name,
            "replicas": int(replicas),
            "write_latency": _dur_ir(write_latency, f"ReplicatedDatabase[{name!r}].write_latency"),
            "read_latency": _dur_ir(read_latency, f"ReplicatedDatabase[{name!r}].read_latency"),
            "node_concurrency": int(node_concurrency),
            "entity_type": entity_type,
        }
    )


def MessageBroker(
    name: str,
    *,
    consumers: int = 2,
    process_latency: Any = 10,
    failure_prob: float = 0.0,
    max_retries: int = 3,
    queue_capacity: int | None = None,
    message_timeout: Any = None,
    entity_type: str | None = None,
) -> CompositeBlueprint:
    """Create a Kafka/SQS-style message broker with consumer group, retries, and Dead-Letter Queue (``dlq``)."""
    return _build(
        {
            "blueprint_kind": "message_broker",
            "name": name,
            "consumers": int(consumers),
            "process_latency": _dur_ir(process_latency, f"MessageBroker[{name!r}].process_latency"),
            "failure_prob": float(failure_prob),
            "max_retries": int(max_retries),
            "queue_capacity": int(queue_capacity) if queue_capacity is not None else None,
            "message_timeout": _dur_ir(message_timeout, f"MessageBroker[{name!r}].message_timeout")
            if message_timeout is not None
            else None,
            "entity_type": entity_type,
        }
    )


def StreamProcessor(
    name: str,
    *,
    batch_size: int = 4,
    batch_latency: Any = 10,
    concurrency: int = 1,
    queue_capacity: int | None = None,
    event_timeout: Any = None,
    entity_type: str | None = None,
) -> CompositeBlueprint:
    """Create a micro-batching stream processor preserving event attributes losslessly."""
    return _build(
        {
            "blueprint_kind": "stream_processor",
            "name": name,
            "batch_size": int(batch_size),
            "batch_latency": _dur_ir(batch_latency, f"StreamProcessor[{name!r}].batch_latency"),
            "concurrency": int(concurrency),
            "queue_capacity": int(queue_capacity) if queue_capacity is not None else None,
            "event_timeout": _dur_ir(event_timeout, f"StreamProcessor[{name!r}].event_timeout")
            if event_timeout is not None
            else None,
            "entity_type": entity_type,
        }
    )


def GpuCluster(
    name: str,
    *,
    gpu_replicas: int = 2,
    kv_cache_slots: int = 8,
    replica_concurrency: int = 4,
    inference_latency: Any = 20,
    routing: RoutingPolicy | None = None,
    request_timeout: Any = None,
    failures: list[FailureModel] | None = None,
    entity_type: str | None = None,
) -> CompositeBlueprint:
    """Create a multi-GPU serving cluster with encapsulated KV-cache pool and GPU replicas."""
    return _build(
        {
            "blueprint_kind": "gpu_cluster",
            "name": name,
            "gpu_replicas": int(gpu_replicas),
            "kv_cache_slots": int(kv_cache_slots),
            "replica_concurrency": int(replica_concurrency),
            "inference_latency": _dur_ir(inference_latency, f"GpuCluster[{name!r}].inference_latency"),
            "routing": (routing or RoutingPolicy.shortest_queue()).to_ir(),
            "request_timeout": _dur_ir(request_timeout, f"GpuCluster[{name!r}].request_timeout")
            if request_timeout is not None
            else None,
            "failures": _encode_failures(failures),
            "entity_type": entity_type,
        }
    )


def LlmInferenceEngine(
    name: str,
    *,
    prefill_duration: Any,
    decode_duration: Any,
    kv_cache_slots: int = 4,
    prefill_concurrency: int = 1,
    max_batch_size: int = 8,
    prefix_cache_hit_rate: float | None = None,
    request_timeout: Any = None,
    failures: list[FailureModel] | None = None,
    entity_type: str | None = None,
) -> CompositeBlueprint:
    """Create a two-phase LLM inference engine (Prefill/TTFT -> KV-Cache -> Decode/TPOT)."""
    return _build(
        {
            "blueprint_kind": "llm_inference_engine",
            "name": name,
            "prefill_duration": _dur_ir(prefill_duration, f"LlmInferenceEngine[{name!r}].prefill_duration"),
            "decode_duration": _dur_ir(decode_duration, f"LlmInferenceEngine[{name!r}].decode_duration"),
            "kv_cache_slots": int(kv_cache_slots),
            "prefill_concurrency": int(prefill_concurrency),
            "max_batch_size": int(max_batch_size),
            "prefix_cache_hit_rate": float(prefix_cache_hit_rate)
            if prefix_cache_hit_rate is not None
            else None,
            "request_timeout": _dur_ir(request_timeout, f"LlmInferenceEngine[{name!r}].request_timeout")
            if request_timeout is not None
            else None,
            "failures": _encode_failures(failures),
            "entity_type": entity_type,
        }
    )


__all__ = [
    "__version__",
    "ApiGateway",
    "AppService",
    "CacheLayer",
    "CircuitBreaker",
    "Database",
    "GpuCluster",
    "LlmInferenceEngine",
    "LoadBalancer",
    "MessageBroker",
    "RateLimiter",
    "ReplicatedDatabase",
    "StreamProcessor",
]
