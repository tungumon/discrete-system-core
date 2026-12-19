---
name: des-software-workflow
description: Design, formally verify, and continuously visualize software and engineering workflows (e.g. login/MFA auth, checkout, webhooks, API pipelines) anchored to real repository code using discrete-system-core (simulation and verification only).
---

# Software & Engineering Workflow Design Playbook

Use this skill when a user wants to design, stress-test, or refactor any software or engineering workflow (for example: authentication/MFA, payment checkout, webhook delivery, onboarding, CI/CD, or microservice orchestration) and verify both **functional/security correctness** and **timing/capacity SLAs** before writing or changing application code.

> **Scope:** `discrete-system-core` is strictly a **design, simulation, and formal verification** engine (virtual integer-tick clock). It does not run production traffic.

## 6-Stage Agent Loop

### 1. Discover Code & Clarify Requirements
- Inspect relevant files, routes, handlers, queues, and external dependencies in the user's repository.
- Clarify with the user:
  - **Normal & exception paths** (e.g., `429_throttled`, `401_rejected`, `mfa_timeout`, `authenticated`).
  - **Behavioral / security invariants** (e.g., *"100% of entities reaching `authenticated` must have `password_ok == true` and `mfa_verified == true`"*).
  - **Timing & capacity SLAs** (e.g., p95 latency ≤ 250 ms under a 100 req/s spike, utilization ≤ 85%).

### 2. Formalize the model and its reality bindings
- Author or update checked-in JSON specs in the repo (e.g., `docs/workflows/<name>.model.json` and `docs/workflows/<name>.requirements.json`).
- Set the domain of each subsystem to `workflow`, `software`, `physical`, `human`, or `external`. A composite's domain is inherited by its children unless they declare their own.
- Attach `reality_binding` to each modeled step with relevant evidence. A `code` binding uses a repository-relative `file` and optional `symbol` and `route_or_event`. A `physical` binding uses an `asset_id`. A `human` binding uses a `role` and `sop_doc`. Existing `code_ref` fields work as implicit code bindings.
- Compose the eight flow primitives (`Source`, `Queue`, `Processor`, `Sink`, `Combiner`, `Splitter`, `Seize`, and `Release`) with four control primitives. Use `Action` for compiled effects, `Decision` for ordered guards with a default output, and `Signal`/`Await` for cross-domain handshakes with matching correlation keys and optional latency or timeout. Name the timeout output `exception`. Describe the protocol, SLA, or failure behavior in an edge's `boundary_contract` or the model's `signal_contracts`.
- Add executable prerequisites to `ModelIR.dependencies`. Target a canonical block or module path. Combine `step_completed`, `signal_received`, `expr_guard`, and `conflicts_with` with `all_of`, `any_of`, `at_least`, or `not`. Choose `global` history or `per_correlation_key` with an entity attribute. A blocked offer is rechecked when a prerequisite changes.
- Use `des-software` (`RateLimiter`, `LoadBalancer`, `AppService`, `CacheLayer`, `Database`, `MessageBroker`, `ApiGateway`, `StreamProcessor`) and `des-workflow` (`HumanTask`, `ApprovalGate`, `PriorityTriage`, `BatchStep`) composites whenever possible — never subclass kernel primitives or use polling.
- Encode correctness invariants as `RequirementMetric::SinkAttrInvariant { predicate }` (100% compiled boolean `Expr` AST) targeting terminal `Sink`s.

### 3. Statically Validate & Formally Verify via `des-mcp`
1. Call `des_validate_model` first to catch structural errors, dangling exception/timeout ports, type errors, and zero-time infinite retry loops.
2. Call `des_verify_requirements` with `viz_bundle_path` set (e.g., `docs/workflows/<name>.viz.json`) to run multi-seed verification and atomically emit a single-file `VizBundle` containing topology, `code_ref` metadata, replay keyframes, and the embedded `VerificationReport`.
3. If the baseline fails:
   - Inspect `results` (invariant violations or SLA breaches) and `bottlenecks`.
   - Use `des_compare_scenarios` or `des_parameter_sweep` to prove a fix passes all `must` requirements across seeds.

### 4. Visualize Deterministically
- Call `des_render_diagram` with the model, optional verification and conformance reports, and a view. Use `system` to inspect domains and signal boundaries, `module` for subsystem interfaces and resource pools, `part` for atomic flows, and `dependency` to follow prerequisite gates. Use `scope_module` for a canonical module path.
- For continuous live visualization while iterating, run:
  ```bash
  des workflow watch docs/workflows/<name>.model.json \
    --requirements docs/workflows/<name>.requirements.json \
    --viz-out docs/workflows/<name>.viz.json \
    --mermaid-out docs/workflows/<name>.mmd \
    --view dependency
  ```
  Open `viz-viewer` with `?bundle=<url-to-viz.json>&watch=1` and switch between System, Module, Part, and Dependency views of the same bundle.

### 5. Check reality conformance in three tiers
- Tier 1 checks code anchors. Run `des_check_conformance` with `model` and `repo_root`, or use the following command.
  ```bash
  des workflow conformance docs/workflows/<name>.model.json --repo-root . \
    --audits docs/workflows/<name>.audits.json \
    --viz-out docs/workflows/<name>.conformance.viz.json
  ```
  Omit `--audits` when you only have static evidence. Review missing files, symbols, and route/event anchors along with workflow and software coverage.
- Tier 2 records what an agent checked. Supply `agent_semantic` audit items with a canonical `target`, `claim`, `status`, `files_checked`, and `rationale`. Use `verified`, `failed`, or `needs_human_review`.
- Tier 3 records domain-expert sign-off with `human_visual` audit items. Use the viewer's binding inspector to review physical behavior or procedure intent and record any outstanding review. Include the report in an ongoing replay with `des workflow check --conformance <report.json>` or the corresponding `watch` option.

### 6. Translate Verified Design into Application Code
- Once the user approves the verified scorecard and diagram, implement or refactor the application code step-by-step from the `ModelIR` blocks, edges, timeouts, and guards.
- Keep `code_ref` metadata updated whenever files, symbols, or routes change, and run `des workflow check` in pre-push hooks or local checks to prevent regressions.
