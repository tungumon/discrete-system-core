import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import App from "./App";
import type { VizBundle } from "./types/vizBundle";

function makeAppBundle(): VizBundle {
  return {
    schema_version: "1.0.0",
    model_name: "app_demo",
    end_tick: 100,
    scope: { start_tick: 0, end_tick: 100, keyframe_interval: 50 },
    topology: {
      blocks: [
        { path: "src", kind: "source", module: "root", ports: ["out"] },
        { path: "ws1/proc", kind: "processor", module: "ws1", capacity: 1, ports: ["in", "out"] },
        { path: "sink", kind: "sink", module: "root", ports: ["in"] },
      ],
      edges: [
        { from_block: "src", from_port: "out", to_block: "ws1/proc", to_port: "in", active: true },
        { from_block: "ws1/proc", from_port: "out", to_block: "sink", to_port: "in", active: true },
      ],
      pools: ["global::ops"],
    },
    module_tree: [
      { path: "root", blueprint: "root", child_modules: ["ws1"], direct_blocks: ["src", "sink"] },
      { path: "ws1", blueprint: "Workstation", parent: "root", child_modules: [], direct_blocks: ["ws1/proc"] },
    ],
    keyframes: [
      {
        tick: 0,
        blocks: [
          {
            path: "src",
            state: "idle",
            occupancy: 0,
            entries: 0,
            exits: 0,
            utilization: 0,
            effective_efficiency: 0,
            availability: 1,
            oee: 0,
            blocked_ratio: 0,
            starved_ratio: 0,
            down_ratio: 0,
          },
          {
            path: "ws1/proc",
            state: "busy",
            occupancy: 1,
            capacity: 1,
            entries: 2,
            exits: 1,
            utilization: 0.5,
            effective_efficiency: 0.8,
            availability: 0.9,
            oee: 0.72,
            blocked_ratio: 0.1,
            starved_ratio: 0.2,
            down_ratio: 0.1,
            latency_avg: 15,
          },
          {
            path: "sink",
            state: "idle",
            occupancy: 0,
            entries: 1,
            exits: 1,
            utilization: 0,
            effective_efficiency: 0,
            availability: 1,
            oee: 0,
            blocked_ratio: 0,
            starved_ratio: 0,
            down_ratio: 0,
          },
        ],
        pools: [{ key: "global::ops", capacity: 2, in_use: 1, waiting: 0 }],
        active_edges: [
          ["src", "out", "ws1/proc", "in"],
          ["ws1/proc", "out", "sink", "in"],
        ],
        entities: [{ entity_id: 1, entity_type: "Part", block: "ws1/proc" }],
      },
    ],
    events: [
      {
        kind: "edge_toggled",
        tick: 40,
        from_block: "src",
        from_port: "out",
        to_block: "ws1/proc",
        to_port: "in",
        active: false,
      },
    ],
    kpi_series: [
      {
        tick: 0,
        throughput_per_tick: 0,
        total_wip: 1,
        avg_effective_efficiency: 0.8,
        avg_oee: 0.72,
        avg_latency: 15,
        block_utilization: { "ws1/proc": 0.5 },
      },
    ],
  };
}

describe("App viewer integration", () => {
  it("supports composite drill-down, breadcrumbs, and exact KPI inspection", () => {
    render(<App initialBundle={makeAppBundle()} />);

    // At root scope, composite ws1 is shown.
    const wsNode = screen.getByTestId("node-ws1");
    fireEvent.doubleClick(wsNode);

    // After drill-down, internal block ws1/proc is visible.
    const procNode = screen.getByTestId("node-ws1/proc");
    fireEvent.click(procNode);

    expect(screen.getByText("Effective efficiency")).toBeInTheDocument();
    expect(screen.getAllByText(/80\.0%/).length).toBeGreaterThan(0);

    // Breadcrumb jumps back to root.
    fireEvent.click(screen.getByRole("button", { name: "root" }));
    expect(screen.getByTestId("node-ws1")).toBeInTheDocument();

    // Clicking composite node inspects module rollup KPIs.
    fireEvent.click(screen.getByTestId("node-ws1"));
    expect(screen.getByText("Composite")).toBeInTheDocument();

    // Clicking resource pool inspects pool stats.
    fireEvent.click(screen.getByRole("button", { name: /global::ops/i }));
    expect(screen.getByText("Pool")).toBeInTheDocument();

    // Jump to tick 50 updates scrubber readout and toggles edge inactive.
    const jumpInput = screen.getByLabelText("Jump to tick");
    fireEvent.change(jumpInput, { target: { value: "50" } });
    fireEvent.submit(jumpInput.closest("form")!);
    expect(screen.getByText(/t = 50 \/ 100/)).toBeInTheDocument();
    expect(screen.getByTestId("edge-src->ws1")).toHaveAttribute("data-active", "false");

    // Zoom controls & Reset.
    fireEvent.click(screen.getByRole("button", { name: "+" }));
    expect(screen.getByText("115%")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "-" }));
    fireEvent.click(screen.getByRole("button", { name: "Reset" }));
    expect(screen.getByText("100%")).toBeInTheDocument();
  });

  it("renders empty state and surfaces URL loader HTTP errors in alert banner", async () => {
    const origFetch = globalThis.fetch;
    globalThis.fetch = (async () => ({ ok: false, status: 404 })) as unknown as typeof fetch;
    try {
      render(<App />);
      expect(screen.getByText(/Level 2 Replay Viewer/i)).toBeInTheDocument();
      const urlInput = screen.getByPlaceholderText(/Load bundle URL/i);
      fireEvent.change(urlInput, { target: { value: "https://example.test/missing.desviz.json" } });
      fireEvent.submit(urlInput.closest("form")!);
      expect(await screen.findByRole("alert")).toHaveTextContent("HTTP 404");
    } finally {
      globalThis.fetch = origFetch;
    }
  });
});
