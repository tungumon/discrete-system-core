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
  it("switches all four views and highlights prerequisites with conformance evidence", () => {
    const bundle = makeAppBundle();
    Object.assign(bundle.topology.blocks[0], { kind: "signal", domain: "software", signal_channel: "crane_cmd" });
    Object.assign(bundle.topology.blocks[1], {
      kind: "await", domain: "physical", signal_channel: "crane_cmd",
      reality_binding: { kind: "physical", asset_id: "CRANE-01" },
    });
    bundle.dependencies = [{
      id: "interlock",
      target: "sink",
      requires: { kind: "all_of", rules: [
        { kind: "step_completed", path: "ws1/proc" },
        { kind: "signal_received", channel: "crane_cmd" },
      ] },
    }];
    bundle.conformance = {
      overall_status: "needs_human_review",
      code_coverage_ratio: 1,
      summary: { static_verified: 1, agent_verified: 1, human_verified: 0,
        needs_human_review: 1, pending_physical_data: 1, drifted: 0, unanchored: 0 },
      findings: [
        { target: "src", tier: "static", status: "verified", message: "Found command handler" },
        { target: "src", tier: "agent_semantic", status: "verified", message: "Reviewed command mapping" },
        { target: "ws1/proc", tier: "human_visual", status: "needs_human_review", message: "Inspect crane timing" },
      ],
    };
    render(<App initialBundle={bundle} />);
    expect(screen.getByRole("button", { name: "Module" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByTestId("node-ws1")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "System" }));
    expect(screen.getByLabelText("Software domain")).toBeInTheDocument();
    expect(screen.getByLabelText("Physical domain")).toBeInTheDocument();
    expect(screen.getByTestId("edge-signal-src->ws1/proc")).toHaveAttribute("data-active", "true");

    fireEvent.click(screen.getByRole("button", { name: "Part" }));
    expect(screen.getByTestId("node-ws1/proc")).toBeInTheDocument();
    expect(screen.queryByTestId("node-ws1")).toBeNull();
    expect(screen.queryByLabelText("Physical domain")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Dependency" }));
    expect(screen.getByRole("button", { name: "AND" })).toBeInTheDocument();
    fireEvent.click(screen.getByTestId("node-sink"));
    expect(screen.getByTestId("edge-\u0000dependency/0->sink")).toHaveAttribute("data-highlighted", "true");
    fireEvent.click(screen.getByTestId("node-ws1/proc"));
    expect(screen.getByText("CRANE-01")).toBeInTheDocument();
    expect(screen.getByText("Inspect crane timing")).toBeInTheDocument();
    fireEvent.click(screen.getByTestId("node-src"));
    expect(screen.getByText("Reviewed command mapping")).toBeInTheDocument();
    expect(screen.getByText("Found command handler")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Module" }));
    expect(screen.getByTestId("node-ws1")).toBeInTheDocument();
  });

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

  it("renders VerificationReport scorecard and propagates bottleneck heat-map to canvas nodes", () => {
    render(
      <App
        initialBundle={makeAppBundle()}
        initialReport={{
          model_name: "demo_app",
          spec_name: "line_sla",
          overall_status: "fail",
          static_valid: true,
          stop_tick: 100,
          warmup_tick: null,
          seeds: [0],
          summary: {
            total: 2,
            must_passed: 1,
            must_failed: 1,
            should_passed: 0,
            should_failed: 0,
          },
          results: [
            {
              id: "REQ-LT",
              description: "p95 lead time <= 20 ticks",
              severity: "must",
              status: "fail",
              target_value: 20,
              observed_mean: 32.5,
              observed_min: 32.5,
              observed_max: 32.5,
              observed_p95: 32.5,
              seed_pass_rate: 0,
              margin: -12.5,
              explanation: "FAIL",
            },
            {
              id: "REQ-EXITS",
              description: "Exits >= 5",
              severity: "must",
              status: "pass",
              target_value: 5,
              observed_mean: 8,
              observed_min: 8,
              observed_max: 8,
              observed_p95: 8,
              seed_pass_rate: 1,
              margin: 3,
              explanation: "PASS",
            },
          ],
          lead_time_summary: {
            avg_exits_per_seed: 8,
            lead_time_avg: 24.0,
            lead_time_p50: 22.0,
            lead_time_p95: 32.5,
            lead_time_max: 40,
            value_add_ratio: 0.4,
            wait_ratio: 0.6,
            blocked_ratio: 0.0,
            makespan_avg: 95,
          },
          bottlenecks: [
            {
              kind: "block",
              path: "ws1/proc",
              severity_score: 0.92,
              primary_symptom: "high_utilization",
              metrics: { utilization: 0.92 },
              recommendation: "Add a second parallel processor in ws1.",
            },
          ],
        }}
      />,
    );

    expect(screen.getByTestId("overall-verify-badge")).toHaveTextContent("FAIL");
    expect(screen.getByTestId("verification-scorecard")).toHaveTextContent("REQ-LT");
    expect(screen.getByTestId("verification-scorecard")).toHaveTextContent(
      "Add a second parallel processor in ws1.",
    );
    // Child bottleneck ws1/proc propagates severity heat-map up to composite ws1 at root scope.
    expect(screen.getByTestId("node-ws1")).toHaveAttribute("data-bottleneck", "0.92");
  });

  it("auto-loads embedded bundle.verification and displays code_ref metadata on selection", () => {
    const bundle = makeAppBundle();
    bundle.topology.blocks = bundle.topology.blocks.map((b) =>
      b.path === "src"
        ? {
            ...b,
            description: "Incoming HTTP login traffic",
            code_ref: {
              file: "src/auth/login.ts",
              symbol: "handleLogin",
              route_or_event: "POST /api/login",
            },
          }
        : b,
    );
    bundle.verification = {
      model_name: bundle.model_name,
      spec_name: "embedded_auth_sla",
      overall_status: "pass",
      static_valid: true,
      stop_tick: 100,
      warmup_tick: null,
      seeds: [0],
      lead_time_summary: null,
      summary: {
        total: 1,
        must_passed: 1,
        must_failed: 0,
        should_passed: 0,
        should_failed: 0,
      },
      results: [
        {
          id: "REQ-MFA",
          description: "100% of authenticated sessions passed MFA",
          severity: "must",
          status: "pass",
          target_value: 1.0,
          observed_mean: 1.0,
          observed_min: 1.0,
          observed_max: 1.0,
          observed_p95: 1.0,
          seed_pass_rate: 1.0,
          margin: 0.0,
          explanation: "PASS: observed 1.0000 >= target 1.0000",
        },
      ],
      bottlenecks: [],
    };

    render(<App initialBundle={bundle} />);

    expect(screen.getByTestId("overall-verify-badge")).toHaveTextContent("PASS");
    expect(screen.getByTestId("verification-scorecard")).toHaveTextContent("REQ-MFA");

    fireEvent.click(screen.getByTestId("node-src"));
    const codeCard = screen.getByTestId("code-ref-card");
    expect(codeCard).toHaveTextContent("Incoming HTTP login traffic");
    expect(codeCard).toHaveTextContent("src/auth/login.ts");
    expect(codeCard).toHaveTextContent("handleLogin");
    expect(codeCard).toHaveTextContent("POST /api/login");
  });
});
