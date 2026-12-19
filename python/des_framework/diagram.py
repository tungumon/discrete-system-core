"""Self-contained static HTML architecture diagram generator (Block View & Process View / VSM)."""

from __future__ import annotations

import html
import json
from collections import deque
from pathlib import Path
from typing import Any

from . import _native

VALID_VIEWS = ("block", "process")


def _coerce_ir(source: Any) -> dict[str, Any]:
    """Normalize a ``Model``, ``CompiledModel``, ``ModelIR`` dict, or JSON string into a dict."""
    if hasattr(source, "to_ir") and callable(source.to_ir):
        data = source.to_ir()
        if isinstance(data, dict):
            return data
    if isinstance(source, dict):
        return source
    if isinstance(source, str):
        parsed = json.loads(source)
        if isinstance(parsed, dict):
            return parsed
    raise TypeError(
        "Diagram source must be a Model, CompiledModel, ModelIR dict, or ModelIR JSON string; "
        f"got {type(source).__name__}"
    )


def _safe_json_for_script(payload: Any) -> str:
    """Serialize JSON safely for inline ``<script>`` embedding without ``</script>`` breakout."""
    return json.dumps(payload, sort_keys=True).replace("</", "<\\/")


def build_process_view(
    blocks: list[dict[str, Any]],
    edges: list[dict[str, Any]],
    *,
    max_revisits: int = 2,
) -> dict[str, Any]:
    """Unroll a block graph into a strictly left-to-right Process View (Value Stream Map).

    Blocks reused via feedback/rework loops or multi-stage re-entry are duplicated
    per step (``visit = 1, 2, ...`` up to ``max_revisits``) so every edge flows
    strictly left-to-right (``col(from_step) < col(to_step)``) with zero backward arrows.
    """
    max_revisits = max(1, int(max_revisits))
    block_by_id = {b["id"]: b for b in blocks}
    outgoing: dict[str, list[dict[str, Any]]] = {b["id"]: [] for b in blocks}
    in_deg: dict[str, int] = {b["id"]: 0 for b in blocks}

    for e in edges:
        fb = e.get("from_block")
        tb = e.get("to_block")
        if fb in block_by_id and tb in block_by_id:
            outgoing[fb].append(e)
            if fb != tb:
                in_deg[tb] += 1

    starts = [b["id"] for b in blocks if (b.get("kind") or {}).get("kind") == "source"]
    if not starts:
        starts = [b["id"] for b in blocks if in_deg[b["id"]] == 0]
    if not starts and blocks:
        starts = [blocks[0]["id"]]

    # Step identity is (block_id, visit_num). Converging paths at the same visit merge;
    # re-visiting a block along a path increments visit_num and places a new step to the right.
    nodes_by_key: dict[tuple[str, int], dict[str, Any]] = {}
    edge_keys: set[tuple[str, str, str, str]] = set()
    vsm_edges: list[dict[str, Any]] = []
    vsm_adj: dict[str, set[str]] = {}
    truncated_at: dict[str, list[str]] = {}

    def _reaches(start_step: str, target_step: str) -> bool:
        if start_step == target_step:
            return True
        seen: set[str] = {start_step}
        stack = [start_step]
        while stack:
            u = stack.pop()
            for v in vsm_adj.get(u, ()):
                if v == target_step:
                    return True
                if v not in seen:
                    seen.add(v)
                    stack.append(v)
        return False

    def ensure_node(block_id: str, visit: int, min_col: int) -> dict[str, Any]:
        key = (block_id, visit)
        step_id = f"{block_id}@{visit}"
        if key not in nodes_by_key:
            nodes_by_key[key] = {
                "step_id": step_id,
                "block_id": block_id,
                "visit": visit,
                "col": min_col,
                "truncated_loops": [],
            }
        elif min_col > nodes_by_key[key]["col"]:
            nodes_by_key[key]["col"] = min_col
        return nodes_by_key[key]

    # BFS frontier: (block_id, visit_num, col, path_counts_dict)
    queue: deque[tuple[str, int, int, dict[str, int]]] = deque()
    expanded: set[tuple[str, int]] = set()

    for sid in starts:
        ensure_node(sid, 1, 0)
        queue.append((sid, 1, 0, {sid: 1}))

    while queue:
        cur_bid, cur_visit, cur_col, path_counts = queue.popleft()
        cur_key = (cur_bid, cur_visit)
        if cur_key in expanded:
            continue
        expanded.add(cur_key)
        cur_step_id = f"{cur_bid}@{cur_visit}"

        for e in outgoing[cur_bid]:
            nxt_bid = e["to_block"]
            seen_on_path = path_counts.get(nxt_bid, 0)
            nxt_visit = seen_on_path + 1
            while nxt_visit <= max_revisits and _reaches(f"{nxt_bid}@{nxt_visit}", cur_step_id):
                nxt_visit += 1
            if nxt_visit > max_revisits:
                truncated_at.setdefault(cur_step_id, [])
                if nxt_bid not in truncated_at[cur_step_id]:
                    truncated_at[cur_step_id].append(nxt_bid)
                continue

            nxt_col = cur_col + 1
            ensure_node(nxt_bid, nxt_visit, nxt_col)
            nxt_step_id = f"{nxt_bid}@{nxt_visit}"
            ekey = (cur_step_id, e.get("from_port", "out"), nxt_step_id, e.get("to_port", "in"))
            if ekey not in edge_keys:
                edge_keys.add(ekey)
                vsm_adj.setdefault(cur_step_id, set()).add(nxt_step_id)
                vsm_edges.append(
                    {
                        "from_step": cur_step_id,
                        "from_block": cur_bid,
                        "from_port": e.get("from_port", "out"),
                        "to_step": nxt_step_id,
                        "to_block": nxt_bid,
                        "to_port": e.get("to_port", "in"),
                        "active": e.get("active", True),
                    }
                )
            nxt_counts = dict(path_counts)
            nxt_counts[nxt_bid] = nxt_visit
            if (nxt_bid, nxt_visit) not in expanded:
                queue.append((nxt_bid, nxt_visit, nxt_col, nxt_counts))

    # Add any disconnected blocks at col 0 so nothing is silently omitted.
    present_blocks = {n["block_id"] for n in nodes_by_key.values()}
    for b in blocks:
        if b["id"] not in present_blocks:
            ensure_node(b["id"], 1, 0)

    # Relax columns over the DAG so every edge strictly satisfies col(u) < col(v).
    node_by_step = {n["step_id"]: n for n in nodes_by_key.values()}
    for _ in range(len(node_by_step)):
        changed = False
        for e in vsm_edges:
            u_col = node_by_step[e["from_step"]]["col"]
            v_node = node_by_step[e["to_step"]]
            if v_node["col"] <= u_col:
                v_node["col"] = u_col + 1
                changed = True
        if not changed:
            break

    for step_id, targets in truncated_at.items():
        if step_id in node_by_step:
            node_by_step[step_id]["truncated_loops"] = targets

    ordered_nodes = sorted(
        nodes_by_key.values(),
        key=lambda n: (n["col"], n["visit"], n["block_id"]),
    )
    return {"nodes": ordered_nodes, "edges": vsm_edges}


