---
name: des-setup
description: Bootstrap and verify a local discrete-system-core environment across Antigravity, Claude Code, and Codex, including Rust/Python toolchains, des-mcp stdio server configuration, and an end-to-end smoke test.
---

# discrete-system-core Local Setup

Use this skill on a fresh clone to verify toolchains, build `des_framework`, optionally install `des-mcp`, and run a smoke test.

## 1. Check Toolchains

Required:
- Rust (`rustc` and `cargo`)
- Python 3.10+ (`python3`)

Optional:
- Node.js 18+ and `npm` (only needed to build or serve `viz-viewer/`)

```bash
des check-env
```

## 2. Build Python Native Extension & Verify

```bash
VIRTUAL_ENV=.venv .venv/bin/maturin develop
```

Or run the smoke test directly:

```bash
python3 -c "from des_framework import Model, Source, Queue, Processor, Sink, Duration; m = Model('smoke'); m.add(Source('s', entity_type='P', interarrival=Duration(10), max_entities=2)); m.add(Queue('q')); m.add(Processor('p', duration=Duration(5))); m.add(Sink('k')); m.connect('s','out','q','in'); m.connect('q','out','p','in'); m.connect('p','out','k','in'); sim = m.build().run(until=100, seed=1); assert sim.sink_count('k') == 2 and sim.polling_events_count() == 0; print('smoke ok')"
```

## 3. Install Skills & Configure `des-mcp`

Build the local stdio MCP server:

```bash
cargo build --release -p des-mcp
```

Install portable skills and print MCP client snippets for **Antigravity**, **Claude Code**, and **Codex**:

```bash
des init-agent --target antigravity,claude-code,codex
```
