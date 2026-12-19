import type {
  BlockStateKind,
  VizBlockSnapshot,
  VizBundle,
  VizEntitySummary,
  VizEventDelta,
  VizPoolSnapshot,
} from "../types/vizBundle";

export interface ReplayState {
  tick: number;
  keyframeUsedTick: number;
  deltasApplied: number;
  blocks: Record<string, VizBlockSnapshot>;
  pools: Record<string, VizPoolSnapshot>;
  activeEdges: Set<string>;
  entities: VizEntitySummary[];
  recentTransfers: Array<{
    entity_id: number;
    entity_type: string;
    from_block: string;
    to_block: string;
    tick: number;
  }>;
  recentExceptions: Array<{
    tick: number;
    block: string;
    code: string;
    message: string;
  }>;
}

export interface ModuleRollupStats {
  path: string;
  blockCount: number;
  totalEntries: number;
  totalExits: number;
  totalOccupancy: number;
  avgUtilization: number;
  avgEffectiveEfficiency: number;
  avgAvailability: number;
  avgOee: number;
  maxBlockedRatio: number;
  maxStarvedRatio: number;
  maxDownRatio: number;
  dominantState: BlockStateKind;
}

export function edgeKey(
  fromBlock: string,
  fromPort: string,
  toBlock: string,
  toPort: string,
): string {
  return `${fromBlock}:${fromPort}->${toBlock}:${toPort}`;
}

export function validateBundle(raw: unknown): VizBundle {
  if (!raw || typeof raw !== "object") {
    throw new Error("VizBundle must be a JSON object.");
  }
  const obj = raw as Partial<VizBundle>;
  if (typeof obj.schema_version !== "string" || !obj.schema_version.startsWith("1.")) {
    throw new Error(
      `Unsupported VizBundle schema_version: ${String(obj.schema_version)} (expected 1.x).`,
    );
  }
  if (!obj.topology || !Array.isArray(obj.topology.blocks) || !Array.isArray(obj.topology.edges)) {
    throw new Error("VizBundle is missing required topology.blocks or topology.edges.");
  }
  if (!Array.isArray(obj.keyframes) || !Array.isArray(obj.events) || !Array.isArray(obj.module_tree)) {
    throw new Error("VizBundle is missing keyframes, events, or module_tree arrays.");
  }
  return obj as VizBundle;
}

function findNearestKeyframeIndex(bundle: VizBundle, targetTick: number): number {
  const kfs = bundle.keyframes;
  if (kfs.length === 0) return -1;
  let lo = 0;
  let hi = kfs.length - 1;
  let ans = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (kfs[mid].tick <= targetTick) {
      ans = mid;
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }
  return ans;
}

function findFirstEventIndexAtOrAfter(events: VizEventDelta[], minTick: number): number {
  let lo = 0;
  let hi = events.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (events[mid].tick < minTick) {
      lo = mid + 1;
    } else {
      hi = mid;
    }
  }
  return lo;
}