def render_diagram_html(
    source: Any,
    *,
    include_validation: bool = True,
    title: str | None = None,
    view: str = "block",
    max_revisits: int = 2,
) -> str:
    """Render a self-contained interactive static HTML diagram with Block View & Process View.

    Works on both valid and in-progress/invalid models so engineers can inspect
    block topology, value-stream process flow, composite blueprints, and validation
    diagnostics immediately during development without running a simulation or server.
    """
    if view not in VALID_VIEWS:
        raise ValueError(f"view must be one of {VALID_VIEWS}, got {view!r}")

    ir = _coerce_ir(source)
    diagnostics: list[dict[str, Any]] = []
    if include_validation:
        try:
            report = json.loads(_native.validate_ir_json(json.dumps(ir, sort_keys=True)))
            diagnostics = list(report.get("diagnostics", []))
        except Exception as exc:  # pragma: no cover - defensive fallback for malformed raw dicts
            diagnostics = [
                {
                    "code_str": "DES-E000",
                    "severity": "error",
                    "path": "model",
                    "message": str(exc),
                    "hint": "Check ModelIR JSON structure against docs/schema/model-ir.schema.json.",
                }
            ]

    process_views: dict[str, Any] = {
        "root": build_process_view(
            ir.get("blocks", []),
            ir.get("edges", []),
            max_revisits=max_revisits,
        )
    }
    for bp_name, bp in (ir.get("blueprints") or {}).items():
        process_views[f"bp:{bp_name}"] = build_process_view(
            bp.get("blocks", []),
            bp.get("edges", []),
            max_revisits=max_revisits,
        )

    page_title = html.escape(title or f"{ir.get('name', 'model')} — Architecture Diagram")
    embedded = _safe_json_for_script(
        {
            "ir": ir,
            "diagnostics": diagnostics,
            "default_view": view,
            "process_views": process_views,
        }
    )
    return _HTML_TEMPLATE.replace("__TITLE__", page_title).replace("__PAYLOAD__", embedded)


