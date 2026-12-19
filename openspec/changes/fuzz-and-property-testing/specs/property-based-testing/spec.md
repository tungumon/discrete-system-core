# Spec Delta: Property-Based Testing

## Purpose

Defines deterministic `proptest` suites across `des-ir`, `des-validator`, `des-core`, and `des-verify` that automatically generate randomized expressions, topologies, parameters, and requirements to verify round-trip serialization, validator soundness, simulation determinism, zero-polling, conservation/bounds invariants, and Mermaid rendering determinism on stable Rust.

## ADDED Requirements

### Requirement: IR Serialization and Dependency Extraction Properties
`crates/des-ir/tests/proptest_ir.rs` SHALL use `proptest` strategies over `Value`, recursive `Expr` ASTs, `BlockSpec`, `ModelIR`, and `RequirementsSpec` to verify that:
- JSON serialization followed by deserialization is a lossless identity (`decode(encode(x)) == x`),
- repeated serialization of the same value is byte-for-byte identical, and
- `extract_dependencies` never panics and is deterministic/idempotent.

#### Scenario: Randomly generated Expr ASTs and ModelIRs round-trip deterministically
- **WHEN** `cargo test -p des-ir --test proptest_ir` executes across generated `Expr` trees and `ModelIR` graphs
- **THEN** every generated artifact round-trips through `serde_json` identically and produces deterministic `extract_dependencies` sets.

### Requirement: Validator Panic-Freedom, Determinism, and Compiler Soundness Properties
`crates/des-validator/tests/proptest_validator.rs` SHALL verify on randomly generated `ModelIR` graphs (including invalid, cyclic, disconnected, and valid graphs) that:
- `validate_model` never panics,
- calling `validate_model` twice on the same model yields identical `ValidationReport` diagnostics in identical order, and
- every model where `validate_model(&model).is_valid()` is `true` compiles via `Simulation::from_model(&model, seed)` without panicking.

#### Scenario: Arbitrary malformed and valid graphs never panic the validator
- **WHEN** `cargo test -p des-validator --test proptest_validator` runs on randomized block/port/edge/pool graphs
- **THEN** `validate_model` returns deterministic diagnostics without panicking, and all accepted models compile cleanly in `des-core`.

### Requirement: Simulation Kernel Determinism, Zero-Polling, and Conservation Properties
`crates/des-core/tests/proptest_kernel.rs` SHALL verify across randomly generated valid pipeline, branching, and resource-pool models (with randomized capacities, durations, interarrivals, and seeds) that:
- running the same `(ModelIR, seed)` twice produces identical `AllKpisSnapshot`, `VizBundle`, and sink entity trajectories,
- `sim.polling_events_count() == 0` always holds,
- every bounded block obeys `current_wip <= capacity` and `max_wip <= capacity`,
- every `ResourcePool` obeys `0 <= in_use <= capacity`, and
- virtual-flush KPI reads never mutate simulation state or future trajectories.

#### Scenario: Randomized valid pipelines preserve determinism, bounds, and zero polling
- **WHEN** `cargo test -p des-core --test proptest_kernel` executes generated multi-stage models across randomized seeds
- **THEN** every run is bitwise deterministic per seed, records zero polling events, and satisfies all capacity and pool conservation invariants.

### Requirement: Verifier and Mermaid Rendering Properties
`crates/des-verify/tests/proptest_verify.rs` SHALL verify that:
- `render_mermaid_diagram` never panics on any valid `ModelIR` and produces byte-for-byte identical output across repeated calls,
- `SinkAttrInvariant` observed ratios lie within `[0.0, 1.0]` whenever sink exits > 0, and
- increasing bottleneck capacity on a single-stage pipeline never decreases total completed exits over a fixed horizon and seed.

#### Scenario: Increasing bottleneck capacity is monotonic for throughput
- **WHEN** `cargo test -p des-verify --test proptest_verify` compares a generated pipeline with processor capacity `c` against capacity `c + k` (`k >= 1`) under the same seed and horizon
- **THEN** completed exits at capacity `c + k` are always `>=` completed exits at capacity `c`.
