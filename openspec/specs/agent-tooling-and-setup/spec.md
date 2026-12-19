# agent-tooling-and-setup Specification

## Purpose

Defines the open-source local agent onboarding experience—portable Agent Skills, cross-agent setup CLI, and a lightweight local stdio MCP server—so any user with Antigravity, Claude Code, Codex, or another local coding agent can set up and author simulations immediately.

## Requirements

### Requirement: Portable cross-agent skills for setup and authoring
The repository SHALL ship standards-compliant `SKILL.md` skills (`des-setup` and `des-author`) plus a root `AGENTS.md` entry point so local coding agents (including Antigravity, Claude Code, and Codex) can automatically bootstrap the local environment and author valid, composition-only simulations.

#### Scenario: Local agent bootstraps the environment via des-setup
- **WHEN** a user invokes the `des-setup` skill in Antigravity, Claude Code, or Codex on a fresh clone
- **THEN** the agent checks required toolchains (Rust, Python 3.10+, optional Node for `viz-viewer`), installs or builds `des_framework` and `des_manufacturing`, configures the local MCP server if desired, and runs a smoke test confirming a working setup

#### Scenario: Local agent authors a simulation via des-author
- **WHEN** a user invokes the `des-author` skill to build a manufacturing model
- **THEN** the skill provides concise composition-only rules, Expression DSL syntax, `CompositeBlueprint` conventions, validation workflow, and `VizBundle` export instructions without requiring the agent to inspect Rust source files

### Requirement: Cross-agent installer CLI
The open-source distribution SHALL provide a `des init-agent` CLI command that installs or links the `des-setup` and `des-author` skills and generates ready-to-use MCP client configuration snippets for target local agents (such as Antigravity, Claude Code, and Codex).

#### Scenario: Installing skills for Claude Code and Antigravity
- **WHEN** a user runs `des init-agent --target antigravity,claude-code`
- **THEN** the CLI installs the skills into the respective agent skill directories and prints the exact local stdio MCP server configuration entry

### Requirement: Local stdio MCP server for simulation tooling
The framework SHALL provide a lightweight, local-only stdio MCP server (`des-mcp`) backed directly by the Rust validator and simulation core, exposing structured tools for environment verification, schema/block discovery, `ModelIR` validation, simulation execution, and `VizBundle` export.

#### Scenario: Agent validates a ModelIR through MCP
- **WHEN** an MCP client invokes `des_validate_model` with a `ModelIR` JSON payload containing a dangling required port
- **THEN** `des-mcp` returns the structured `des-validator` diagnostics (error code, block/port path, message, and remediation hint) over MCP without requiring shell commands

#### Scenario: Agent runs a simulation and retrieves KPIs through MCP
- **WHEN** an MCP client invokes `des_run_simulation` with a valid `ModelIR`, seed, and stop tick
- **THEN** `des-mcp` executes the model natively in Rust and returns precalculated KPIs plus an optional exported `VizBundle` file path

#### Scenario: Agent queries schemas and available blocks through MCP
- **WHEN** an MCP client invokes `des_get_schema` or `des_list_blocks`
- **THEN** `des-mcp` returns the current `ModelIR` / `VizBundle` JSON Schema or the catalog of primitives and registered domain library blocks
