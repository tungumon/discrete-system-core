# Tasks

## 1. Core Extensions: Queue Timeouts & Attribute-Preserving Scatter-Gather

- [x] 1.1 Write failing `des-ir` roundtrip tests for `BlockKind::Queue { timeout: Option<Expr> }`, `SplitterMode::Disassemble { preserve_attrs: bool }`, and `CombinerMode::Transform { merge_attrs: bool }` (verifying `#[serde(default)]` backwards compatibility), implement the IR fields, and regenerate `docs/schema/model-ir.schema.json`; verify via `cargo test -p des-ir`.
- [x] 1.2 Write failing `des-validator` tests rejecting `Queue.timeout` with invalid/negative duration `Expr` or missing `is_exception` output port, then implement the stage-2 validation rules; verify via `cargo test -p des-validator`.
- [x] 1.3 Write failing `des-core` tests for zero-polling `Queue` timeout eviction (`SimEvent::QueueTimeout`, lazy cancellation on normal dequeue, `polling_events_count() == 0`, exception counter & output routing) and attribute-preserving `Splitter::Disassemble` + `Combiner::Transform` scatter-gather, then implement in `crates/des-core`; verify via `cargo test -p des-core`.

## 2. Canonical Rust `crates/des-software` Crate — Core Distributed Systems

- [x] 2.1 Scaffold `crates/des-software` in root `Cargo.toml` with `#![deny(clippy::unwrap_used, clippy::expect_used)]` and implement TDD unit + simulation tests for `AppServiceBuilder`, `LoadBalancerBuilder`, `CacheLayerBuilder`, `RateLimiterBuilder`, and `CircuitBreakerBuilder`; verify via `cargo test -p des-software`.
- [x] 2.2 Implement TDD unit + simulation tests for `ApiGatewayBuilder` (ingress queue timeout + attribute-preserving scatter-gather RPC fan-out/join), `DatabaseBuilder`, `ReplicatedDatabaseBuilder` (read/write split to primary + `R` replicas), and `MessageBrokerBuilder` (consumer group + bounded retries + DLQ); verify via `cargo test -p des-software`.

## 3. Streaming, GPU Cluster & Two-Phase LLM Inference Blueprints

- [x] 3.1 Implement TDD unit + simulation tests for `StreamProcessorBuilder` (micro-batching with `Combiner(Container)` -> `Processor` -> `Splitter(Unpack)` preserving event attributes and optional ingestion timeout); verify via `cargo test -p des-software`.
- [x] 3.2 Implement TDD unit + simulation tests for `GpuClusterBuilder` (GPU compute + KV-cache `ResourcePool`s, multi-GPU replicas, OOM/thermal failures) and `LlmInferenceEngineBuilder` (two-phase Prefill/TTFT -> KV-Cache Seize -> Decode/TPOT driven by `prompt_tokens`/`output_tokens` `Expr`s, optional prefix cache, continuous batching concurrency, and queue timeout eviction); verify via `cargo test -p des-software`.

## 4. Python SDK (`des_software`), MCP Catalog & Cookbook

- [x] 4.1 Expose `Queue(timeout=...)`, `Splitter(preserve_attrs=...)`, `Combiner(merge_attrs=...)` in `python/des_framework/blocks.py`, expose `build_software_blueprint_json` in `crates/des-py`, and create `python/des_software/` wrapping all Rust `des-software` builders with Python unit & end-to-end tests in `tests/python/test_software.py`; verify via `VIRTUAL_ENV=.venv .venv/bin/maturin develop && .venv/bin/pytest`.
- [x] 4.2 Update `crates/des-mcp` (`des_list_blocks`) to publish the `software_library` catalog (including `ApiGateway`, `StreamProcessor`, `GpuCluster`, `LlmInferenceEngine`), and write runnable examples in `docs/cookbook/software-and-llm-systems.md` verified by `tests/python/test_docs_examples.py`; verify via `cargo test -p des-mcp && .venv/bin/pytest tests/python/test_docs_examples.py`.

## 5. Full Workspace Verification & Coverage

- [x] 5.1 Run `cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` and `.venv/bin/pytest --cov=python/des_framework --cov=python/des_manufacturing --cov=python/des_software`, verifying all tests pass, zero `.unwrap()`/`.expect()` in production Rust code, and >= 90% coverage.
