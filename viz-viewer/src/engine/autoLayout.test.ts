import { describe, expect, it } from "vitest";
import type { VizBundle } from "../types/vizBundle";
import { layoutScopeGraph } from "./autoLayout";

function sampleBundle(): VizBundle {
  return {
    schema_version: "1.0.0",
    model_name: "layout_demo",
    end_tick: 100,
    scope: { start_tick: 0, end_tick: 100, keyframe_interval: 50 },
    topology: {
      blocks: [
        { path: "src", kind: "source", module: "root", layout: { x: 40, y: 120 }, ports: ["out"] },
        { path: "ws1/q", kind: "queue", module: "ws1", ports: ["in", "out"] },
        { path: "ws1/p", kind: "processor", module: "ws1", ports: ["in", "out"] },
        { path: "sink", kind: "sink", module: "root", ports: ["in"] },
      ],
      edges: [
        { from_block: "src", from_port: "out", to_block: "ws1/q", to_port: "in", active: true },
        { from_block: "ws1/q", from_port: "out", to_block: "ws1/p", to_port: "in", active: true },
        { from_block: "ws1/p", from_port: "out", to_block: "sink", to_port: "in", active: true },
      ],
      pools: [],
    },
    module_tree: [
      { path: "root", blueprint: "root", child_modules: ["ws1"], direct_blocks: ["src", "sink"] },
      { path: "ws1", blueprint: "WS", parent: "root", child_modules: [], direct_blocks: ["ws1/q", "ws1/p"] },
    ],
    keyframes: [],
    events: [],
    kpi_series: [],
  };
}

describe("autoLayout", () => {
  it("honors explicit layout hints and collapses composite modules at root", () => {
    const graph = layoutScopeGraph(sampleBundle(), "root");
    const src = graph.nodes.find((n) => n.id === "src");
    const ws1 = graph.nodes.find((n) => n.id === "ws1");
    const sink = graph.nodes.find((n) => n.id === "sink");
    expect(src?.x).toBe(40);
    expect(src?.y).toBe(120);
    expect(ws1?.isComposite).toBe(true);
    expect(sink).toBeDefined();
    expect(graph.edges.length).toBe(2);
    // Ensure nodes do not overlap.
    expect(ws1!.x).not.toBe(sink!.x);
  });

  it("expands child blocks when drilled into a composite module", () => {
    const graph = layoutScopeGraph(sampleBundle(), "ws1");
    expect(graph.nodes.map((n) => n.id).sort()).toEqual(["ws1/p", "ws1/q"]);
    expect(graph.edges.length).toBe(1);
    const q = graph.nodes.find((n) => n.id === "ws1/q")!;
    const p = graph.nodes.find((n) => n.id === "ws1/p")!;
    expect(p.x).toBeGreaterThan(q.x);
  });
});
