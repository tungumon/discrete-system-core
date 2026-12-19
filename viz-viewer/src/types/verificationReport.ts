export type VerificationStatus = "pass" | "fail" | "static_error";
export type RequirementStatus = "pass" | "fail" | "missing_data";
export type RequirementSeverity = "must" | "should";
export type BottleneckKind = "block" | "pool";

export interface RequirementResult {
  id: string;
  description: string;
  severity: RequirementSeverity;
  status: RequirementStatus;
  target_value: number;
  observed_mean: number | null;
  observed_min: number | null;
  observed_max: number | null;
  observed_p95: number | null;
  seed_pass_rate: number;
  margin: number | null;
  explanation: string;
}

export interface VerificationSummary {
  total: number;
  must_passed: number;
  must_failed: number;
  should_passed: number;
  should_failed: number;
}

export interface LeadTimeSummary {
  avg_exits_per_seed: number;
  lead_time_avg: number | null;
  lead_time_p50: number | null;
  lead_time_p95: number | null;
  lead_time_max: number | null;
  value_add_ratio: number | null;
  wait_ratio: number | null;
  blocked_ratio: number | null;
  makespan_avg: number | null;
}

export interface BottleneckFinding {
  kind: BottleneckKind;
  path: string;
  severity_score: number;
  primary_symptom: string;
  metrics: Record<string, number>;
  recommendation: string;
}

export interface VerificationReport {
  model_name: string;
  spec_name: string;
  overall_status: VerificationStatus;
  static_valid: boolean;
  stop_tick: number;
  warmup_tick: number | null;
  seeds: number[];
  summary: VerificationSummary;
  results: RequirementResult[];
  lead_time_summary: LeadTimeSummary | null;
  bottlenecks: BottleneckFinding[];
}

export function validateVerificationReport(raw: unknown): VerificationReport {
  if (!raw || typeof raw !== "object") {
    throw new Error("VerificationReport JSON must be an object");
  }
  const obj = raw as Record<string, unknown>;
  if (
    typeof obj.overall_status !== "string" ||
    !Array.isArray(obj.results) ||
    !Array.isArray(obj.bottlenecks) ||
    !obj.summary ||
    typeof obj.summary !== "object"
  ) {
    throw new Error(
      "Invalid VerificationReport JSON: expected overall_status, summary, results[], and bottlenecks[]",
    );
  }
  return obj as unknown as VerificationReport;
}
