# Proposal

## Why

Engineers simulating distributed software architectures and AI/LLM serving stacks (API gateways, microservices, databases, caches, streaming pipelines, GPU clusters, and prefill/decode LLM inference engines) need a canonical, composition-only Rust block library on top of `des-ir` primitives, plus two small core capabilities that software workloads rely on: zero-polling **queue request timeouts (HTTP 504 eviction)** and **attribute-preserving scatter-gather RPC**.

## What Changes

- **Minimal backwards-compatible `des-ir`, `des-validator`, and `des-core` extensions**:
  - **Queue Request Timeouts**: Add optional `timeout: Option<Expr>` on `BlockKind::Queue` (with `#[serde(default)]`). When a queued entity exceeds its timeout duration before being dequeued, a lazily-cancelled FEL `QueueTimeout` event (zero polling) evicts it to the queue's `exception` / `timeout` output port and records an exception metric.
  - **Attribute-Preserving Scatter-Gather**: Add `#[serde(default)] preserve_attrs: bool` on `SplitterMode::Disassemble` (cloning parent attributes onto every fanned-out child entity) and `#[serde(default)] merge_attrs: bool` on `CombinerMode::Transform` (merging consumed input attributes in deterministic port order onto the joined response entity).
- **New Rust crate `crates/des-software`**: Single source of truth for software, streaming, and AI/LLM infrastructure blueprints built purely via `CompositeBlueprint` composition (no subclassing, `#![deny(clippy::unwrap_used, clippy::expect_used)]`):
  - **Core Web & Microservices**: `AppService`, `ApiGateway` (routing + admission + scatter-gather fan-out/join), `LoadBalancer`, `CacheLayer`, `Database`, `ReplicatedDatabase`, `MessageBroker` (with bounded retries + Dead-Letter Queue), `RateLimiter`, and `CircuitBreaker`.
  - **Streaming & AI/LLM Serving**: `StreamProcessor` (micro-batching / windowed streaming pipeline), `GpuCluster` (multi-GPU replica/MIG pool + KV-cache `ResourcePool` + GPU OOM/thermal failures), and `LlmInferenceEngine` (two-phase **Prefill -> KV-Cache Seize -> Decode** with token-driven `Expr` durations for TTFT & TPOT, optional prefix cache, and continuous batching concurrency).
- **Python, MCP & Docs integration**: Expose `des-software` builders through `des-py`, create the `python/des_software/` package wrapping Rust, register all software & LLM blocks in `des-mcp` (`des_list_blocks`), and add a runnable software & LLM serving cookbook (`docs/cookbook/software-and-llm-systems.md`).

### Out of Scope

- Packet-level network simulation (TCP congestion control, BGP routing tables, L2/L3 switch buffers).
- Actual LLM weight execution or GPU kernel profiling (latencies are modeled via compiled `Expr` formulas over token counts and hardware parameters).
- Distributed consensus protocols (Raft/Paxos log replication state machines).

## Capabilities

### New Capabilities

- `queue-timeout-and-scatter-gather`: Zero-polling FEL-scheduled `Queue` request timeout eviction (HTTP 504) and attribute-preserving `Splitter::Disassemble` / `Combiner::Transform` scatter-gather RPC in `des-ir`, `des-validator`, and `des-core`.
- `software-llm-library`: Canonical Rust `crates/des-software` composition-only blueprint library for distributed software, streaming, GPU clusters, and two-phase LLM inference, exposed to Python (`des_software`) and `des-mcp`.

### Modified Capabilities

<!-- None: existing main specs (`manufacturing-library`, `takt-line-execution`) are unchanged. -->

## Impact

- **Workspace**: New member crate `crates/des-software` in root `Cargo.toml`.
- **Rust crates**: `des-ir` (backwards-compatible `Queue.timeout`, `SplitterMode::Disassemble.preserve_attrs`, `CombinerMode::Transform.merge_attrs` + regenerated `docs/schema/model-ir.schema.json`), `des-validator` (timeout `Expr` & exception port checks), `des-core` (`SimEvent::QueueTimeout` + attribute cloning/merging), `des-py` (`build_software_blueprint_json`), `des-mcp` (`des_list_blocks`).
- **Python SDK & Docs**: New `python/des_software/` package (configured in `pyproject.toml`) + `docs/cookbook/software-and-llm-systems.md` verified by `tests/python/test_docs_examples.py`.
