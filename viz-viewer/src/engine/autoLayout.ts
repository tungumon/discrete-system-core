import type { ModuleNode, VizBundle } from "../types/vizBundle";
import { edgeKey } from "./replayEngine";

export interface LayoutNode {
  id: string;
  label: string;
  kind: string;
  isComposite: boolean;
  x: number;
  y: number;
  width: number;
  height: number;
  memberBlocks: string[];
}

export interface LayoutEdge {
  id: string;
  fromNode: string;
  toNode: string;
  rawKeys: string[];
  initiallyActive: boolean;
  staticLink?: boolean;
  boundaryLabel?: string;
}

export interface ScopeGraphLayout {
  modulePath: string;
  nodes: LayoutNode[];
  edges: LayoutEdge[];
  width: number;
  height: number;
  lanes?: { label: string; y: number; height: number }[];
}

const NODE_W = 156;
const NODE_H = 68;
const COL_GAP = 220;
const ROW_GAP = 104;
const PAD_X = 60;
const PAD_Y = 56;

function findModule(bundle: VizBundle, path: string): ModuleNode | undefined {
  return bundle.module_tree.find((m) => m.path === path);
}

function ownerNodeInScope(
  blockPath: string,
  currentModule: string,
  childModules: string[],
  directBlocks: Set<string>,
): string | null {
  if (directBlocks.has(blockPath)) {
    return blockPath;
  }
  for (const child of childModules) {
    if (blockPath.startsWith(`${child}/`)) {
      return child;
    }
  }
  if (currentModule === "root") {
    return null;
  }
  return null;
}

export function layoutScopeGraph(bundle: VizBundle, currentModulePath: string): ScopeGraphLayout {
  const mod = findModule(bundle, currentModulePath);
  const directBlocks = new Set<string>();
  const childModules: string[] = [];

  if (mod) {
    for (const bp of mod.direct_blocks) {
      if (bundle.topology.blocks.some((b) => b.path === bp)) {
        directBlocks.add(bp);
      }
    }
    for (const cm of mod.child_modules) {
      if (bundle.topology.blocks.some((b) => b.path.startsWith(`${cm}/`))) {
        childModules.push(cm);
      }
    }
  } else {
    // Fallback if bundle is scoped strictly beneath root.
    for (const b of bundle.topology.blocks) {
      directBlocks.add(b.path);
    }
  }

  const nodeDrafts = new Map<
    string,
    {
      id: string;
      label: string;
      kind: string;
      isComposite: boolean;
      hint?: { x: number; y: number } | null;
      memberBlocks: string[];
    }
  >();

  for (const bp of directBlocks) {
    const tb = bundle.topology.blocks.find((b) => b.path === bp)!;
    const parts = bp.split("/");
    nodeDrafts.set(bp, {
      id: bp,
      label: parts[parts.length - 1],
      kind: tb.kind,
      isComposite: false,
      hint: tb.layout,
      memberBlocks: [bp],
    });
  }

  for (const cm of childModules) {
    const cmNode = findModule(bundle, cm);
    const parts = cm.split("/");
    const members = bundle.topology.blocks
      .filter((b) => b.path.startsWith(`${cm}/`))
      .map((b) => b.path);
    nodeDrafts.set(cm, {
      id: cm,
      label: `${parts[parts.length - 1]} (${cmNode?.blueprint ?? "Module"})`,
      kind: "composite",
      isComposite: true,
      hint: null,
      memberBlocks: members,
    });
  }

  // Collapse edges onto nodes visible in this scope.
  const edgeMap = new Map<string, LayoutEdge>();
  for (const e of bundle.topology.edges) {
    const fromN = ownerNodeInScope(e.from_block, currentModulePath, childModules, directBlocks);
    const toN = ownerNodeInScope(e.to_block, currentModulePath, childModules, directBlocks);
    if (!fromN || !toN || fromN === toN) continue;
    const aggId = `${fromN}->${toN}`;
    const rawKey = edgeKey(e.from_block, e.from_port, e.to_block, e.to_port);
    const existing = edgeMap.get(aggId);
    if (existing) {
      existing.rawKeys.push(rawKey);
      existing.initiallyActive = existing.initiallyActive || e.active;
    } else {
      edgeMap.set(aggId, {
        id: aggId,
        fromNode: fromN,
        toNode: toN,
        rawKeys: [rawKey],
        initiallyActive: e.active,
      });
    }
  }
  const edges = Array.from(edgeMap.values());

  // Deterministic longest-path layering (cycle-safe).
  const inDegree = new Map<string, number>();
  const outgoing = new Map<string, string[]>();
  for (const id of nodeDrafts.keys()) {
    inDegree.set(id, 0);
    outgoing.set(id, []);
  }
  for (const e of edges) {
    inDegree.set(e.toNode, (inDegree.get(e.toNode) ?? 0) + 1);
    outgoing.get(e.fromNode)?.push(e.toNode);
  }

  const layer = new Map<string, number>();
  const queue = Array.from(nodeDrafts.keys())
    .sort()
    .filter((id) => (inDegree.get(id) ?? 0) === 0);
  for (const id of queue) layer.set(id, 0);

  const visited = new Set<string>();
  while (queue.length > 0) {
    const cur = queue.shift()!;
    visited.add(cur);
    const curLayer = layer.get(cur) ?? 0;
    for (const nxt of outgoing.get(cur) ?? []) {
      layer.set(nxt, Math.max(layer.get(nxt) ?? 0, curLayer + 1));
      const rem = (inDegree.get(nxt) ?? 1) - 1;
      inDegree.set(nxt, rem);
      if (rem === 0) queue.push(nxt);
    }
  }
  for (const id of Array.from(nodeDrafts.keys()).sort()) {
    if (!visited.has(id)) {
      layer.set(id, layer.get(id) ?? 0);
    }
  }

  const byLayer = new Map<number, string[]>();
  for (const [id, l] of layer.entries()) {
    const bucket = byLayer.get(l) ?? [];
    bucket.push(id);
    byLayer.set(l, bucket);
  }

  const nodes: LayoutNode[] = [];
  let maxX = 480;
  let maxY = 260;

  for (const [l, ids] of Array.from(byLayer.entries()).sort((a, b) => a[0] - b[0])) {
    ids.sort();
    ids.forEach((id, rowIdx) => {
      const draft = nodeDrafts.get(id)!;
      const x = draft.hint ? draft.hint.x : PAD_X + l * COL_GAP;
      const y = draft.hint ? draft.hint.y : PAD_Y + rowIdx * ROW_GAP;
      maxX = Math.max(maxX, x + NODE_W + PAD_X);
      maxY = Math.max(maxY, y + NODE_H + PAD_Y);
      nodes.push({
        id: draft.id,
        label: draft.label,
        kind: draft.kind,
        isComposite: draft.isComposite,
        x,
        y,
        width: NODE_W,
        height: NODE_H,
        memberBlocks: draft.memberBlocks,
      });
    });
  }

  return {
    modulePath: currentModulePath,
    nodes,
    edges,
    width: maxX,
    height: maxY,
  };
}
