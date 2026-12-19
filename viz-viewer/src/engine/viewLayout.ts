import type { DependencyExpr, DiagramView, EdgeSpec, VizBundle, VizTopologyBlock } from "../types/vizBundle";
import { layoutScopeGraph, type ScopeGraphLayout } from "./autoLayout";

function inScope(path: string, scope: string) {
  return scope === "root" || path.startsWith(`${scope}/`);
}

function layoutParts(bundle: VizBundle, scope: string, blocks: VizTopologyBlock[], edges: EdgeSpec[]) {
  return layoutScopeGraph({
    ...bundle,
    topology: { ...bundle.topology, blocks, edges },
    module_tree: [{ path: scope, blueprint: scope, child_modules: [], direct_blocks: blocks.map((block) => block.path) }],
  }, scope);
}

function systemLayout(bundle: VizBundle, scope: string) {
  const blocks = bundle.topology.blocks.filter((block) => inScope(block.path, scope));
  const layout = layoutParts(bundle, scope, blocks.map((block) => ({ ...block, layout: null })), bundle.topology.edges);
  const metadata = new Map(blocks.map((block) => [block.path, block]));
  const lanes: NonNullable<ScopeGraphLayout["lanes"]> = [];
  let laneY = 24;
  for (const domain of ["workflow", "software", "physical", "human", "external", "untagged"]) {
    const members = layout.nodes.filter((node) => (metadata.get(node.id)?.domain ?? "untagged") === domain);
    if (!members.length) continue;
    const rows = new Map<number, number>();
    let rowsInLane = 1;
    for (const member of members) {
      const row = rows.get(member.x) ?? 0;
      member.y = laneY + 36 + row * 108;
      rows.set(member.x, row + 1);
      rowsInLane = Math.max(row + 1, rowsInLane);
    }
    const height = 28 + rowsInLane * 108;
    lanes.push({ label: domain[0].toUpperCase() + domain.slice(1), y: laneY, height });
    laneY += height + 12;
  }
  for (const edge of layout.edges) {
    if (metadata.get(edge.fromNode)?.domain !== metadata.get(edge.toNode)?.domain) {
      const contract = bundle.topology.edges.find((candidate) =>
        candidate.from_block === edge.fromNode && candidate.to_block === edge.toNode)?.boundary_contract;
      edge.boundaryLabel = contract?.protocol ?? "Flow boundary";
    }
  }
  for (const signal of blocks.filter((block) => block.kind === "signal" && block.signal_channel)) {
    for (const awaiting of blocks.filter((block) =>
      block.kind === "await" && block.signal_channel === signal.signal_channel && block.domain !== signal.domain)) {
      const channel = signal.signal_channel!;
      const protocol = bundle.signal_contracts?.[channel]?.protocol;
      layout.edges.push({
        id: `signal-${signal.path}->${awaiting.path}`,
        fromNode: signal.path,
        toNode: awaiting.path,
        rawKeys: [],
        initiallyActive: true,
        staticLink: true,
        boundaryLabel: protocol ? `${channel} (${protocol})` : channel,
      });
    }
  }
  return { ...layout, lanes, height: Math.max(260, laneY) };
}

function dependencyLayout(bundle: VizBundle, scope: string) {
  const blocks = new Map<string, VizTopologyBlock>();
  const labels = new Map<string, string>();
  const modulePaths = new Set(bundle.module_tree.map((module) => module.path));
  const topology = new Map(bundle.topology.blocks.map((block) => [block.path, block]));
  const edges: EdgeSpec[] = [];
  const addNode = (path: string, kind: string, label?: string) => {
    if (!blocks.has(path)) {
      blocks.set(path, { path, kind, module: scope, ports: [] });
    }
    if (label) labels.set(path, label);
    return path;
  };
  const addPath = (path: string) => addNode(path,
    modulePaths.has(path) ? "composite" : topology.get(path)?.kind ?? "step", path);
  const connect = (from: string, to: string) => edges.push({
    from_block: from, from_port: "out", to_block: to, to_port: "in", active: true,
  });
  const addExpr = (expr: DependencyExpr, id: string): string => {
    if (expr.kind === "step_completed") return addPath(expr.path);
    const gate = `\u0000dependency/${id}`;
    switch (expr.kind) {
      case "all_of":
      case "any_of":
      case "at_least": {
        const children = expr.kind === "at_least" ? expr.of : expr.rules;
        const label = expr.kind === "at_least" ? `≥${expr.k}/${children.length}` : expr.kind === "all_of" ? "AND" : "OR";
        addNode(gate, "prerequisite", label);
        children.forEach((child, index) => connect(addExpr(child, `${id}/${index}`), gate));
        break;
      }
      case "not":
        addNode(gate, "prerequisite", "NOT");
        connect(addExpr(expr.rule, `${id}/0`), gate);
        break;
      case "conflicts_with":
        addNode(gate, "prerequisite", "CONFLICTS");
        connect(addPath(expr.path), gate);
        break;
      case "signal_received":
        addNode(gate, "prerequisite", `Signal · ${expr.channel}`);
        for (const block of topology.values()) {
          if (block.kind === "signal" && block.signal_channel === expr.channel) connect(addPath(block.path), gate);
        }
        break;
      case "expr_guard":
        addNode(gate, "prerequisite", "Expression guard");
        break;
    }
    return gate;
  };
  (bundle.dependencies ?? []).forEach((rule, index) => {
    if (rule.target === scope || inScope(rule.target, scope)) {
      connect(addExpr(rule.requires, String(index)), addPath(rule.target));
    }
  });
  const layout = layoutParts(bundle, scope, [...blocks.values()], edges);
  return {
    ...layout,
    nodes: layout.nodes.map((node) => ({
      ...node,
      label: labels.get(node.id) ?? node.label,
      isComposite: modulePaths.has(node.id),
    })),
    edges: layout.edges.map((edge) => ({ ...edge, staticLink: true })),
  };
}

export function layoutView(bundle: VizBundle, scope: string, view: DiagramView): ScopeGraphLayout {
  switch (view) {
    case "module": return layoutScopeGraph(bundle, scope);
    case "system": return systemLayout(bundle, scope);
    case "part": return layoutParts(bundle, scope,
      bundle.topology.blocks.filter((block) => inScope(block.path, scope)), bundle.topology.edges);
    case "dependency": return dependencyLayout(bundle, scope);
  }
}

export function dependencyHighlights(layout: ScopeGraphLayout, selected: string) {
  const related = new Set([selected]);
  const links = new Set<string>();
  for (const [source, target] of [["fromNode", "toNode"], ["toNode", "fromNode"]] as const) {
    const direction = new Map<string, typeof layout.edges>();
    for (const edge of layout.edges) {
      const outgoing = direction.get(edge[source]) ?? [];
      outgoing.push(edge);
      direction.set(edge[source], outgoing);
    }
    const visited = new Set([selected]);
    const frontier = [selected];
    for (const node of frontier) {
      for (const edge of direction.get(node) ?? []) {
        links.add(edge.id);
        related.add(edge[target]);
        if (!visited.has(edge[target])) {
          visited.add(edge[target]);
          frontier.push(edge[target]);
        }
      }
    }
  }
  return { related, links };
}