def export_diagram(
    source: Any,
    output_path: str | Path,
    *,
    include_validation: bool = True,
    title: str | None = None,
    view: str = "block",
    max_revisits: int = 2,
) -> Path:
    """Render and write a self-contained static HTML architecture diagram to ``output_path``."""
    out = Path(output_path)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(
        render_diagram_html(
            source,
            include_validation=include_validation,
            title=title,
            view=view,
            max_revisits=max_revisits,
        ),
        encoding="utf-8",
    )
    return out


_HTML_TEMPLATE = """<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<title>__TITLE__</title>
<style>
  :root {
    color-scheme: dark;
    font-family: Inter, ui-sans-serif, system-ui, -apple-system, sans-serif;
    --bg: #0b1120;
    --panel: #0f172a;
    --card: #1e293b;
    --border: #334155;
    --text: #f1f5f9;
    --muted: #94a3b8;
    --accent: #38bdf8;
    --err: #ef4444;
    --warn: #f59e0b;
    --ok: #22c55e;
  }
  * { box-sizing: border-box; }
  html, body { margin: 0; height: 100%; background: var(--bg); color: var(--text); }
  .shell { display: grid; grid-template-rows: auto 1fr auto; height: 100vh; }
  header {
    display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 10px;
    padding: 10px 16px; background: var(--panel); border-bottom: 1px solid var(--border);
  }
  .title-group { display: flex; align-items: center; gap: 10px; }
  .badge {
    font-size: 11px; padding: 2px 8px; border-radius: 999px; border: 1px solid var(--border);
    background: var(--card); color: var(--muted);
  }
  .badge.ok { color: #86efac; border-color: #166534; background: #052e16; }
  .badge.err { color: #fca5a5; border-color: #991b1b; background: #450a0a; }
  .badge.warn { color: #fde68a; border-color: #92400e; background: #451a03; }
  .controls { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
  .segmented {
    display: inline-flex; border: 1px solid var(--border); border-radius: 6px; overflow: hidden;
  }
  .segmented button {
    border: none; border-radius: 0; background: var(--card); color: var(--muted); padding: 5px 10px;
  }
  .segmented button.active {
    background: #0284c7; color: #ffffff; font-weight: 600;
  }
  button, input[type="search"] {
    background: var(--card); color: var(--text); border: 1px solid var(--border);
    border-radius: 6px; padding: 5px 10px; font-size: 12px;
  }
  button { cursor: pointer; }
  button:hover { border-color: var(--accent); }
  .main { display: grid; grid-template-columns: 1fr 340px; min-height: 0; }
  .canvas-wrap { display: grid; grid-template-rows: auto 1fr; min-height: 0; border-right: 1px solid var(--border); }
  .subbar {
    display: flex; align-items: center; justify-content: space-between; gap: 8px;
    padding: 6px 12px; background: var(--panel); border-bottom: 1px solid var(--border); font-size: 12px;
  }
  .crumbs { display: flex; align-items: center; gap: 6px; }
  .crumb { background: transparent; border: none; color: var(--muted); padding: 2px 6px; }
  .crumb.active { color: var(--accent); font-weight: 600; }
  .viewport {
    position: relative; overflow: hidden; cursor: grab;
    background: radial-gradient(circle at 1px 1px, #1e293b 1px, transparent 0) 0 0 / 24px 24px, var(--bg);
  }
  .viewport:active { cursor: grabbing; }
  svg { width: 100%; height: 100%; display: block; }
  aside { overflow-y: auto; padding: 12px; background: var(--panel); font-size: 12px; }
  aside h3 {
    margin: 12px 0 6px; font-size: 11px; text-transform: uppercase; letter-spacing: 0.06em; color: var(--muted);
  }
  aside h3:first-child { margin-top: 0; }
  .box {
    background: var(--card); border: 1px solid var(--border); border-radius: 8px; padding: 10px; margin-bottom: 10px;
  }
  .kv { display: grid; grid-template-columns: auto 1fr; gap: 4px 10px; margin: 0; }
  .kv dt { color: var(--muted); }
  .kv dd { margin: 0; word-break: break-word; font-family: ui-monospace, SFMono-Regular, monospace; font-size: 11px; }
  .diag { border-left: 3px solid var(--err); padding: 6px 8px; margin-bottom: 6px; background: #1c1917; border-radius: 4px; }
  .diag.warning { border-left-color: var(--warn); }
  .diag-code { font-weight: 700; font-family: ui-monospace, monospace; }
  .diag-hint { color: var(--muted); font-size: 11px; margin-top: 3px; }
  footer {
    display: flex; flex-wrap: wrap; gap: 12px; align-items: center; justify-content: space-between;
    padding: 6px 14px; font-size: 11px; background: var(--panel); border-top: 1px solid var(--border); color: var(--muted);
  }
  .legend { display: flex; flex-wrap: wrap; gap: 10px; }
  .legend-item { display: inline-flex; align-items: center; gap: 5px; }
  .swatch { width: 10px; height: 10px; border-radius: 3px; }
</style>
</head>
<body>
<div class="shell">
  <header>
    <div class="title-group">
      <strong id="model-name"></strong>
      <span id="meta-counts" class="badge"></span>
      <span id="val-badge" class="badge"></span>
    </div>
    <div class="controls">
      <div class="segmented" role="group" aria-label="Diagram view mode">
        <button id="btn-block-view" type="button">Block View</button>
        <button id="btn-process-view" type="button">Process View</button>
      </div>
      <input id="search" type="search" placeholder="Filter blocks..." />
      <button id="zoom-out" type="button">−</button>
      <span id="zoom-label" class="badge">100%</span>
      <button id="zoom-in" type="button">+</button>
      <button id="zoom-fit" type="button">Fit</button>
    </div>
  </header>
  <div class="main">
    <div class="canvas-wrap">
      <div class="subbar">
        <div id="crumbs" class="crumbs"></div>
        <span id="mode-hint" style="color: var(--muted);"></span>
      </div>
      <div id="viewport" class="viewport">
        <svg id="canvas" xmlns="http://www.w3.org/2000/svg"></svg>
      </div>
    </div>
    <aside id="sidebar"></aside>
  </div>
  <footer>
    <div id="legend" class="legend"></div>
    <span>Solid edge: active · Dashed edge: inactive · Orange edge: exception port</span>
  </footer>
</div>

<script id="des-diagram-data" type="application/json">__PAYLOAD__</script>
<script>
(() => {
  const payload = JSON.parse(document.getElementById("des-diagram-data").textContent);
  const { ir, diagnostics, process_views } = payload;

  const KIND_COLORS = {
    source: "#22c55e",
    queue: "#a855f7",
    processor: "#3b82f6",
    sink: "#64748b",
    combiner: "#f59e0b",
    splitter: "#ec4899",
    seize: "#14b8a6",
    release: "#06b6d4",
    takt_line: "#0ea5e9",
    composite: "#6366f1",
  };

  const state = {
    view: payload.default_view === "process" ? "process" : "block",
    scopeStack: [{ label: "root", blueprint: null }],
    selectedBlockId: null,
    selectedStepId: null,
    filter: "",
    zoom: 1,
    panX: 32,
    panY: 32,
  };

  const svg = document.getElementById("canvas");
  const sidebar = document.getElementById("sidebar");
  const crumbsEl = document.getElementById("crumbs");
  const viewport = document.getElementById("viewport");
  const zoomLabel = document.getElementById("zoom-label");
  const modeHint = document.getElementById("mode-hint");
  const btnBlock = document.getElementById("btn-block-view");
  const btnProcess = document.getElementById("btn-process-view");

  document.getElementById("model-name").textContent = ir.name || "Untitled Model";
  const errCount = diagnostics.filter((d) => d.severity === "error").length;
  const warnCount = diagnostics.filter((d) => d.severity === "warning").length;
  const valBadge = document.getElementById("val-badge");
  if (errCount > 0) {
    valBadge.className = "badge err";
    valBadge.textContent = `${errCount} error${errCount === 1 ? "" : "s"}${warnCount ? `, ${warnCount} warn` : ""}`;
  } else if (warnCount > 0) {
    valBadge.className = "badge warn";
    valBadge.textContent = `Valid (${warnCount} warning${warnCount === 1 ? "" : "s"})`;
  } else {
    valBadge.className = "badge ok";
    valBadge.textContent = "Valid";
  }

  const legendEl = document.getElementById("legend");
  Object.entries(KIND_COLORS).forEach(([k, color]) => {
    const span = document.createElement("span");
    span.className = "legend-item";
    span.innerHTML = `<span class="swatch" style="background:${color}"></span>${k}`;
    legendEl.appendChild(span);
  });

  function currentScopeData() {
    const top = state.scopeStack[state.scopeStack.length - 1];
    if (!top.blueprint) {
      return {
        scopeKey: "root",
        blocks: ir.blocks || [],
        edges: ir.edges || [],
        variables: ir.variables || [],
        pools: ir.pools || [],
        schedules: ir.schedules || [],
        globalImports: [],
        poolImports: [],
        isRoot: true,
      };
    }
    const bp = (ir.blueprints || {})[top.blueprint] || {};
    return {
      scopeKey: `bp:${top.blueprint}`,
      blocks: bp.blocks || [],
      edges: bp.edges || [],
      variables: bp.variables || [],
      pools: bp.pools || [],
      schedules: bp.schedules || [],
      globalImports: bp.global_imports || [],
      poolImports: bp.pool_imports || [],
      isRoot: false,
      blueprintName: top.blueprint,
    };
  }

  function blockKindName(b) {
    return (b.kind && b.kind.kind) || "unknown";
  }

  function blockSubtitle(b) {
    const k = b.kind || {};
    switch (k.kind) {
      case "source": return `type=${k.entity_type}${k.max_entities != null ? ` max=${k.max_entities}` : ""}`;
      case "queue": return `cap=${k.capacity != null ? k.capacity : "∞"} · ${(k.discipline && k.discipline.discipline) || "fifo"}`;
      case "processor": return `cap=${k.capacity || 1}${k.schedule ? ` · ${k.schedule}` : ""}${(k.failures || []).length ? ` · ${k.failures.length} fail` : ""}`;
      case "combiner": return `${(k.mode && k.mode.mode) || "container"} (${Object.entries(k.recipe || {}).map(([p, n]) => `${p}:${n}`).join(",")})`;
      case "splitter": return (k.mode && k.mode.mode) || "unpack";
      case "seize":
      case "release": return `pool=${k.pool} ×${k.units || 1}`;
      case "takt_line": return `takt=${k.takt_time} · ${(k.stations || []).length} stn · ${(k.mode && k.mode.mode) || "stop_and_fix"}`;
      case "composite": return `blueprint: ${k.blueprint}`;
      default: return k.kind || "";
    }
  }

  function layoutBlockView(blocks, edges) {
    const NODE_W = 196, NODE_H = 84, COL_GAP = 264, ROW_GAP = 120;
    const inDeg = new Map(), outAdj = new Map();
    blocks.forEach((b) => { inDeg.set(b.id, 0); outAdj.set(b.id, []); });
    edges.forEach((e) => {
      if (inDeg.has(e.from_block) && inDeg.has(e.to_block) && e.from_block !== e.to_block) {
        inDeg.set(e.to_block, inDeg.get(e.to_block) + 1);
        outAdj.get(e.from_block).push(e.to_block);
      }
    });
    const layer = new Map();
    const q = blocks.map((b) => b.id).filter((id) => inDeg.get(id) === 0);
    q.forEach((id) => layer.set(id, 0));
    const visited = new Set();
    while (q.length) {
      const u = q.shift();
      visited.add(u);
      const lu = layer.get(u) || 0;
      (outAdj.get(u) || []).forEach((v) => {
        layer.set(v, Math.max(layer.get(v) || 0, lu + 1));
        inDeg.set(v, inDeg.get(v) - 1);
        if (inDeg.get(v) === 0) q.push(v);
      });
    }
    blocks.forEach((b) => { if (!visited.has(b.id)) layer.set(b.id, layer.get(b.id) || 0); });
    const buckets = new Map();
    blocks.forEach((b) => {
      const l = layer.get(b.id) || 0;
      if (!buckets.has(l)) buckets.set(l, []);
      buckets.get(l).push(b);
    });
    const nodes = new Map();
    Array.from(buckets.entries()).sort((a, b) => a[0] - b[0]).forEach(([l, list]) => {
      list.forEach((b, rowIdx) => {
        const x = b.layout ? Number(b.layout.x) : 40 + l * COL_GAP;
        const y = b.layout ? Number(b.layout.y) : 40 + rowIdx * ROW_GAP;
        nodes.set(b.id, { nodeId: b.id, blockId: b.id, visit: 1, col: l, x, y, w: NODE_W, h: NODE_H, block: b, truncatedLoops: [] });
      });
    });
    const renderEdges = edges.map((e) => ({
      fromNode: e.from_block, toNode: e.to_block, fromPort: e.from_port, toPort: e.to_port, active: e.active !== false,
    }));
    return { nodes, edges: renderEdges, maxCol: 0 };
  }

  function layoutProcessView(scope) {
    const NODE_W = 196, NODE_H = 84, COL_GAP = 264, ROW_GAP = 120;
    const blockById = new Map(scope.blocks.map((b) => [b.id, b]));
    const pv = (process_views && process_views[scope.scopeKey]) || { nodes: [], edges: [] };
    const buckets = new Map();
    let maxCol = 0;
    pv.nodes.forEach((n) => {
      maxCol = Math.max(maxCol, n.col);
      if (!buckets.has(n.col)) buckets.set(n.col, []);
      buckets.get(n.col).push(n);
    });
    const nodes = new Map();
    Array.from(buckets.entries()).sort((a, b) => a[0] - b[0]).forEach(([col, list]) => {
      list.forEach((n, rowIdx) => {
        const block = blockById.get(n.block_id);
        if (!block) return;
        nodes.set(n.step_id, {
          nodeId: n.step_id,
          blockId: n.block_id,
          visit: n.visit,
          col,
          x: 40 + col * COL_GAP,
          y: 64 + rowIdx * ROW_GAP,
          w: NODE_W,
          h: NODE_H,
          block,
          truncatedLoops: n.truncated_loops || [],
        });
      });
    });
    const renderEdges = pv.edges.map((e) => ({
      fromNode: e.from_step, toNode: e.to_step, fromPort: e.from_port, toPort: e.to_port, active: e.active !== false,
    }));
    return { nodes, edges: renderEdges, maxCol };
  }

  function blockDiagSeverity(blockId) {
    let sev = null;
    for (const d of diagnostics) {
      const p = String(d.path || "");
      if (p === blockId || p.startsWith(`${blockId}.`) || p.startsWith(`${blockId}/`) || p.includes(`.${blockId}.`) || p.endsWith(`.${blockId}`)) {
        if (d.severity === "error") return "error";
        sev = "warning";
      }
    }
    return sev;
  }

  function svgEl(tag, attrs = {}) {
    const el = document.createElementNS("http://www.w3.org/2000/svg", tag);
    Object.entries(attrs).forEach(([k, v]) => { if (v != null) el.setAttribute(k, String(v)); });
    return el;
  }

  function render() {
    const scope = currentScopeData();
    const isProcess = state.view === "process";
    btnBlock.className = isProcess ? "" : "active";
    btnProcess.className = isProcess ? "active" : "";
    modeHint.textContent = isProcess
      ? "Process View (VSM): strictly left-to-right steps; reused blocks repeat with ×N badge · 2× click composite to drill in"
      : "Block View: each block shown once with all edges · 2× click composite to drill in";

    const graph = isProcess ? layoutProcessView(scope) : layoutBlockView(scope.blocks, scope.edges);
    document.getElementById("meta-counts").textContent = isProcess
      ? `${graph.nodes.size} steps (${scope.blocks.length} blocks) · ${graph.edges.length} links`
      : `${scope.blocks.length} blocks · ${scope.edges.length} edges`;

    crumbsEl.innerHTML = "";
    state.scopeStack.forEach((entry, idx) => {
      if (idx > 0) {
        const sep = document.createElement("span");
        sep.textContent = "/";
        sep.style.color = "var(--muted)";
        crumbsEl.appendChild(sep);
      }
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = idx === state.scopeStack.length - 1 ? "crumb active" : "crumb";
      btn.textContent = entry.blueprint ? `${entry.label} (${entry.blueprint})` : entry.label;
      btn.onclick = () => {
        state.scopeStack = state.scopeStack.slice(0, idx + 1);
        state.selectedBlockId = null;
        state.selectedStepId = null;
        render();
      };
      crumbsEl.appendChild(btn);
    });

    svg.innerHTML = "";
    const defs = svgEl("defs");
    [["arrow-active", "#38bdf8"], ["arrow-inactive", "#64748b"], ["arrow-exc", "#f59e0b"]].forEach(([id, fill]) => {
      const m = svgEl("marker", { id, viewBox: "0 0 10 10", refX: 9, refY: 5, markerWidth: 6, markerHeight: 6, orient: "auto-start-reverse" });
      m.appendChild(svgEl("path", { d: "M 0 0 L 10 5 L 0 10 z", fill }));
      defs.appendChild(m);
    });
    svg.appendChild(defs);

    const gRoot = svgEl("g", { transform: `translate(${state.panX}, ${state.panY}) scale(${state.zoom})` });
    svg.appendChild(gRoot);

    // Step column headers in Process View (VSM)
    if (isProcess && graph.nodes.size > 0) {
      for (let c = 0; c <= graph.maxCol; c++) {
        const x = 40 + c * 264;
        const hdr = svgEl("text", { x: x + 98, y: 36, fill: "#64748b", "font-size": 11, "font-weight": 600, "text-anchor": "middle" });
        hdr.textContent = `STEP ${c + 1}`;
        gRoot.appendChild(hdr);
      }
    }

    const filterLower = state.filter.trim().toLowerCase();

    // Edges
    graph.edges.forEach((e) => {
      const from = graph.nodes.get(e.fromNode);
      const to = graph.nodes.get(e.toNode);
      if (!from || !to) return;
      const fromPortSpec = (from.block.ports || []).find((p) => p.name === e.fromPort);
      const isExc = Boolean(fromPortSpec && fromPortSpec.is_exception);
      const x1 = from.x + from.w;
      const y1 = from.y + from.h / 2;
      const x2 = to.x;
      const y2 = to.y + to.h / 2;
      const dx = Math.max(48, Math.abs(x2 - x1) * 0.45);
      const d = x2 >= x1
        ? `M ${x1} ${y1} C ${x1 + dx} ${y1}, ${x2 - dx} ${y2}, ${x2} ${y2}`
        : `M ${x1} ${y1} C ${x1 + 60} ${y1 - 70}, ${x2 - 60} ${y2 - 70}, ${x2} ${y2}`;
      const stroke = isExc ? "#f59e0b" : e.active ? "#38bdf8" : "#64748b";
      gRoot.appendChild(svgEl("path", {
        d,
        fill: "none",
        stroke,
        "stroke-width": e.active ? 2.2 : 1.5,
        "stroke-dasharray": e.active ? null : "6 5",
        opacity: e.active ? 0.92 : 0.45,
        "marker-end": `url(#${isExc ? "arrow-exc" : e.active ? "arrow-active" : "arrow-inactive"})`,
      }));
      const lx = (x1 + x2) / 2;
      const ly = (y1 + y2) / 2 - (x2 >= x1 ? 6 : 42);
      const lbl = svgEl("text", { x: lx, y: ly, fill: "#94a3b8", "font-size": 10, "text-anchor": "middle" });
      lbl.textContent = `${e.fromPort} → ${e.toPort}`;
      gRoot.appendChild(lbl);
    });

    // Nodes
    graph.nodes.forEach((n) => {
      const { x, y, w, h, block } = n;
      const kind = blockKindName(block);
      const color = KIND_COLORS[kind] || "#94a3b8";
      const sev = blockDiagSeverity(block.id);
      const selected = state.selectedStepId === n.nodeId;
      const dimmed = filterLower && !block.id.toLowerCase().includes(filterLower) && !kind.includes(filterLower);

      const g = svgEl("g", {
        transform: `translate(${x}, ${y})`,
        style: `cursor:pointer; opacity:${dimmed ? 0.25 : 1}`,
      });
      const stroke = selected ? "#38bdf8" : sev === "error" ? "#ef4444" : sev === "warning" ? "#f59e0b" : color;
      g.appendChild(svgEl("rect", {
        width: w, height: h, rx: 10, fill: "#1e293b", stroke, "stroke-width": selected || sev ? 2.6 : 1.8,
        "stroke-dasharray": block.enabled === false ? "5 4" : null,
      }));
      g.appendChild(svgEl("rect", { width: 8, height: h, rx: 4, fill: color }));

      const labelText = isProcess && n.visit > 1 ? `${block.id} ×${n.visit}` : block.id;
      const title = svgEl("text", { x: 16, y: 24, fill: "#f8fafc", "font-size": 13, "font-weight": 600 });
      title.textContent = labelText.slice(0, 22);
      g.appendChild(title);

      if (isProcess && n.truncatedLoops.length > 0) {
        const badge = svgEl("text", { x: w - 10, y: 22, fill: "#f59e0b", "font-size": 11, "font-weight": 700, "text-anchor": "end" });
        badge.textContent = `↺ ${n.truncatedLoops.join(",")}`.slice(0, 12);
        g.appendChild(badge);
      }

      const kindEl = svgEl("text", { x: 16, y: 42, fill: color, "font-size": 10, "font-weight": 600 });
      kindEl.textContent = kind.toUpperCase() + (block.enabled === false ? " · DISABLED" : "");
      g.appendChild(kindEl);

      const sub = svgEl("text", { x: 16, y: 58, fill: "#cbd5e1", "font-size": 10 });
      sub.textContent = blockSubtitle(block).slice(0, 28);
      g.appendChild(sub);

      const ports = block.ports || [];
      const inPorts = ports.filter((p) => p.direction === "input").map((p) => p.name);
      const outPorts = ports.filter((p) => p.direction === "output").map((p) => p.name);
      const pLine = svgEl("text", { x: 16, y: 74, fill: "#94a3b8", "font-size": 9 });
      pLine.textContent = `in:[${inPorts.join(",")}]  out:[${outPorts.join(",")}]`.slice(0, 32);
      g.appendChild(pLine);

      g.onclick = (ev) => {
        ev.stopPropagation();
        state.selectedBlockId = block.id;
        state.selectedStepId = n.nodeId;
        render();
      };
      if (kind === "composite" && block.kind && block.kind.blueprint) {
        g.ondblclick = (ev) => {
          ev.stopPropagation();
          state.scopeStack.push({ label: block.id, blueprint: block.kind.blueprint });
          state.selectedBlockId = null;
          state.selectedStepId = null;
          render();
        };
      }
      gRoot.appendChild(g);
    });

    renderSidebar(scope);
    zoomLabel.textContent = `${Math.round(state.zoom * 100)}%`;
  }

  function renderSidebar(scope) {
    sidebar.innerHTML = "";
    const selected = scope.blocks.find((b) => b.id === state.selectedBlockId);

    const h1 = document.createElement("h3");
    h1.textContent = selected ? `Block: ${selected.id}` : "Model Overview";
    sidebar.appendChild(h1);

    const box = document.createElement("div");
    box.className = "box";
    if (selected) {
      const kind = blockKindName(selected);
      const dl = document.createElement("dl");
      dl.className = "kv";
      const rows = [
        ["Kind", kind],
        ["Enabled", String(selected.enabled !== false)],
        ["Config", blockSubtitle(selected)],
        ["Ports", (selected.ports || []).map((p) => `${p.name}(${p.direction}${p.entity_type ? ":" + p.entity_type : ""})`).join(", ") || "—"],
      ];
      rows.forEach(([k, v]) => {
        const dt = document.createElement("dt"); dt.textContent = k;
        const dd = document.createElement("dd"); dd.textContent = v;
        dl.append(dt, dd);
      });
      box.appendChild(dl);
      if (kind === "composite" && selected.kind && selected.kind.blueprint) {
        const btn = document.createElement("button");
        btn.type = "button";
        btn.style.marginTop = "8px";
        btn.textContent = `Open blueprint "${selected.kind.blueprint}" →`;
        btn.onclick = () => {
          state.scopeStack.push({ label: selected.id, blueprint: selected.kind.blueprint });
          state.selectedBlockId = null;
          state.selectedStepId = null;
          render();
        };
        box.appendChild(btn);
      }
    } else {
      const dl = document.createElement("dl");
      dl.className = "kv";
      const rows = [
        ["View", state.view === "process" ? "Process View (VSM)" : "Block View"],
        ["Scope", scope.isRoot ? "root" : `blueprint:${scope.blueprintName}`],
        ["Variables", (scope.variables || []).map((v) => `${v.name}:${v.var_type}`).join(", ") || "—"],
        ["Pools", (scope.pools || []).map((p) => `${p.name}(${p.capacity})`).join(", ") || "—"],
        ["Schedules", (scope.schedules || []).map((s) => s.id).join(", ") || "—"],
      ];
      if (!scope.isRoot) {
        rows.push(["Global imports", (scope.globalImports || []).join(", ") || "—"]);
        rows.push(["Pool imports", (scope.poolImports || []).join(", ") || "—"]);
      } else {
        rows.push(["Blueprints", Object.keys(ir.blueprints || {}).join(", ") || "—"]);
        rows.push(["Scheduled cmds", String((ir.scheduled_commands || []).length)]);
      }
      rows.forEach(([k, v]) => {
        const dt = document.createElement("dt"); dt.textContent = k;
        const dd = document.createElement("dd"); dd.textContent = v;
        dl.append(dt, dd);
      });
      box.appendChild(dl);
    }
    sidebar.appendChild(box);

    if (diagnostics.length > 0) {
      const hd = document.createElement("h3");
      hd.textContent = `Validation Diagnostics (${diagnostics.length})`;
      sidebar.appendChild(hd);
      diagnostics.forEach((d) => {
        const div = document.createElement("div");
        div.className = d.severity === "warning" ? "diag warning" : "diag";
        div.innerHTML = `<div><span class="diag-code">${d.code_str || ""}</span> · ${d.path || ""}</div>` +
          `<div>${d.message || ""}</div>` +
          (d.hint ? `<div class="diag-hint">Hint: ${d.hint}</div>` : "");
        sidebar.appendChild(div);
      });
    }
  }

  btnBlock.onclick = () => { state.view = "block"; state.selectedStepId = null; render(); };
  btnProcess.onclick = () => { state.view = "process"; state.selectedStepId = null; render(); };

  let dragging = false, sx = 0, sy = 0;
  viewport.addEventListener("mousedown", (e) => { dragging = true; sx = e.clientX - state.panX; sy = e.clientY - state.panY; });
  window.addEventListener("mousemove", (e) => {
    if (!dragging) return;
    state.panX = e.clientX - sx;
    state.panY = e.clientY - sy;
    render();
  });
  window.addEventListener("mouseup", () => { dragging = false; });
  viewport.addEventListener("wheel", (e) => {
    e.preventDefault();
    state.zoom = Math.max(0.3, Math.min(2.5, state.zoom * (e.deltaY < 0 ? 1.1 : 0.9)));
    render();
  }, { passive: false });
  svg.addEventListener("click", () => { state.selectedBlockId = null; state.selectedStepId = null; render(); });

  document.getElementById("zoom-in").onclick = () => { state.zoom = Math.min(2.5, state.zoom + 0.15); render(); };
  document.getElementById("zoom-out").onclick = () => { state.zoom = Math.max(0.3, state.zoom - 0.15); render(); };
  document.getElementById("zoom-fit").onclick = () => { state.zoom = 1; state.panX = 32; state.panY = 32; render(); };
  document.getElementById("search").oninput = (e) => { state.filter = e.target.value; render(); };

  render();
})();
</script>
</body>
</html>
"""
