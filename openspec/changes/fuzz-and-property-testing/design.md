# Design: Fuzz Testing and Property-Based Testing Suite

## Context

`discrete-system-core` accepts arbitrary JSON models (`ModelIR`, `RequirementsSpec`) and JSON-RPC 2.0 requests (`des-mcp`), compiles them through a 3-stage validator (`des-validator`), and simulates them on an integer-tick discrete-event kernel (`des-core`). Production crates enforce `#![deny(clippy::unwrap_used, clippy::expect_used)]`, zero polling, and deterministic `BTreeMap`/`BTreeSet` execution.

We combine two complementary techniques:
1. **`proptest` (Property-Based Testing)** on **stable Rust** — runs automatically on every `cargo test --workspace` and `.githooks/pre-push` to verify algebraic and systems invariants with automatic test-case shrinking.
2. **`cargo-fuzz` / `libfuzzer-sys` + `arbitrary` (Coverage-Guided Fuzzing)** — lives in an isolated `fuzz/` package for deep nightly fuzzing campaigns, paired with a **stable-Rust corpus replay test** so every curated seed and crash reproducer stays permanently tested in `.githooks/pre-push`.

## Architecture & File Layout

```text
Cargo.toml                             # adds proptest = "1" to [workspace.dependencies], exclude = ["fuzz"]
crates/des-ir/tests/proptest_ir.rs     # Expr/ModelIR/RequirementsSpec round-trip & extract_dependencies
crates/des-validator/tests/
  proptest_validator.rs                # panic-freedom, deterministic diagnostics, validator->sim soundness
crates/des-core/tests/
  proptest_kernel.rs                   # seed determinism, zero-polling, capacity/pool bounds, virtual flush
crates/des-verify/tests/
  proptest_verify.rs                   # Mermaid determinism, invariant bounds, capacity monotonicity
crates/des-mcp/tests/
  fuzz_corpus_replay.rs                # replays fuzz/corpus/* and fuzz/artifacts/* on stable Rust
fuzz/
  Cargo.toml                           # standalone cargo-fuzz package (libfuzzer-sys + arbitrary)
  fuzz_targets/
    fuzz_model_ir_json.rs
    fuzz_structured_model.rs
    fuzz_expr_eval.rs
    fuzz_mcp_jsonrpc.rs
    fuzz_verify_and_mermaid.rs
  corpus/
    fuzz_model_ir_json/                # curated valid + malformed JSON seeds
    fuzz_mcp_jsonrpc/                  # curated valid + malformed JSON-RPC 2.0 seeds
    fuzz_verify_and_mermaid/           # curated (ModelIR, RequirementsSpec) seeds
```

## Key Technical Decisions

### 1. Bounded Execution & Resource Guards in Fuzz/Property Targets
- Untrusted `ModelIR` inputs could declare `interarrival: 1` with `stop_tick: u64::MAX` or huge capacities (e.g. `capacity: u32::MAX`) that would cause OOM or timeout during fuzzing.
- Every fuzz target clamps simulation horizon to a small deterministic bound (e.g. `stop_tick <= 200`) and skips/caps pathological counts (e.g. `blocks.len() <= 32`, `batch_size <= 16`, `capacity <= 64`) before running `Simulation::run_until`, while still running `serde_json` + `validate_model` on completely unclamped inputs to catch parser/validator bugs.

### 2. Shrinking-Friendly `proptest` Generators
- Recursive `Expr` generators use `prop_recursive(depth=4, desired_size=32, items_per_collection=4, ...)` so `proptest` shrinks failing expressions to minimal 1- or 2-node counterexamples quickly.
- Valid pipeline/network generators construct guaranteed-valid DAGs (Source → 1..4 stages of Queue/Processor/Seize-Release → Sink) with randomized capacities (`1..=8`), durations (`1..=50`), interarrivals (`1..=50`), and seeds (`0..10_000`) so `proptest_kernel` and `proptest_verify` spend 100% of their budget testing deep execution invariants rather than failing stage-1 validation.
- Default `ProptestConfig::with_cases(64)` keeps `cargo test --workspace` and `.githooks/pre-push` under ~3 seconds total, while `PROPTEST_CASES=1000 cargo test` allows deep local sweeps on demand.

### 3. Nightly Isolation via `exclude = ["fuzz"]`
- `cargo-fuzz` requires a nightly Rust toolchain for `-Z sanitizer=address` and `libfuzzer-sys`.
- Placing `fuzz/` in `exclude = ["fuzz"]` in root `Cargo.toml` guarantees `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` continue to work out-of-the-box on stable Rust.
- `crates/des-mcp/tests/fuzz_corpus_replay.rs` (on stable Rust) reads all files under `fuzz/corpus/` and `fuzz/artifacts/` and replays them through the exact same harness functions, guaranteeing zero regressions even without nightly installed.

### 4. Structured Fuzzing Without Polluting Production `des-ir`
- Rather than adding an `arbitrary` dependency to `des-ir` (or gating it behind a feature if unnecessary), `fuzz/fuzz_targets/fuzz_structured_model.rs` defines lightweight `#[derive(Arbitrary)]` mirror DTOs that map cleanly into `des_ir::ModelIR` and `des_ir::Expr`. This keeps `des-ir`'s dependency tree minimal and clean.

## Risks / Trade-offs

- **Flaky floating-point equality in `proptest`:** Use `f64::is_finite()` and exact tolerances (`1e-6`) for ratio sums, while asserting exact equality for same-seed bitwise determinism.
- **Slow pre-push hook if case counts are too high:** Cap default `ProptestConfig` cases at `32..=64` per property and horizon `<= 200` ticks so total added test time stays `< 3s`.
