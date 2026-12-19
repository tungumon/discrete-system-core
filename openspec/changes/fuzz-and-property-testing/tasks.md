# Tasks

## 1. Workspace Setup & `des-ir` Property Tests

- [ ] 1.1 Add `proptest = "1"` to `[workspace.dependencies]` and `exclude = ["fuzz"]` in root `Cargo.toml`, and add `proptest.workspace = true` to `[dev-dependencies]` of `des-ir`, `des-validator`, `des-core`, and `des-verify`.
- [ ] 1.2 Create `crates/des-ir/tests/proptest_ir.rs` with recursive `proptest` strategies for `Value`, `Expr`, `BlockSpec`, `ModelIR`, and `RequirementsSpec`, verifying JSON round-trip identity, deterministic serialization, and `extract_dependencies` determinism/idempotence; verify via `cargo test -p des-ir --test proptest_ir`.

## 2. Validator, Kernel & Verifier Property Tests

- [ ] 2.1 Create `crates/des-validator/tests/proptest_validator.rs` verifying `validate_model` panic-freedom on arbitrary graphs, deterministic diagnostic ordering, and validator-to-`Simulation::from_model` soundness; verify via `cargo test -p des-validator --test proptest_validator`.
- [ ] 2.2 Create `crates/des-core/tests/proptest_kernel.rs` generating randomized valid multi-stage, branching, and `ResourcePool` models and verifying bitwise seed determinism (`AllKpisSnapshot` + `VizBundle`), `polling_events_count() == 0`, bounded block occupancy (`current_wip <= capacity`), pool bounds (`0 <= in_use <= capacity`), and virtual-flush immutability; verify via `cargo test -p des-core --test proptest_kernel`.
- [ ] 2.3 Create `crates/des-verify/tests/proptest_verify.rs` verifying `render_mermaid_diagram` determinism & panic-freedom, `SinkAttrInvariant` ratio bounds in `[0.0, 1.0]`, and throughput monotonicity when increasing bottleneck capacity; verify via `cargo test -p des-verify --test proptest_verify`.

## 3. Coverage-Guided Fuzz Package (`fuzz/`)

- [ ] 3.1 Scaffold `fuzz/Cargo.toml` (`libfuzzer-sys`, `arbitrary`, path deps to `des-ir`, `des-validator`, `des-core`, `des-verify`, `des-mcp`) and implement the 5 fuzz targets under `fuzz/fuzz_targets/`:
  - `fuzz_model_ir_json.rs`
  - `fuzz_structured_model.rs`
  - `fuzz_expr_eval.rs`
  - `fuzz_mcp_jsonrpc.rs`
  - `fuzz_verify_and_mermaid.rs`
- [ ] 3.2 Add curated valid and malformed seed corpora under `fuzz/corpus/` for `fuzz_model_ir_json`, `fuzz_mcp_jsonrpc`, and `fuzz_verify_and_mermaid`, and document fuzzing commands (`cargo +nightly fuzz run ...` and `PROPTEST_CASES=... cargo test`) in `docs/reference/diagnostics.md` or `README.md`.

## 4. Stable-Rust Corpus Replay & Full Verification

- [ ] 4.1 Add `crates/des-mcp/tests/fuzz_corpus_replay.rs` to replay all seed and regression artifact files under `fuzz/corpus/` and `fuzz/artifacts/` on stable Rust during `cargo test --workspace` and `.githooks/pre-push`.
- [ ] 4.2 Run `python3 scripts/validate_openspec.py`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` (confirming all property tests and corpus replay tests pass cleanly within a few seconds).
