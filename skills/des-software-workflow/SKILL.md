---
name: des-software-workflow
description: Design, formally verify, and continuously visualize software and engineering workflows (e.g. login/MFA auth, checkout, webhooks, API pipelines) anchored to real repository code using discrete-system-core (simulation and verification only).
---

# Software & Engineering Workflow Design Playbook

Use this skill when a user wants to design, stress-test, or refactor any software or engineering workflow (for example: authentication/MFA, payment checkout, webhook delivery, onboarding, CI/CD, or microservice orchestration) and verify both **functional/security correctness** and **timing/capacity SLAs** before writing or changing application code.

> **Scope:** `discrete-system-core` is strictly a **design, simulation, and formal verification** engine (virtual integer-tick clock). It does not run production traffic.

## 5-Stage Agent Loop

### 1. Discover Code & Clarify Requirements
- Inspect relevant files, routes, handlers, queues, and external dependencies in the user's repository.
- Clarify with the user:
  - **Normal & exception paths** (e.g., `429_throttled`, `401_rejected`, `mfa_timeout`, `authenticated`).
  - **Behavioral / security invariants** (e.g., *"100% of entities reaching `authenticated` must have `password_ok == true` and `mfa_verified == true`"*).
  - **Timing & capacity SLAs** (e.g., p95 latency ≤ 250 ms under a 100 req/s spike, utilization ≤ 85%).

### 2. Formalize as `ModelIR` + `RequirementsSpec` (with `code_ref`)
- Author or update checked-in JSON specs in the repo (e.g., `docs/workflows/<name>.model.json` and `docs/workflows/<name>.requirements.json`).
- Attach `description` and `code_ref` (`file`, `symbol`, `route_or_event`, `notes`) on every workflow block so the model stays anchored to real application code.
- Use `des-software` (`RateLimiter`, `LoadBalancer`, `AppService`, `CacheLayer`, `Database`, `MessageBroker`, `ApiGateway`, `StreamProcessor`) and `des-workflow` (`HumanTask`, `ApprovalGate`, `PriorityTriage`, `BatchStep`) composites whenever possible — never subclass kernel primitives or use polling.
- Encode correctness invariants as `RequirementMetric::SinkAttrInvariant { predicate }` (100% compiled boolean `Expr` AST) targeting terminal `Sink`s.

### 3. Statically Validate & Formally Verify via `des-mcp`
1. Call `des_validate_model` first to catch structural errors, dangling exception/timeout ports, type errors, and zero-time infinite retry loops.
2. Call `des_verify_requirements` with `viz_bundle_path` set (e.g., `docs/workflows/<name>.viz.json`) to run multi-seed verification and atomically emit a single-file `VizBundle` containing topology, `code_ref` metadata, replay keyframes, and the embedded `VerificationReport`.
3. If the baseline fails:
   - Inspect `results` (invariant violations or SLA breaches) and `bottlenecks`.
   - Use `des_compare_scenarios` or `des_parameter_sweep` to prove a fix passes all `must` requirements across seeds.

### 4. Visualize Deterministically
- Call `des_render_diagram` with the `ModelIR`, `VerificationReport`, and `include_code_refs: true` to obtain a byte-for-byte deterministic Mermaid `flowchart LR` diagram with bottleneck highlights and code links, and present it directly in chat or commit it to docs.
- For continuous live visualization while iterating, run:
  ```bash
  des workflow watch docs/workflows/<name>.model.json \
    --requirements docs/workflows/<name>.requirements.json \
    --viz-out docs/workflows/<name>.viz.json \
    --mermaid-out docs/workflows/<name>.mmd
  ```
  and open `viz-viewer` with `?bundle=<url-to-viz.json>&watch=1` to inspect live replay, `code_ref` cards, and PASS/FAIL scorecards automatically on every save.

### 5. Translate Verified Design into Application Code
- Once the user approves the verified scorecard and diagram, implement or refactor the application code step-by-step from the `ModelIR` blocks, edges, timeouts, and guards.
- Keep `code_ref` metadata updated whenever files, symbols, or routes change, and run `des workflow check` in pre-push hooks or local checks to prevent regressions.
