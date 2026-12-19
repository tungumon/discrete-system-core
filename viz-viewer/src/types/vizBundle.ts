import type { VerificationReport } from "./verificationReport";
import type { ConformanceReport, RealityBinding } from "./conformance";

export type DiagramView = "system" | "module" | "part" | "dependency";
export type SystemDomain = "workflow" | "software" | "physical" | "human" | "external";

export interface BoundaryContract {
  protocol?: string | null;
  sla?: string | null;
  failure_semantics?: string | null;
}

export type DependencyExpr =
  | { kind: "step_completed" | "conflicts_with"; path: string }
  | { kind: "signal_received"; channel: string }
  | { kind: "expr_guard"; expr: unknown }
  | { kind: "all_of" | "any_of"; rules: DependencyExpr[] }
  | { kind: "at_least"; k: number; of: DependencyExpr[] }
  | { kind: "not"; rule: DependencyExpr };

export interface DependencyRule {
  id: string;
  target: string;
  scope?: { kind: "global" } | { kind: "per_correlation_key"; attr: string };
  requires: DependencyExpr;
  description?: string | null;
}

export interface CodeRef {
  file?: string | null;
  symbol?: string | null;
  route_or_event?: string | null;
  notes?: string | null;
}

export type BlockStateKind =
  | "idle"
  | "busy"
  | "blocked"
  | "starved"
  | "down"
  | "off_shift"
  | "disabled";

export type TickUnit = "microsecond" | "millisecond" | "second" | "minute" | "hour";

export interface CalendarAnchor {
  start_utc: string;
  tick_unit: TickUnit;
}

export interface LayoutHint {
  x: number;
  y: number;
}

export interface EdgeSpec {
  from_block: string;
  from_port: string;
  to_block: string;
  to_port: string;
  active: boolean;
  boundary_contract?: BoundaryContract | null;
}

export interface VizScopeMeta {
  start_tick: number;
  end_tick: number;
  module_prefix?: string | null;
  keyframe_interval: number;
}

export interface VizTopologyBlock {
  path: string;
  kind: string;
  module: string;
  capacity?: number | null;
  layout?: LayoutHint | null;
  ports: string[];
  description?: string | null;
  code_ref?: CodeRef | null;
  domain?: SystemDomain | null;
  reality_binding?: RealityBinding | null;
  signal_channel?: string | null;
}

export interface VizTopology {
  blocks: VizTopologyBlock[];
  edges: EdgeSpec[];
  pools: string[];
}

export interface ModuleNode {
  path: string;
  blueprint: string;
  parent?: string | null;
  child_modules: string[];
  direct_blocks: string[];
  description?: string | null;
  code_ref?: CodeRef | null;
  domain?: SystemDomain | null;
  reality_binding?: RealityBinding | null;
}

export interface VizBlockSnapshot {
  path: string;
  state: BlockStateKind;
  occupancy: number;
  capacity?: number | null;
  entries: number;
  exits: number;
  utilization: number;
  effective_efficiency: number;
  availability: number;
  oee: number;
  blocked_ratio: number;
  starved_ratio: number;
  down_ratio: number;
  latency_avg?: number | null;
}

export interface VizPoolSnapshot {
  key: string;
  capacity: number;
  in_use: number;
  waiting: number;
}

export interface VizEntitySummary {
  entity_id: number;
  entity_type: string;
  block: string;
}

export interface VizKeyframe {
  tick: number;
  blocks: VizBlockSnapshot[];
  pools: VizPoolSnapshot[];
  active_edges: [string, string, string, string][];
  entities: VizEntitySummary[];
}

export type VizEventDelta =
  | {
      kind: "entity_created";
      tick: number;
      entity_id: number;
      entity_type: string;
      block: string;
    }
  | {
      kind: "entity_transfer";
      tick: number;
      entity_id: number;
      entity_type: string;
      from_block: string;
      from_port: string;
      to_block: string;
      to_port: string;
    }
  | {
      kind: "entity_exited";
      tick: number;
      entity_id: number;
      block: string;
    }
  | {
      kind: "state_changed";
      tick: number;
      block: string;
      state: BlockStateKind;
      occupancy: number;
    }
  | {
      kind: "edge_toggled";
      tick: number;
      from_block: string;
      from_port: string;
      to_block: string;
      to_port: string;
      active: boolean;
    }
  | {
      kind: "pool_changed";
      tick: number;
      key: string;
      capacity: number;
      in_use: number;
      waiting: number;
    }
  | {
      kind: "exception_raised";
      tick: number;
      block: string;
      code: string;
      message: string;
    }
  | {
      kind: "capacity_changed";
      tick: number;
      block: string;
      capacity?: number | null;
    };

export interface KpiTimePoint {
  tick: number;
  throughput_per_tick: number;
  total_wip: number;
  avg_effective_efficiency: number;
  avg_oee: number;
  avg_latency?: number | null;
  block_utilization: Record<string, number>;
}

export interface VizBundle {
  schema_version: string;
  model_name: string;
  end_tick: number;
  calendar_anchor?: CalendarAnchor | null;
  scope: VizScopeMeta;
  topology: VizTopology;
  module_tree: ModuleNode[];
  keyframes: VizKeyframe[];
  events: VizEventDelta[];
  kpi_series: KpiTimePoint[];
  verification?: VerificationReport | null;
  dependencies?: DependencyRule[];
  conformance?: ConformanceReport | null;
  signal_contracts?: Record<string, BoundaryContract>;
}