export function seekToTick(bundle: VizBundle, rawTargetTick: number): ReplayState {
  const targetTick = Math.max(0, Math.min(rawTargetTick, bundle.end_tick));
  const blocks: Record<string, VizBlockSnapshot> = {};
  const pools: Record<string, VizPoolSnapshot> = {};
  const activeEdges = new Set<string>();
  const entityMap = new Map<number, VizEntitySummary>();
  const recentTransfers: ReplayState["recentTransfers"] = [];
  const recentExceptions: ReplayState["recentExceptions"] = [];

  for (const tb of bundle.topology.blocks) {
    blocks[tb.path] = {
      path: tb.path,
      state: "idle",
      occupancy: 0,
      capacity: tb.capacity ?? null,
      entries: 0,
      exits: 0,
      utilization: 0,
      effective_efficiency: 0,
      availability: 1,
      oee: 0,
      blocked_ratio: 0,
      starved_ratio: 0,
      down_ratio: 0,
      latency_avg: null,
    };
  }
  for (const e of bundle.topology.edges) {
    if (e.active) {
      activeEdges.add(edgeKey(e.from_block, e.from_port, e.to_block, e.to_port));
    }
  }

  const kfIdx = findNearestKeyframeIndex(bundle, targetTick);
  let startTick = bundle.scope.start_tick;
  let keyframeUsedTick = 0;

  if (kfIdx >= 0) {
    const kf = bundle.keyframes[kfIdx];
    keyframeUsedTick = kf.tick;
    startTick = kf.tick;
    activeEdges.clear();
    for (const bs of kf.blocks) {
      blocks[bs.path] = { ...bs };
    }
    for (const ps of kf.pools) {
      pools[ps.key] = { ...ps };
    }
    for (const [fb, fp, tb, tp] of kf.active_edges) {
      activeEdges.add(edgeKey(fb, fp, tb, tp));
    }
    for (const ent of kf.entities) {
      entityMap.set(ent.entity_id, { ...ent });
    }
  }

  let deltasApplied = 0;
  const firstEventIdx = findFirstEventIndexAtOrAfter(bundle.events, startTick);
  for (let i = firstEventIdx; i < bundle.events.length; i += 1) {
    const ev = bundle.events[i];
    if (ev.tick > targetTick) {
      break;
    }
    deltasApplied += 1;
    switch (ev.kind) {
      case "entity_created":
        entityMap.set(ev.entity_id, {
          entity_id: ev.entity_id,
          entity_type: ev.entity_type,
          block: ev.block,
        });
        break;
      case "entity_transfer":
        entityMap.set(ev.entity_id, {
          entity_id: ev.entity_id,
          entity_type: ev.entity_type,
          block: ev.to_block,
        });
        if (targetTick - ev.tick <= Math.max(10, bundle.scope.keyframe_interval / 4)) {
          recentTransfers.push({
            entity_id: ev.entity_id,
            entity_type: ev.entity_type,
            from_block: ev.from_block,
            to_block: ev.to_block,
            tick: ev.tick,
          });
        }
        break;
      case "entity_exited":
        entityMap.delete(ev.entity_id);
        break;
      case "state_changed": {
        const cur = blocks[ev.block];
        if (cur) {
          cur.state = ev.state;
          cur.occupancy = ev.occupancy;
        }
        break;
      }
      case "edge_toggled": {
        const key = edgeKey(ev.from_block, ev.from_port, ev.to_block, ev.to_port);
        if (ev.active) {
          activeEdges.add(key);
        } else {
          activeEdges.delete(key);
        }
        break;
      }
      case "pool_changed":
        pools[ev.key] = {
          key: ev.key,
          capacity: ev.capacity,
          in_use: ev.in_use,
          waiting: ev.waiting,
        };
        break;
      case "exception_raised":
        recentExceptions.push({
          tick: ev.tick,
          block: ev.block,
          code: ev.code,
          message: ev.message,
        });
        break;
      case "capacity_changed": {
        const cur = blocks[ev.block];
        if (cur) {
          cur.capacity = ev.capacity ?? null;
        }
        break;
      }
    }
  }

  return {
    tick: targetTick,
    keyframeUsedTick,
    deltasApplied,
    blocks,
    pools,
    activeEdges,
    entities: Array.from(entityMap.values()),
    recentTransfers: recentTransfers.slice(-24),
    recentExceptions: recentExceptions.slice(-12),
  };
}

const STATE_PRIORITY: BlockStateKind[] = [
  "down",
  "blocked",
  "disabled",
  "off_shift",
  "busy",
  "starved",
  "idle",
];

export function computeModuleRollup(
  state: ReplayState,
  bundle: VizBundle,
  modulePath: string,
): ModuleRollupStats {
  const prefix = modulePath === "root" ? "" : `${modulePath}/`;
  const matching = bundle.topology.blocks.filter(
    (b) => modulePath === "root" || b.path.startsWith(prefix) || b.module === modulePath,
  );
  const snaps = matching.map((b) => state.blocks[b.path]).filter(Boolean);
  const n = snaps.length || 1;

  let dominantState: BlockStateKind = "idle";
  for (const candidate of STATE_PRIORITY) {
    if (snaps.some((s) => s.state === candidate)) {
      dominantState = candidate;
      break;
    }
  }

  return {
    path: modulePath,
    blockCount: snaps.length,
    totalEntries: snaps.reduce((a, s) => a + s.entries, 0),
    totalExits: snaps.reduce((a, s) => a + s.exits, 0),
    totalOccupancy: snaps.reduce((a, s) => a + s.occupancy, 0),
    avgUtilization: snaps.reduce((a, s) => a + s.utilization, 0) / n,
    avgEffectiveEfficiency: snaps.reduce((a, s) => a + s.effective_efficiency, 0) / n,
    avgAvailability: snaps.reduce((a, s) => a + s.availability, 0) / n,
    avgOee: snaps.reduce((a, s) => a + s.oee, 0) / n,
    maxBlockedRatio: snaps.reduce((a, s) => Math.max(a, s.blocked_ratio), 0),
    maxStarvedRatio: snaps.reduce((a, s) => Math.max(a, s.starved_ratio), 0),
    maxDownRatio: snaps.reduce((a, s) => Math.max(a, s.down_ratio), 0),
    dominantState,
  };
}
