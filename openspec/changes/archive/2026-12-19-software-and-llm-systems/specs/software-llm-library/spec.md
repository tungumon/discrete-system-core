# Spec Delta: Software and LLM Systems Library

## Purpose

Defines the canonical Rust `crates/des-software` crate providing composition-only blueprints for distributed software systems, streaming pipelines, GPU clusters, and two-phase LLM inference serving, shared across Rust, Python (`des_software`), and `des-mcp`.

## ADDED Requirements

### Requirement: Canonical Rust Software Crate
The workspace SHALL include a `crates/des-software` crate constructing all distributed-system, streaming, and AI/LLM blocks purely as `des-ir` `CompositeBlueprint`s (and optional `ResourcePoolSpec` / `ScheduleSpec` helpers) with `#![deny(clippy::unwrap_used, clippy::expect_used)]` enforced in production code.

#### Scenario: Core microservice, gateway, cache, and database blueprints compose and simulate
- **WHEN** a Rust or Python developer composes `ApiGateway`, `LoadBalancer`, `CacheLayer`, `AppService`, `Database`, `ReplicatedDatabase`, `MessageBroker`, `RateLimiter`, and `CircuitBreaker`
- **THEN** every blueprint validates cleanly under `des-validator`, executes deterministically with `polling_events_count() == 0`, and exposes clean typed ports (`in`, `out`, and domain-specific ports such as `hit`/`miss`, `rejected`, `timeout`, `dlq`, `exception`).

### Requirement: API Gateway with Scatter-Gather RPC and Queue Timeout Support
`des-software` SHALL provide an `ApiGateway` builder supporting ingress rate-limiting/routing, optional queue timeout eviction (`timeout` port), and attribute-preserving scatter-gather fan-out/join across `K` downstream microservices (`Splitter(preserve_attrs=true)` -> downstream branch ports -> `Combiner(merge_attrs=true)`).

#### Scenario: API Gateway fans out to downstream services and rejoins responses
- **WHEN** an `ApiGateway` configured with scatter-gather branches `["auth", "pricing"]` receives a request carrying `request_id = 7`
- **THEN** both downstream services receive cloned requests with `request_id = 7`, and the gateway emits a single joined response only after both branches reply, preserving `request_id = 7`.

### Requirement: Streaming Pipeline Blueprint
`des-software` SHALL provide a `StreamProcessor` builder composing bounded ingestion queues (with optional timeout/drop), micro-batching (`Combiner` batch size `B` -> `Processor` batch compute -> `Splitter` unpack/emit), and consumer concurrency for modeling Kafka/Flink-style streaming workloads.

#### Scenario: StreamProcessor micro-batches events and unpacks processed records
- **WHEN** a `StreamProcessor` with `batch_size = 4` receives `8` streaming events
- **THEN** it forms `2` micro-batches of `4`, processes each batch, and emits all `8` processed events with their original attributes preserved.

### Requirement: GPU Cluster and Two-Phase LLM Inference Engine Blueprints
`des-software` SHALL provide `GpuCluster` (managing GPU worker replicas and KV-cache memory slots as `ResourcePool`s with optional GPU OOM/thermal failure models) and `LlmInferenceEngine` modeling two-phase **Prefill -> KV-Cache Seize -> Decode** execution driven by compiled `Expr`s over `prompt_tokens` and `output_tokens`, optional prefix/semantic `CacheLayer`, continuous batching concurrency, and queue timeouts.

#### Scenario: Two-phase LLM inference computes TTFT (Prefill) and Decode under KV-cache contention
- **WHEN** an `LlmInferenceEngine` with `kv_cache_pool` capacity `2`, `prefill_duration = entity.attr("prompt_tokens") * 1`, and `decode_duration = entity.attr("output_tokens") * 2` serves concurrent requests
- **THEN** requests seize KV-cache slots before prefill/decode, release them on completion, expose separate prefill (`prefill` block) and decode (`decode` block) latency/utilization KPIs, and respect queue timeout eviction when saturated.

### Requirement: Cross-Language Python Package and MCP Discovery
`des-py` SHALL expose `des-software` blueprint builders to a new `python/des_software/` package, and `des-mcp` (`des_list_blocks`) SHALL include a `software_library` catalog listing all `des-software` blocks with their ports and summaries.

#### Scenario: Agent discovers software and LLM blocks via MCP and runs Python cookbook
- **WHEN** an agent invokes `des_list_blocks` on `des-mcp` or runs the examples in `docs/cookbook/software-and-llm-systems.md`
- **THEN** all software, streaming, GPU cluster, and LLM inference blocks are listed in `des_list_blocks` and every cookbook example validates and passes deterministically.
