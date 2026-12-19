import { describe, expect, it } from "vitest";
import type { VizBundle, VizKeyframe } from "../types/vizBundle";
import { seekToTick, validateBundle } from "./replayEngine";

function makeLargeBundle(): VizBundle {
  const keyframes: VizKeyframe[] = [];
  for (let tick = 0; tick <= 500000; tick += 10000) {
    keyframes.push({
      tick,
      blocks: [
        {
          path: "proc",
          state: tick === 490000 ? "busy" : "idle",
          occupancy: tick === 490000 ? 1 : 0,
          capacity: 1,
          entries: tick / 1000,
          exits: tick / 1000,
          utilization: 0.5,
          effective_efficiency: 0.7,
          availability: 0.95,
          oee: 0.65,
          blocked_ratio: 0.1,
          starved_ratio: 0.2,
          down_ratio: 0.05,
          latency_avg: 12,
        },
      ],
      pools: [{ key: "global::ops", capacity: 2, in_use: 0, waiting: 0 }],
      active_edges: [["src", "out", "proc", "in"]],
      entities: [],
    });
  }
  return {
    schema_version: "1.0.0",
    model_name: "seek_bench",
    end_tick: 500000,
    scope: { start_tick: 0, end_tick: 500000, keyframe_interval: 10000 },
    topology: {
      blocks: [
        { path: "src", kind: "source", module: "root", ports: ["out"] },
        { path: "proc", kind: "processor", module: "root", capacity: 1, ports: ["in", "out"] },
        { path: "alt", kind: "processor", module: "root", capacity: 1, ports: ["in", "out"] },
      ],
      edges: [
        { from_block: "src", from_port: "out", to_block: "proc", to_port: "in", active: true },
        { from_block: "src", from_port: "out", to_block: "alt", to_port: "in", active: false },
      ],
      pools: ["global::ops"],
    },
    module_tree: [
      { path: "root", blueprint: "root", child_modules: [], direct_blocks: ["src", "proc", "alt"] },
    ],
    keyframes,
    events: [
      { kind: "state_changed", tick: 100, block: "proc", state: "busy", occupancy: 1 },
      { kind: "state_changed", tick: 491000, block: "proc", state: "down", occupancy: 1 },
      {
        kind: "edge_toggled",
        tick: 492000,
        from_block: "src",
        from_port: "out",
        to_block: "proc",
        to_port: "in",
        active: false,
      },
      {
        kind: "edge_toggled",
        tick: 492000,
        from_block: "src",
        from_port: "out",
        to_block: "alt",
        to_port: "in",
        active: true,
      },
      { kind: "pool_changed", tick: 493000, key: "global::ops", capacity: 2, in_use: 1, waiting: 0 },
      { kind: "capacity_changed", tick: 494000, block: "proc", capacity: 3 },
      {
        kind: "entity_transfer",
        tick: 494500,
        entity_id: 42,
        entity_type: "Part",
        from_block: "src",
        from_port: "out",
        to_block: "alt",
        to_port: "in",
      },
    ],
    kpi_series: [],
  };
}

describe("replayEngine", () => {
  it("validates compatible schema version", () => {
    const bundle = makeLargeBundle();
    expect(validateBundle(bundle)).toBe(bundle);
    expect(() => validateBundle({ ...bundle, schema_version: "2.0.0" })).toThrow();
  });

  it("uses binary-search keyframe seeking without replaying from tick 0", () => {
    const bundle = makeLargeBundle();

    const at500k = seekToTick(bundle, 500000);
    expect(at500k.keyframeUsedTick).toBe(500000);
    expect(at500k.deltasApplied).toBe(0);

    const at495k = seekToTick(bundle, 495000);
    expect(at495k.keyframeUsedTick).toBe(490000);
    expect(at495k.deltasApplied).toBe(6);
    expect(at495k.blocks["proc"]?.state).toBe("down");
    expect(at495k.blocks["proc"]?.capacity).toBe(3);
    expect(at495k.pools["global::ops"]?.in_use).toBe(1);
    expect(at495k.activeEdges.has("src:out->proc:in")).toBe(false);
    expect(at495k.activeEdges.has("src:out->alt:in")).toBe(true);
    expect(at495k.entities.some((e) => e.entity_id === 42 && e.block === "alt")).toBe(true);
  });

  it("handles validateBundle errors and entity lifecycle + exception deltas", () => {
    expect(() => validateBundle(null)).toThrow(/JSON object/);
    expect(() => validateBundle({ schema_version: "1.0.0" })).toThrow(/topology/);
    expect(() =>
      validateBundle({ schema_version: "1.0.0", topology: { blocks: [], edges: [], pools: [] } }),
    ).toThrow(/keyframes/);

    const bundle = makeLargeBundle();
    bundle.events.push(
      { kind: "entity_created", tick: 494600, entity_id: 99, entity_type: "Kit", block: "src" },
      { kind: "entity_exited", tick: 494700, entity_id: 42, block: "alt" },
      { kind: "exception_raised", tick: 494800, block: "proc", code: "JAM", message: "belt jam" },
    );
    const st = seekToTick(bundle, 494900);
    expect(st.entities.some((e) => e.entity_id === 99)).toBe(true);
    expect(st.entities.some((e) => e.entity_id === 42)).toBe(false);
    expect(st.recentExceptions.some((ex) => ex.code === "JAM")).toBe(true);
  });
});
