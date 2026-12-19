# Spec Delta: Coverage-Guided Fuzzing and Regression Corpus Replay

## Purpose

Adds an isolated `fuzz/` package using `cargo-fuzz` (`libfuzzer-sys` + `arbitrary`) to fuzz untrusted JSON, structured `ModelIR` graphs, `Expr` evaluation, `des-mcp` JSON-RPC 2.0 handling, and verification/Mermaid rendering, alongside a stable-Rust corpus replay test so all saved crash/edge-case seeds run automatically in `.githooks/pre-push`.

## ADDED Requirements

### Requirement: Isolated Coverage-Guided Fuzz Targets
The repository SHALL include a standalone `fuzz/` Cargo package (excluded from default stable workspace builds) defining 5 libFuzzer targets:
- `fuzz_model_ir_json`: parses arbitrary bytes as `ModelIR` JSON, validates, and runs a bounded simulation if valid.
- `fuzz_structured_model`: constructs structured `ModelIR` instances via `arbitrary::Arbitrary`, validates, and runs a bounded simulation checking kernel invariants (`polling_events_count() == 0`, capacity/pool bounds).
- `fuzz_expr_eval`: constructs arbitrary `Expr` ASTs and evaluates them via `des_core::eval_expr` verifying panic-freedom on division by zero, arithmetic overflow, and type mismatches.
- `fuzz_mcp_jsonrpc`: passes arbitrary UTF-8 strings into `des_mcp::handle_json_rpc_line` verifying panic-freedom and valid JSON-RPC 2.0 output structure.
- `fuzz_verify_and_mermaid`: parses arbitrary `(ModelIR, RequirementsSpec)` pairs and runs bounded `verify_requirements` + `render_mermaid_diagram` without panicking.

#### Scenario: Fuzz targets compile and run under cargo-fuzz
- **WHEN** a developer runs `cargo +nightly fuzz run fuzz_mcp_jsonrpc -- -max_total_time=10`
- **THEN** the target compiles cleanly and executes coverage-guided fuzzing with zero panics or undefined behavior.

### Requirement: Stable-Rust Regression Corpus Replay in Workspace Tests
The workspace SHALL maintain curated seed inputs under `fuzz/corpus/` (and any minimized crash reproducers under `fuzz/artifacts/`) and include a stable-Rust test (run automatically by `cargo test --workspace` and `.githooks/pre-push`) that replays every file in the corpus against the same entry points without requiring a nightly Rust toolchain.

#### Scenario: Pre-push hook replays all fuzz corpus seeds on stable Rust
- **WHEN** `cargo test --workspace` runs during `.githooks/pre-push`
- **THEN** every seed file under `fuzz/corpus/` and `fuzz/artifacts/` is replayed through `des-ir`, `des-validator`, `des-core`, `des-verify`, and `des-mcp` with zero panics and zero nightly toolchain dependencies.
