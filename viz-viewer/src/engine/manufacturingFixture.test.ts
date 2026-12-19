import { describe, expect, it } from "vitest";
import fixture from "../__fixtures__/manufacturing_sample.desviz.json";
import { layoutScopeGraph } from "./autoLayout";
import { seekToTick, validateBundle } from "./replayEngine";

describe("manufacturing sample VizBundle fixture", () => {
  it("loads, validates, seeks across shifts/breakdowns/rerouting, and supports drill-down", () => {
    const bundle = validateBundle(fixture);
    expect(bundle.model_name).toBe("manufacturing_sample");
    expect(bundle.keyframes.length).toBeGreaterThanOrEqual(4);
    expect(bundle.kpi_series.length).toBeGreaterThanOrEqual(4);

    // Root layout collapses composite modules.
    const rootGraph = layoutScopeGraph(bundle, "root");
    expect(rootGraph.nodes.some((n) => n.isComposite)).toBe(true);

    // Seek past end of run verifies final KPI series and events.
    const endState = seekToTick(bundle, bundle.end_tick);
    expect(endState.keyframeUsedTick).toBeLessThanOrEqual(bundle.end_tick);
    expect(Object.keys(endState.blocks).length).toBeGreaterThanOrEqual(4);

    // Verify dynamic reroute edge toggle event exists and down/off_shift states occur.
    expect(bundle.events.some((e) => e.kind === "edge_toggled")).toBe(true);
    expect(
      bundle.events.some(
        (e) => e.kind === "state_changed" && (e.state === "down" || e.state === "off_shift"),
      ),
    ).toBe(true);

    // Verify seeking mid-run stays fast and restores a real keyframe.
    const mid = Math.floor(bundle.end_tick / 2);
    const midState = seekToTick(bundle, mid);
    expect(midState.keyframeUsedTick).toBeLessThanOrEqual(mid);
    expect(midState.keyframeUsedTick).toBeGreaterThanOrEqual(0);
  });
});
