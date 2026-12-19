# End-to-End DES System Examples

Each script in this directory builds and simulates a complete discrete-event system using `discrete-event-core`, and is automatically executed as an end-to-end test in `tests/python/test_e2e_examples.py`.

| Example | Domain | Key Features Demonstrated |
| --- | --- | --- |
| `ev_battery_takt_factory.py` | Manufacturing | `ParallelStation`, `TaktLine` (`push_through`), PERT `TaskGraph` + geometric access-lock teardown penalty, `EndOfLineReworkBay`, `QualityGate`, `ShiftWorkforce` |
| `ecommerce_checkout_platform.py` | Cloud / Microservices | `RateLimiter` (HTTP 429), `ApiGateway` (queue timeout HTTP 504 + attribute-preserving 3-way scatter-gather RPC), `CacheLayer`, `ReplicatedDatabase`, `MessageBroker` + DLQ |
| `llm_rag_serving_pipeline.py` | AI / LLM & Streaming | `LoadBalancer`, two-phase `LlmInferenceEngine` (Prefill/TTFT → KV-Cache → Decode/TPOT + timeout eviction), `GpuCluster`, lossless micro-batching `StreamProcessor` |
| `hospital_emergency_department.py` | Healthcare / Service Ops | Priority `Queue`, shared `ResourcePool` (`Seize`/`Release`), conditional `Expr` AST durations & routing, `FailureModel`, `RuntimeCommand.set_pool_capacity` |
| `warehouse_fulfillment_logistics.py` | Supply Chain / Logistics | Container kitting (`Combiner`), automated sorter with breakdowns + maintenance pool, lossless `Splitter(unpack)`, dynamic topology rewiring via `RuntimeCommand` |

## Running Individually

```bash
.venv/bin/python examples/ev_battery_takt_factory.py
.venv/bin/python examples/ecommerce_checkout_platform.py
.venv/bin/python examples/llm_rag_serving_pipeline.py
.venv/bin/python examples/hospital_emergency_department.py
.venv/bin/python examples/warehouse_fulfillment_logistics.py
```

## Running as End-to-End Tests

```bash
.venv/bin/pytest tests/python/test_e2e_examples.py
```
