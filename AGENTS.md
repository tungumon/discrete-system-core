# AGENTS.md

Guidance for local coding agents (Antigravity, Claude Code, Codex) working in `discrete-system-core`.

## Quick Onboarding

- **Environment setup & smoke test**: follow [`skills/des-setup/SKILL.md`](skills/des-setup/SKILL.md).
- **Authoring simulations**: follow [`skills/des-author/SKILL.md`](skills/des-author/SKILL.md).
- **Designing & formally verifying processes against requirements**: follow [`skills/des-process-designer/SKILL.md`](skills/des-process-designer/SKILL.md).
- **Designing & verifying codebase-anchored software workflows**: follow [`skills/des-software-workflow/SKILL.md`](skills/des-software-workflow/SKILL.md).
- **Install skills & print MCP config**: run `des init-agent --target antigravity,claude-code,codex`.
- **Local MCP server**: `crates/des-mcp` (`des-mcp`) exposes `des_check_env`, `des_get_schema`, `des_list_blocks`, `des_validate_model`, `des_run_simulation`, `des_verify_requirements`, `des_compare_scenarios`, `des_diagnose_bottlenecks`, `des_parameter_sweep`, and `des_render_diagram` over stdio JSON-RPC 2.0.

## Non-Negotiable Framework Constraints

1. **Composition only**: never subclass core block builders or runtime structs; use `CompositeBlueprint`.
2. **100% compiled Expression AST**: never pass raw Python callables into the simulation engine.
3. **Strict encapsulation & zero polling**: keep runtime fields private, use opaque IDs and `BTreeMap`/`BTreeSet` for determinism, and never add polling timers.
4. **Canonical docs & schemas**:
   - `docs/quickstart.md`
   - `docs/reference/primitives-and-dsl.md`
   - `docs/reference/model-ir.md` & `docs/schema/model-ir.schema.json`
   - `docs/reference/diagnostics.md`
   - `docs/reference/observability.md`
   - `docs/reference/visualization.md` & `docs/schema/viz-bundle.schema.json`
   - `docs/cookbook/manufacturing-and-logistics.md`

## Verification Commands

- Rust lints & tests: `cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`
- Python native build & tests: `VIRTUAL_ENV=.venv .venv/bin/maturin develop && .venv/bin/pytest`
- Standalone viewer tests & build: `npm test && npm run build` (cwd: `viz-viewer/`)
