# Design

## Context

See [proposal.md](proposal.md) for motivation and scope. `crates/des-manufacturing` established the canonical pattern for domain libraries: a standalone Rust crate depending only on `des-ir`, returning deterministic `CompositeBlueprint`s (and optional `ResourcePoolSpec`/`ScheduleSpec` helpers), exposed to Python via a single JSON-dispatched PyO3 function in `des-py` and wrapped into `CompositeBlueprint.from_ir(...)` on the Python side.

## Goals / Non-Goals

**Goals:**
- Add two minimal, backwards-compatible capabilities to `des-ir`/`des-validator`/`des-core`: zero-polling `Queue.timeout` eviction and attribute-preserving `Splitter`/`Combiner` scatter-gather.
- Deliver `crates/des-software` covering distributed software systems, streaming pipelines, GPU clusters, and two-phase LLM inference serving purely via `CompositeBlueprint` composition.
- Expose `python/des_software/` via `des-py`, catalog all blocks in `des-mcp`, and ship runnable docs in `docs/cookbook/software-and-llm-systems.md`.

**Non-Goals:**
- Packet-level network protocols or hardware-level GPU kernel simulation.
- Breaking changes to existing `ModelIR` JSON files (all new fields use `#[serde(default)]`).

## Decisions

### Decision 1: Zero-Polling `Queue.timeout` via Lazily-Cancelled `SimEvent::QueueTimeout`
- **Choice**: Extend `BlockKind::Queue` with `#[serde(default)] pub timeout: Option<Expr>`. Inside `QueueState`, store a `BTreeMap<EntityId, EventSeq>` (`timeout_events`) plus `exception_pending: VecDeque<Entity>`.
  - On `Queue` entry: if `timeout` is `Some(expr)`, evaluate `dt = as_duration_ticks(&eval_for(...))` and schedule `SimEvent::QueueTimeout { block, entity_id }` at `now + dt` (priority `3`, before `ProcessComplete`).
  - On normal dequeue (`pop_queue_front`): look up `entity.id()` in `timeout_events`, lazily cancel its `EventSeq` on the FEL.
  - On `SimEvent::QueueTimeout { block, entity_id }`: if `entity_id` is still in `q.items`, remove it, record `stats.record_exception()` + `exception_events += 1`, push to `q.exception_pending`, emit `Signal::SpaceAvailable` upstream, and wake the block to push out `exception_output`.
- **Rationale**: Strictly O(log N) per enqueue/dequeue, zero polling timers (`polling_events_count() == 0`), and works identically with FIFO, LIFO, Priority, and SPT queue disciplines.
- **Alternative considered**: Lazy deadline check only on dequeue. Rejected because saturated queues would keep timed-out requests occupying bounded capacity until downstream frees up, skewing queue depth and latency metrics.

### Decision 2: Attribute-Preserving Scatter-Gather on `Splitter` and `Combiner`
- **Choice**:
  - Add `#[serde(default)] pub preserve_attrs: bool` to `SplitterMode::Disassemble`. When `true`, clone `entity.attrs()` onto every emitted child entity.
  - Add `#[serde(default)] pub merge_attrs: bool` to `CombinerMode::Transform`. When `true`, iterate consumed input entities in deterministic `recipe` (`BTreeMap`) key order and copy their attributes into the new transformed entity.
- **Rationale**: Zero overhead when `false` (default, 100% backwards compatible), and unlocks realistic `ApiGateway` scatter-gather RPCs where `request_id`, `tenant`, `auth_ok`, and payload metadata survive fan-out/join.

### Decision 3: Pure Composition for All `crates/des-software` Blueprints
- **Choice**: Mirror `crates/des-manufacturing` in `crates/des-software`:
  - `AppServiceBuilder`: `Queue(timeout?)` -> optional `Seize(thread_pool)` -> `Processor(concurrency, latency, failures, interrupt_policy)` -> `Release` -> `out` + `exception?` + `timeout?`.
  - `LoadBalancerBuilder`: `Queue(routing=RR|ShortestQueue|Weighted|ByEntityAttr|Conditional)` -> `N` backend lanes (`AppService` processors) -> `merge_q` -> `out` (+ optional `exception`).
  - `ApiGatewayBuilder`: optional ingress `Queue(timeout?)` -> optional `RateLimiter` guard -> either direct routing or scatter-gather (`Splitter(preserve_attrs=true)` exposing `call_<branch>` outputs + `Combiner(merge_attrs=true)` exposing `resp_<branch>` inputs -> `out`).
  - `CacheLayerBuilder`: `Processor(lookup_latency, on_complete=[SetEntityAttr("cache_hit", bernoulli(hit_rate))])` -> `Conditional` router to `hit` and `miss` queues.
  - `DatabaseBuilder` & `ReplicatedDatabaseBuilder`: `Seize(conn_pool)` -> `Processor(query_latency)` -> `Release(conn_pool)`; replicated variant splits `entity.attr("is_write") == true` to `primary` and reads via `ShortestQueue`/`RoundRobin` across `R` read replicas.
  - `MessageBrokerBuilder`: bounded `Queue(timeout?)` -> `N` consumer workers -> inspection/retry `Processor` incrementing `retries` -> `Conditional` router (`retries < max_retries` -> retry loop back to queue, else `dlq` output).
  - `RateLimiterBuilder`: bounded admission `Queue` / concurrency guard routing overflow to `rejected` (HTTP 429) vs `accepted`.
  - `CircuitBreakerBuilder`: module-local `consecutive_failures` variable + `in_guard` fast-failing to `open_fallback` when tripped, resetting on success.
  - `StreamProcessorBuilder`: ingestion `Queue(timeout?)` -> `Combiner(Container, batch_size)` -> `Processor(batch_duration, concurrency)` -> `Splitter(Unpack)` -> `out` (losslessly preserving every event's attributes!).
  - `GpuClusterBuilder`: helper creating `(ResourcePoolSpec("gpu_compute"), ResourcePoolSpec("kv_cache"))` + optional `LoadBalancer`-style multi-GPU replica blueprint with GPU OOM/thermal `FailureModel`s.
  - `LlmInferenceEngineBuilder`:
    `in -> ingress_q(timeout?) -> [optional prefix_cache(hit -> decode, miss -> prefill)] -> Seize(kv_cache_pool, units) -> Processor("prefill", duration=prefill_expr, capacity=prefill_concurrency) -> Processor("decode", duration=decode_expr, capacity=max_batch_size) -> Release(kv_cache_pool, units) -> out` (plus optional `timeout` and `exception` ports).
    Separate `prefill` and `decode` `Processor` blocks automatically give per-phase **TTFT (Prefill)** and **Decode** latency/utilization KPIs out of the box!

## Risks / Trade-offs

- **Risk**: `Queue.timeout` firing on the exact same tick a downstream block pulls the entity.
  -> **Mitigation**: Deterministic FEL priority ordering (`ProcessComplete` / downstream pull wakes cleanly; `QueueTimeout` checks if `entity_id` is still in `q.items`, so double-handling is impossible).
- **Risk**: `pyproject.toml` packaging for the new `python/des_software/` package alongside `des_framework` and `des_manufacturing`.
  -> **Mitigation**: Verify `pyproject.toml` package discovery (`python/` source root) includes `des_software` and confirm `import des_software` works after `maturin develop`.
