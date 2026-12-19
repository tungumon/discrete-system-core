# Proposal: Fuzz Testing and Property-Based Testing Suite

## Why

`discrete-system-core` guarantees strict mathematical and systems invariants across untrusted JSON inputs (from AI agents via `des-mcp` and CLI users) and arbitrarily composed `ModelIR` topologies:
- **Zero panics** on malformed `ModelIR`, `RequirementsSpec`, `Expr` ASTs, or JSON-RPC 2.0 payloads (`#![deny(clippy::unwrap_used, clippy::expect_used)]`).
- **Bitwise determinism** for identical `(ModelIR, seed)` runs across `AllKpisSnapshot`, `VizBundle`, and `render_mermaid_diagram`.
- **Zero-polling execution** (`polling_events_count() == 0`) across all schedules, timeouts, failures, and reactive guards.
- **Conservation & bounds invariants** (bounded queue/processor occupancy, `0 <= pool.in_use <= pool.capacity`, state-time ratios summing to `1.0`, monotonic clock, and `SinkAttrInvariant` ratios in `[0.0, 1.0]`).

Hand-written unit and E2E tests only cover anticipated scenarios. Adding **property-based testing (`proptest`)** and **coverage-guided fuzzing (`cargo-fuzz` / `libfuzzer-sys` + `arbitrary`)** systematically explores edge-case topologies, expression trees, integer/float boundaries, and malformed inputs—and locks every discovered edge case into a permanent stable-Rust regression corpus run by `.githooks/pre-push`.

## What Changes

- **Property-Based Testing (`proptest` dev-dependency across Rust workspace):**
  - Add reusable `proptest` generators (`Strategy` builders) for `Expr`, `Value`, `BlockSpec`, `EdgeSpec`, `ResourcePoolSpec`, `ModelIR`, and `RequirementsSpec`.
  - Add property test suites in:
    - `crates/des-ir/tests/proptest_ir.rs` (JSON round-trip identity, deterministic serialization, `extract_dependencies` idempotence).
    - `crates/des-validator/tests/proptest_validator.rs` (panic-freedom on arbitrary graphs, deterministic diagnostic ordering, validator-to-compiler soundness).
    - `crates/des-core/tests/proptest_kernel.rs` (seed determinism, zero-polling invariant, capacity & pool bounds, state-time conservation, virtual-flush immutability).
    - `crates/des-verify/tests/proptest_verify.rs` (Mermaid rendering determinism & panic-freedom, `SinkAttrInvariant` ratio bounds, capacity monotonicity on simple pipelines).
- **Coverage-Guided Fuzzing (`fuzz/` standalone package with `cargo-fuzz` + `arbitrary`):**
  - Add an isolated `fuzz/` Cargo package (excluded from default stable `cargo test --workspace`) containing 5 libFuzzer targets:
    1. `fuzz_model_ir_json`: arbitrary bytes → JSON parse → `validate_model` → bounded simulation.
    2. `fuzz_structured_model`: `arbitrary::Arbitrary`-generated `ModelIR` → `validate_model` → bounded simulation + kernel invariants.
    3. `fuzz_expr_eval`: arbitrary `Expr` ASTs + `EvalCtx` → `eval_expr` panic/overflow/div-by-zero freedom.
    4. `fuzz_mcp_jsonrpc`: arbitrary UTF-8 lines → `des_mcp::handle_json_rpc_line` panic-freedom & valid JSON-RPC 2.0 responses.
    5. `fuzz_verify_and_mermaid`: arbitrary `ModelIR` + `RequirementsSpec` → `verify_requirements` + `render_mermaid_diagram`.
- **Stable-Rust Regression Corpus Replay & Pre-Push Integration:**
  - Add a seed corpus under `fuzz/corpus/` and a stable-Rust integration test that replays all saved corpus/regression inputs during `cargo test --workspace` and `.githooks/pre-push`, ensuring zero nightly-toolchain requirement for everyday pushes while permanently guarding against regressions.

## Out of Scope

- **Continuous 24/7 cloud fuzzing infrastructure (e.g., OSS-Fuzz / ClusterFuzz):** This change sets up local `cargo-fuzz` targets, seed corpora, and deterministic `proptest` suites; cloud fuzzing deployment is deferred.
- **Python `hypothesis` fuzzing of PyO3 wrappers:** Focuses on the canonical Rust core (`des-ir`, `des-validator`, `des-core`, `des-verify`, `des-mcp`), which all host languages share.

## Capabilities

### New Capabilities

- `property-based-testing`: Deterministic `proptest` suites verifying serialization round-trips, validator soundness, kernel determinism, zero-polling, conservation/bounds, and verifier/Mermaid invariants on stable Rust during `cargo test --workspace`.
- `coverage-guided-fuzzing`: Standalone `fuzz/` crate with 5 libFuzzer targets (`fuzz_model_ir_json`, `fuzz_structured_model`, `fuzz_expr_eval`, `fuzz_mcp_jsonrpc`, `fuzz_verify_and_mermaid`) plus a stable-Rust corpus replay test.

### Modified Capabilities

- None (adds dev-dependencies and test/fuzz targets without altering production runtime behavior or public IR schemas).

## Impact

- **Workspace `Cargo.toml`:** Add `proptest = "1"` to `[workspace.dependencies]` (used as `[dev-dependencies]` only) and exclude `fuzz` from default workspace members.
- **Crates touched (tests only):** `crates/des-ir`, `crates/des-validator`, `crates/des-core`, `crates/des-verify`, `crates/des-mcp`.
- **New directory:** `fuzz/` (`Cargo.toml`, `fuzz_targets/*.rs`, `corpus/`).
- **Pre-push hook:** `.githooks/pre-push` automatically runs all `proptest` suites and stable-Rust fuzz corpus replay via `cargo test --workspace` (with bounded `PROPTEST_CASES` for fast push feedback).
