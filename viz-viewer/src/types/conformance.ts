import type { CodeRef } from "./vizBundle";

export type RealityBinding =
  | ({ kind: "code" } & CodeRef)
  | { kind: "physical"; asset_id: string; telemetry_topic?: string | null; calibration_notes?: string | null }
  | { kind: "human"; role: string; sop_doc: string; notes?: string | null };

export type ConformanceTier = "static" | "agent_semantic" | "human_visual";
export type ConformanceStatus =
  | "verified"
  | "missing_file"
  | "missing_symbol"
  | "unanchored"
  | "pending_physical_data"
  | "failed"
  | "needs_human_review"
  | "drift_detected";

export interface ConformanceFinding {
  target: string;
  tier: ConformanceTier;
  status: ConformanceStatus;
  message: string;
  file?: string | null;
  anchor?: string | null;
}

export interface ConformanceReport {
  overall_status: ConformanceStatus;
  code_coverage_ratio: number;
  summary: {
    static_verified: number;
    agent_verified: number;
    human_verified: number;
    needs_human_review: number;
    pending_physical_data: number;
    drifted: number;
    unanchored: number;
  };
  findings: ConformanceFinding[];
  agent_audits?: {
    target: string;
    claim: string;
    tier: ConformanceTier;
    status: ConformanceStatus;
    files_checked: string[];
    rationale: string;
  }[];
}

export function conformanceBadge(finding: ConformanceFinding): string {
  switch (finding.status) {
    case "verified":
      return { static: "Static OK", agent_semantic: "Agent Verified", human_visual: "Human Verified" }[finding.tier];
    case "needs_human_review": return "Needs Human Review";
    case "pending_physical_data": return "Physical Data Pending";
    case "unanchored": return "Unanchored";
    default: return "Drifted / Missing";
  }
}

export function findingsFor(report: ConformanceReport | null | undefined, target: string) {
  return report?.findings.filter((finding) => finding.target === target) ?? [];
}
