# Spec Delta: Agentic Software Workflow Design Loop

## Purpose

Provides a portable agent skill (`des-software-workflow`) and a canonical end-to-end Login/MFA authentication workflow example so any coding agent can guide a user from natural-language intent and existing codebase inspection to a formally verified, continuously visualized software workflow ready for implementation.

## ADDED Requirements

### Requirement: Portable Software Workflow Architect Skill
The repository SHALL include `skills/des-software-workflow/SKILL.md` (and install it via `des init-agent`) defining a repeatable 5-stage agent loop for software and engineering workflow design (simulation and verification only, no runtime execution):
1. **Discover:** Read relevant existing codebase files/routes/handlers and clarify user requirements (functional paths, security/correctness invariants, and timing/throughput SLAs).
2. **Formalize:** Author or update a checked-in `ModelIR` (`*.model.json`) with `code_ref` links and a `RequirementsSpec` (`*.requirements.json`).
3. **Verify:** Run `des_validate_model` and `des_verify_requirements` (with `viz_bundle_path`) to check static soundness, behavioral invariants, and SLAs; iterate with `des_diagnose_bottlenecks`, `des_compare_scenarios`, or `des_parameter_sweep` until all `must` requirements pass.
4. **Visualize:** Call `des_render_diagram` to present a deterministic Mermaid diagram in chat/docs and point the user to the generated `VizBundle` in `viz-viewer`.
5. **Translate to Code:** Once approved, implement or refactor application code step-by-step from the verified `ModelIR`, keeping `code_ref` metadata synchronized.

#### Scenario: Agent installs skills and discovers the software workflow playbook
- **WHEN** a user runs `des init-agent --target antigravity,claude-code,codex`
- **THEN** `des-software-workflow` is installed alongside `des-setup`, `des-author`, and `des-process-designer`.

### Requirement: Reference Login & MFA Authentication Workflow E2E Test
`crates/des-verify/tests/e2e_systems.rs` SHALL include an end-to-end verified **Login & MFA Authentication Workflow** test demonstrating:
- `code_ref` metadata on every workflow stage (rate limiter, credential check, MFA challenge with timeout exception port, session store),
- a behavioral security invariant (`SinkAttrInvariant`) proving 100% of entities reaching `authenticated` have `password_ok == true` and (when `mfa_required == true`) `mfa_verified == true`,
- an initially buggy/undersized baseline that fails both an invariant or SLA (e.g., MFA bypass bug or under-provisioned auth DB under login spike),
- a verified fix that passes all correctness invariants and latency/throughput SLAs, plus deterministic `VizBundle` (with embedded `verification`) and Mermaid diagram generation.

#### Scenario: Login/MFA E2E test catches a broken baseline and proves the fixed workflow
- **WHEN** `cargo test -p des-verify --test e2e_systems` runs
- **THEN** the Login/MFA test asserts the broken baseline returns `VerificationStatus::Fail`, the fixed workflow returns `VerificationStatus::Pass` across all seeds, and both the embedded-verification `VizBundle` and deterministic Mermaid diagram are produced without error.
