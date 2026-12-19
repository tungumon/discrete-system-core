"""End-to-End Example 2: High-Traffic E-Commerce Checkout Platform.

Models a distributed cloud microservice architecture using `des_software`:
- Ingress `RateLimiter` shedding excess traffic to HTTP 429 (`http_429`).
- `ApiGateway` with ingress queue timeout (HTTP 504 -> `http_504`) and
  attribute-preserving scatter-gather RPC fan-out across 3 downstream
  microservices (`auth_svc`, `inventory_svc`, `pricing_svc`).
- `CacheLayer` (Redis cache-aside) routing cache misses to a `ReplicatedDatabase`
  (Primary + 2 Read Replicas splitting writes from reads).
- Asynchronous `MessageBroker` with bounded retries and Dead-Letter Queue (`dlq`).
"""

from __future__ import annotations

from typing import Any

from des_framework import Duration, Effect, Model, Processor, Sink, Source
from des_software import (
    ApiGateway,
    CacheLayer,
    MessageBroker,
    RateLimiter,
    ReplicatedDatabase,
)


def build_model() -> Model:
    m = Model("ecommerce_checkout_platform")

    m.add(
        Source(
            "checkout_traffic",
            entity_type="CheckoutRequest",
            interarrival=Duration(5),
            max_entities=12,
            attrs={"order_id": 1001, "is_write": True, "retries": 0},
        )
    )
    m.add(RateLimiter("EdgeRateLimiter", max_in_flight=10, check_latency=1).instantiate("rl"))
    m.add(
        ApiGateway(
            "CheckoutGateway",
            gateway_latency=2,
            concurrency=6,
            request_timeout=40,
            scatter_branches=["auth", "inventory", "pricing"],
            output_entity_type="EnrichedCheckout",
        ).instantiate("gw")
    )
    m.add(
        Processor(
            "auth_svc",
            duration=Duration(4),
            capacity=6,
            on_complete=[Effect.set_entity_attr("auth_verified", True)],
        )
    )
    m.add(
        Processor(
            "inventory_svc",
            duration=Duration(6),
            capacity=6,
            on_complete=[Effect.set_entity_attr("stock_reserved", True)],
        )
    )
    m.add(
        Processor(
            "pricing_svc",
            duration=Duration(5),
            capacity=6,
            on_complete=[Effect.set_entity_attr("total_cents", 4999)],
        )
    )
    m.add(CacheLayer("RedisCache", hit_rate=0.25, lookup_latency=2, concurrency=8).instantiate("cache"))
    m.add(
        ReplicatedDatabase(
            "OrdersDb",
            replicas=2,
            write_latency=12,
            read_latency=4,
            node_concurrency=4,
        ).instantiate("db")
    )
    m.add(
        MessageBroker(
            "FulfillmentKafka",
            consumers=2,
            process_latency=6,
            failure_prob=0.1,
            max_retries=2,
        ).instantiate("broker")
    )

    m.add(Sink("http_200"))
    m.add(Sink("http_429"))
    m.add(Sink("http_504"))
    m.add(Sink("dlq"))

    m.connect("checkout_traffic", "out", "rl", "in")
    m.connect("rl", "accepted", "gw", "in")
    m.connect("rl", "rejected", "http_429", "in")
    m.connect("gw", "timeout", "http_504", "in")
    m.connect("gw", "call_auth", "auth_svc", "in")
    m.connect("gw", "call_inventory", "inventory_svc", "in")
    m.connect("gw", "call_pricing", "pricing_svc", "in")
    m.connect("auth_svc", "out", "gw", "resp_auth")
    m.connect("inventory_svc", "out", "gw", "resp_inventory")
    m.connect("pricing_svc", "out", "gw", "resp_pricing")
    m.connect("gw", "out", "cache", "in")
    m.connect("cache", "hit", "broker", "in")
    m.connect("cache", "miss", "db", "in")
    m.connect("db", "out", "broker", "in")
    m.connect("broker", "out", "http_200", "in")
    m.connect("broker", "dlq", "dlq", "in")
    return m


def run_example(stop_tick: int = 300, seed: int = 11) -> dict[str, Any]:
    sim = build_model().build().run(until=stop_tick, seed=seed)
    return {
        "http_200": sim.sink_count("http_200") or 0,
        "http_429": sim.sink_count("http_429") or 0,
        "http_504": sim.sink_count("http_504") or 0,
        "dlq": sim.sink_count("dlq") or 0,
        "polling_events": sim.polling_events_count(),
        "kpis": sim.all_kpis(),
    }


if __name__ == "__main__":
    summary = run_example()
    print(
        f"E-Commerce Checkout -> 200={summary['http_200']}, 429={summary['http_429']}, "
        f"504={summary['http_504']}, dlq={summary['dlq']}, "
        f"polling_events={summary['polling_events']}"
    )
