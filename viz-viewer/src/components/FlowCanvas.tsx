import React, { useMemo, useState } from "react";
import type { BlockStateKind, DiagramView, VizBundle } from "../types/vizBundle";
import { conformanceBadge, findingsFor } from "../types/conformance";
import type { VerificationReport } from "../types/verificationReport";
import { dependencyHighlights, layoutView } from "../engine/viewLayout";
import { computeModuleRollup, type ReplayState } from "../engine/replayEngine";

interface FlowCanvasProps {
  bundle: VizBundle;
  state: ReplayState;
  currentModule: string;
  view: DiagramView;
  onChangeView: (view: DiagramView) => void;
  selectedId: string | null;
  verificationReport?: VerificationReport | null;
  onSelect: (id: string, kind: "block" | "composite") => void;
  onDrillDown: (modulePath: string) => void;
}

const STATE_COLORS: Record<BlockStateKind, string> = {
  idle: "#475569",
  busy: "#2563eb",
  blocked: "#d97706",
  starved: "#7c3aed",
  down: "#dc2626",
  off_shift: "#64748b",
  disabled: "#1f2937",
};
const VIEWS: Record<DiagramView, string> = {
  system: "System",
  module: "Module",
  part: "Part",
  dependency: "Dependency",
};

export const FlowCanvas: React.FC<FlowCanvasProps> = ({
  bundle,
  state,
  currentModule,
  view,
  onChangeView,
  selectedId,
  verificationReport = null,
  onSelect,
  onDrillDown,
}) => {
  const [zoom, setZoom] = useState(1);
  const [pan, setPan] = useState({ x: 0, y: 0 });
  const layout = useMemo(
    () => layoutView(bundle, currentModule, view),
    [bundle, currentModule, view],
  );
  const [selectedGate, setSelectedGate] = useState<string | null>(null);
  const focus = selectedGate ?? selectedId;
  const highlights = useMemo(
    () => view === "dependency" && focus && layout.nodes.some((node) => node.id === focus)
      ? dependencyHighlights(layout, focus) : null,
    [view, layout, focus],
  );

  const bottleneckSeverity = useMemo(() => {
    const map = new Map<string, number>();
    if (!verificationReport) return map;
    for (const f of verificationReport.bottlenecks) {
      if (f.kind !== "block") continue;
      map.set(f.path, Math.max(map.get(f.path) ?? 0, f.severity_score));
      // Propagate worst child bottleneck severity up to ancestor composites.
      const parts = f.path.split("/");
      for (let i = 1; i < parts.length; i++) {
        const prefix = parts.slice(0, i).join("/");
        map.set(prefix, Math.max(map.get(prefix) ?? 0, f.severity_score));
      }
    }
    return map;
  }, [verificationReport]);

  const nodeById = useMemo(
    () => new Map(layout.nodes.map((n) => [n.id, n])),
    [layout.nodes],
  );

  const breadcrumbs = useMemo(() => {
    if (currentModule === "root") return ["root"];
    const parts = currentModule.split("/");
    const trail = ["root"];
    parts.forEach((_, idx) => {
      trail.push(parts.slice(0, idx + 1).join("/"));
    });
    return trail;
  }, [currentModule]);

  return (
    <section className="canvas-panel">
      <div className="canvas-toolbar">
        <nav className="view-tabs" aria-label="Diagram views">
          {(Object.entries(VIEWS) as [DiagramView, string][]).map(([id, label]) => (
            <button type="button" key={id} aria-pressed={view === id}
              onClick={() => { setSelectedGate(null); onChangeView(id); }}>
              {label}
            </button>
          ))}
        </nav>
        <nav aria-label="Module breadcrumbs" className="breadcrumbs">
          {breadcrumbs.map((crumb, idx) => (
            <React.Fragment key={crumb}>
              {idx > 0 && <span className="crumb-sep">/</span>}
              <button
                type="button"
                className={crumb === currentModule ? "crumb active" : "crumb"}
                onClick={() => { setSelectedGate(null); onDrillDown(crumb); }}
              >
                {crumb === "root" ? "root" : crumb.split("/").slice(-1)[0]}
              </button>
            </React.Fragment>
          ))}
        </nav>
        {view === "part" && bundle.module_tree.some((module) => module.path !== "root") && (
          <label className="part-scope">
            Module scope
            <select value={currentModule} onChange={(event) => onDrillDown(event.target.value)}>
              <option value="root">Root</option>
              {bundle.module_tree.filter((module) => module.path !== "root").map((module) => (
                <option key={module.path} value={module.path}>{module.path}</option>
              ))}
            </select>
          </label>
        )}
        <div className="zoom-controls">
          <button type="button" onClick={() => setZoom((z) => Math.max(0.5, z - 0.15))}>
            -
          </button>
          <span>{Math.round(zoom * 100)}%</span>
          <button type="button" onClick={() => setZoom((z) => Math.min(2, z + 0.15))}>
            +
          </button>
          <button
            type="button"
            onClick={() => {
              setZoom(1);
              setPan({ x: 0, y: 0 });
            }}
          >
            Reset
          </button>
        </div>
      </div>

      <div className="canvas-viewport" aria-label={`${VIEWS[view]} diagram`}>
        {view === "dependency" && layout.nodes.length === 0 && (
          <p className="canvas-empty">No dependency rules in this scope.</p>
        )}
        <svg
          width="100%"
          height="100%"
          viewBox={`0 0 ${layout.width} ${layout.height}`}
          style={{ transform: `translate(${pan.x}px, ${pan.y}px) scale(${zoom})` }}
        >
          <defs>
            <marker
              id="arrow-active"
              viewBox="0 0 10 10"
              refX="9"
              refY="5"
              markerWidth="6"
              markerHeight="6"
              orient="auto-start-reverse"
            >
              <path d="M 0 0 L 10 5 L 0 10 z" fill="#38bdf8" />
            </marker>
            <marker
              id="arrow-inactive"
              viewBox="0 0 10 10"
              refX="9"
              refY="5"
              markerWidth="6"
              markerHeight="6"
              orient="auto-start-reverse"
            >
              <path d="M 0 0 L 10 5 L 0 10 z" fill="#475569" />
            </marker>
          </defs>

          {layout.lanes?.map((lane) => (
            <g key={lane.label} aria-label={`${lane.label} domain`}>
              <rect x={16} y={lane.y} width={layout.width - 32} height={lane.height}
                rx={14} fill="#111d31" stroke="#304058" />
              <text x={32} y={lane.y + 23} fill="#b9c9dd" fontSize={13}>{lane.label}</text>
            </g>
          ))}

          {layout.edges.map((e) => {
            const from = nodeById.get(e.fromNode);
            const to = nodeById.get(e.toNode);
            if (!from || !to) return null;
            const active = Boolean(e.staticLink) || e.rawKeys.some((k) => state.activeEdges.has(k));
            const highlighted = highlights?.links.has(e.id);
            const color = highlighted ? "#fbbf24" : e.boundaryLabel ? "#c4b5fd" : active ? "#38bdf8" : "#475569";
            const x1 = from.x + from.width;
            const y1 = from.y + from.height / 2;
            const x2 = to.x;
            const y2 = to.y + to.height / 2;
            const mx = (x1 + x2) / 2;
            return (
              <g key={e.id} opacity={highlights && !highlighted ? 0.2 : active ? 0.95 : 0.35}>
              <path
                data-testid={`edge-${e.id}`}
                data-active={active ? "true" : "false"}
                data-highlighted={highlighted || undefined}
                d={`M ${x1} ${y1} C ${mx} ${y1}, ${mx} ${y2}, ${x2} ${y2}`}
                fill="none"
                stroke={color}
                strokeWidth={active ? 2.5 : 1.5}
                strokeDasharray={active && !e.boundaryLabel ? undefined : "6 5"}
                markerEnd={active ? "url(#arrow-active)" : "url(#arrow-inactive)"}
              />
              {e.boundaryLabel && <text x={mx} y={(y1 + y2) / 2 - 7}
                textAnchor="middle" fill={color} fontSize={10}>{e.boundaryLabel}</text>}
              </g>
            );
          })}

          {view !== "dependency" && state.recentTransfers.map((tr) => {
            const from = nodeById.get(tr.from_block);
            const to = nodeById.get(tr.to_block);
            if (!from || !to) return null;
            const cx = (from.x + from.width + to.x) / 2;
            const cy = (from.y + to.y + from.height) / 2;
            return (
              <circle
                key={`${tr.entity_id}-${tr.tick}`}
                cx={cx}
                cy={cy}
                r={5}
                fill="#34d399"
                stroke="#0f172a"
                strokeWidth={1.5}
              />
            );
          })}

          {layout.nodes.map((node) => {
            const isGate = node.kind === "prerequisite";
            const isSelected = focus === node.id;
            const badges = [...new Set(findingsFor(bundle.conformance, node.id).map(conformanceBadge))];
            const selectNode = () => {
              setSelectedGate(isGate ? node.id : null);
              if (!isGate) onSelect(node.id, node.isComposite ? "composite" : "block");
            };
            const stats = node.isComposite
              ? computeModuleRollup(state, bundle, node.id)
              : null;
            const blockSnap = node.isComposite ? null : state.blocks[node.id];
            const nodeState: BlockStateKind = node.isComposite
              ? stats!.dominantState
              : (blockSnap?.state ?? "idle");
            const occ = node.isComposite ? stats!.totalOccupancy : (blockSnap?.occupancy ?? 0);
            const cap = node.isComposite ? null : blockSnap?.capacity;
            const blockedRatio = node.isComposite
              ? stats!.maxBlockedRatio
              : (blockSnap?.blocked_ratio ?? 0);
            const heatScore = bottleneckSeverity.get(node.id) ?? 0;
            const isSevereBottleneck = heatScore >= 0.75;
            const isBottleneck = heatScore >= 0.35 || blockedRatio >= 0.25;
            const fill = STATE_COLORS[nodeState] ?? "#475569";
            const strokeColor = isSelected
              ? "#38bdf8"
              : isSevereBottleneck
                ? "#ef4444"
                : isBottleneck
                  ? "#f59e0b"
                  : fill;

            return (
              <g
                key={node.id}
                data-testid={`node-${node.id}`}
                data-state={nodeState}
                data-bottleneck={heatScore > 0 ? heatScore.toFixed(2) : undefined}
                transform={`translate(${node.x}, ${node.y})`}
                role="button"
                aria-label={node.label}
                tabIndex={0}
                opacity={highlights && !highlights.related.has(node.id) ? 0.32 : 1}
                onClick={selectNode}
                onKeyDown={(event) => {
                  if (event.key === "Enter" || event.key === " ") {
                    event.preventDefault();
                    selectNode();
                  }
                }}
                onDoubleClick={() => {
                  if (node.isComposite) {
                    setSelectedGate(null);
                    onDrillDown(node.id);
                  }
                }}
                style={{ cursor: "pointer" }}
              >
                <title>{[node.id, ...badges].join(" · ")}</title>
                <rect
                  width={node.width}
                  height={node.height}
                  rx={10}
                  fill={isSevereBottleneck ? "#2a161b" : "#1e293b"}
                  stroke={strokeColor}
                  strokeWidth={isSelected || isSevereBottleneck ? 3 : 2}
                />
                <rect width={10} height={node.height} rx={4} fill={fill} />
                {heatScore >= 0.35 && (
                  <g transform={`translate(${node.width - 46}, 6)`}>
                    <rect
                      width={40}
                      height={16}
                      rx={4}
                      fill={isSevereBottleneck ? "#dc2626" : "#d97706"}
                    />
                    <text
                      x={20}
                      y={11}
                      textAnchor="middle"
                      fill="#ffffff"
                      fontSize={9}
                      fontWeight={700}
                    >
                      {Math.round(heatScore * 100)}%
                    </text>
                  </g>
                )}
                <text x={18} y={24} fill="#f8fafc" fontSize={12} fontWeight={600}>
                  {node.label.slice(0, 18)}
                </text>
                <text x={18} y={42} fill={badges.length ? "#c4b5fd" : "#94a3b8"} fontSize={10}>
                  {badges.length ? badges[0] + (badges.length > 1 ? ` +${badges.length - 1}` : "") : isGate ? "Prerequisite" : `${node.kind} · ${nodeState}`}
                </text>
                {!isGate && <text x={18} y={58} fill="#cbd5e1" fontSize={10}>
                  WIP: {occ}
                  {cap != null ? ` / ${cap}` : ""}
                  {node.isComposite ? "  [2× click]" : ""}
                </text>}
              </g>
            );
          })}
        </svg>
      </div>

      <div className="state-legend">
        {(Object.entries(STATE_COLORS) as [BlockStateKind, string][]).map(([k, color]) => (
          <span key={k} className="legend-item">
            <span className="legend-swatch" style={{ background: color }} />
            {k}
          </span>
        ))}
      </div>
    </section>
  );
};
