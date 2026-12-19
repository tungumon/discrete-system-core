"""End-to-End Example 7: FinTech Real-Time Payment Clearing & Resilience.

Models a fault-tolerant payment clearing pipeline using `des_software`:
- `CircuitBreaker` protecting downstream rails (fast-failing to `open_fallback`
  when `trip_failure` reaches threshold).
- `AppService` (fraud + compliance validator) backed by a shared `worker_threads`
  `ResourcePool` with ingress queue timeout (`validator_timeout`).
- `Database` (ACID ledger) with bounded connection pool and query timeout
  (`ledger_timeout`).
- `MessageBroker` (settlement event bus) with bounded retries and Dead-Letter Queue.
"""

from __future__ import annotations

from typing import Any

from des_framework import Duration, Model, Sink, Source
from des_software import AppService, CircuitBreaker, Database, MessageBroker


def build_model() -> Model:
    m = Model("fintech_payment_clearing")
    m.pool("worker_threads", capacity=3)

    m.add(
        Source(
            "payments",
            entity_type="PaymentTx",
            interarrival=Duration(8),
            max_entities=12,
            attrs={"amount_cents": 25000, "trip_failure": False, "retries": 0},
        )
    )
    m.add(CircuitBreaker("RailBreaker", failure_threshold=3).instantiate("cb"))
    m.add(
        AppService(
            "FraudValidator",
            latency=10,
            concurrency=3,
            request_timeout=40,
            thread_pool="worker_threads",
            thread_units=1,
        ).instantiate("validator")
    )
    m.add(
        Database(
            "LedgerDb",
            max_connections=2,
            query_latency=12,
            request_timeout=60,
        ).instantiate("ledger")
    )
    m.add(
        MessageBroker(
            "SettlementBus",
            consumers=2,
            process_latency=5,
            failure_prob=0.15,
            max_retries=2,
        ).instantiate("settlement")
    )

    m.add(Sink("settled"))
    m.add(Sink("fallback_queue"))
    m.add(Sink("timed_out"))
    m.add(Sink("dlq"))

    m.connect("payments", "out", "cb", "in")
    m.connect("cb", "out", "validator", "in")
    m.connect("cb", "open_fallback", "fallback_queue", "in")
    m.connect("validator", "out", "ledger", "in")
    m.connect("validator", "timeout", "timed_out", "in")
    m.connect("ledger", "out", "settlement", "in")
    m.connect("ledger", "timeout", "timed_out", "in")
    m.connect("settlement", "out", "settled", "in")
    m.connect("settlement", "dlq", "dlq", "in")
    return m


def run_example(stop_tick: int = 350, seed: int = 55) -> dict[str, Any]:
    sim = build_model().build().run(until=stop_tick, seed=seed)
    return {
        "settled": sim.sink_count("settled") or 0,
        "fallback": sim.sink_count("fallback_queue") or 0,
        "timed_out": sim.sink_count("timed_out") or 0,
        "dlq": sim.sink_count("dlq") or 0,
        "polling_events": sim.polling_events_count(),
        "kpis": sim.all_kpis(),
    }


if __name__ == "__main__":
    summary = run_example()
    print(
        f"FinTech Payment Clearing -> settled={summary['settled']}, "
        f"fallback={summary['fallback']}, timed_out={summary['timed_out']}, "
        f"dlq={summary['dlq']}, polling_events={summary['polling_events']}"
    )
