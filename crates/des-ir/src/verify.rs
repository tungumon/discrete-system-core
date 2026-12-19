//! Declarative process requirements specification (`RequirementsSpec`) and formal verification report IR.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Top-level declarative requirements specification used to formally verify a simulated process
/// (manufacturing, business workflow, service operation, etc.) against user goals and SLAs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RequirementsSpec {
    /// Optional human-readable name for this requirements suite.
    #[serde(default)]
    pub name: String,
    /// Optional description of the process goals or business context.
    #[serde(default)]
    pub description: Option<String>,
    /// Ordered list of formal requirements evaluated against simulation runs.
    #[serde(default)]
    pub requirements: Vec<Requirement>,
}

/// Severity of a requirement when computing the overall verification verdict.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RequirementSeverity {
    /// Hard requirement: failure marks the overall verification report as `fail`.
    #[default]
    Must,
    /// Advisory / stretch goal: reported in the scorecard without failing overall verification.
    Should,
}

/// Comparison operator used to test an observed metric against `target`.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ComparisonOp {
    /// Strictly less than (`observed < target`).
    Lt,
    /// Less than or equal (`observed <= target`).
    Lte,
    /// Strictly greater than (`observed > target`).
    Gt,
    /// Greater than or equal (`observed >= target`).
    Gte,
    /// Equal within an optional absolute tolerance (`|observed - target| <= tolerance`).
    Eq,
}

/// Rule controlling how a requirement is aggregated across multiple stochastic seeds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum ReplicationRule {
    /// The mean across all seeds must satisfy the comparison (default).
    #[default]
    Mean,
    /// Every individual seed must satisfy the comparison.
    AllSeeds,
    /// At least `min_rate` (in `0.0..=1.0`, e.g. `0.95`) of seeds must satisfy the comparison.
    PassRate {
        /// Minimum fraction of seeds that must pass (`0.0..=1.0`).
        min_rate: f64,
    },
    /// The 95th-percentile value across seeds must satisfy the comparison (useful for upper bounds).
    P95,
    /// The worst-case seed (max for `<`/`<=`, min for `>`/`>=`) must satisfy the comparison.
    WorstCase,
}

/// Entity/scope targeted by a [`Requirement`].
#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RequirementTarget {
    /// Whole-system aggregate across all sinks and blocks.
    System,
    /// End-to-end metrics measured at a specific `Sink` block path.
    Sink {
        /// Hierarchical block path of the sink (e.g. `"done"` or `"line_a/sink"`).
        path: String,
    },
    /// Point-in-time / accumulated KPIs of a specific primitive block.
    Block {
        /// Hierarchical block path (e.g. `"review"` or `"ws_1/proc"`).
        path: String,
    },
    /// Aggregated KPIs of a composite module subtree.
    Module {
        /// Hierarchical module path (e.g. `"line_a"` or `"root"`).
        path: String,
    },
    /// KPIs of a `ResourcePool` (by resolved key, e.g. `"global::approvers"` or bare global name `"approvers"`).
    Pool {
        /// Pool key (`"global::<name>"`, `"local::<module>::<name>"`, or shorthand global `"<name>"`).
        key: String,
    },
}

/// Quantitative or behavioral metric evaluated on a [`RequirementTarget`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RequirementMetric {
    // --- End-to-end entity timing (System / Sink) ---
    /// Mean end-to-end lead time (`exited_at - created_at`) in ticks.
    LeadTimeAvg,
    /// 50th percentile (median) end-to-end lead time in ticks.
    LeadTimeP50,
    /// 95th percentile end-to-end lead time in ticks.
    LeadTimeP95,
    /// Maximum observed end-to-end lead time in ticks.
    LeadTimeMax,
    /// Fraction of entity lead time spent in active value-add processing (`0.0..=1.0`).
    ValueAddRatio,
    /// Fraction of entity lead time spent waiting in queues/combiners/seize waitlists (`0.0..=1.0`).
    WaitRatio,
    /// Fraction of entity lead time spent blocked waiting for downstream capacity (`0.0..=1.0`).
    BlockedTimeRatio,
    /// Tick of the last completed entity exit (`0` if none exited).
    Makespan,

    // --- Block / Module / System flow & utilization ---
    /// Normal entity exits count.
    Exits,
    /// Throughput in entities per tick (`exits / elapsed_ticks`).
    Throughput,
    /// Total exceptions raised/routed.
    Exceptions,
    /// Yield rate (`exits / (exits + exceptions)`, `1.0` if none).
    YieldRate,
    /// Busy utilization (`0.0..=1.0`).
    Utilization,
    /// Effective efficiency excluding off-shift/disabled time (`0.0..=1.0`).
    EffectiveEfficiency,
    /// Equipment/step availability (`0.0..=1.0`).
    Availability,
    /// Overall Equipment Effectiveness (`0.0..=1.0`).
    Oee,
    /// Fraction of elapsed time spent blocked (`0.0..=1.0`).
    BlockedRatio,
    /// Fraction of elapsed time spent starved (`0.0..=1.0`).
    StarvedRatio,
    /// Fraction of elapsed time spent down (`0.0..=1.0`).
    DownRatio,
    /// Current work-in-progress occupancy at `stop_tick`.
    CurrentWip,
    /// Peak work-in-progress occupancy during the measurement window.
    MaxWip,
    /// Time-weighted average work-in-progress occupancy.
    AvgWip,
    /// Block-level mean sojourn time in ticks.
    LatencyAvg,
    /// Block-level 50th percentile sojourn time in ticks.
    LatencyP50,
    /// Block-level 95th percentile sojourn time in ticks.
    LatencyP95,
    /// Block-level maximum sojourn time in ticks.
    LatencyMax,

    // --- ResourcePool metrics ---
    /// Total successful resource seize grants.
    TotalSeizes,
    /// Number of acquire attempts blocked by pool contention.
    ContentionCount,
    /// Average waitlist delay for queued resource seizes in ticks.
    AvgWaitTicks,

    // --- Behavioral / functional correctness invariants (Sink) ---
    /// Fraction (`0.0..=1.0`) of entities exiting the targeted `Sink` that satisfy
    /// the compiled boolean `predicate` expression.
    SinkAttrInvariant {
        /// Compiled boolean `Expr` evaluated against each entity exiting the sink.
        predicate: crate::Expr,
    },
}

/// A single formal requirement to verify against simulation output.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Requirement {
    /// Stable unique identifier (e.g. `"REQ-01"` or `"sla_p95_lead_time"`).
    pub id: String,
    /// Human-readable description of the user's requirement.
    pub description: String,
    /// Target scope (system, sink, block, module, or resource pool).
    pub target: RequirementTarget,
    /// Metric to evaluate on `target`.
    pub metric: RequirementMetric,
    /// Comparison operator (`lt`, `lte`, `gt`, `gte`, `eq`).
    pub op: ComparisonOp,
    /// Target threshold value (in ticks for time metrics, `0.0..=1.0` for ratios, etc.).
    pub target_value: f64,
    /// Optional absolute tolerance used when `op == ComparisonOp::Eq` (defaults to `1e-6`).
    #[serde(default)]
    pub tolerance: Option<f64>,
    /// Multi-seed aggregation rule (defaults to `Mean`).
    #[serde(default)]
    pub replication: ReplicationRule,
    /// Hard (`must`) vs advisory (`should`) requirement severity.
    #[serde(default)]
    pub severity: RequirementSeverity,
}

/// Overall verification status across a `RequirementsSpec`.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VerificationStatus {
    /// Model passed static validation and all `must` requirements passed.
    Pass,
    /// Model ran, but one or more `must` requirements failed.
    Fail,
    /// Model failed static validation and could not be simulated.
    StaticError,
}

/// Per-requirement pass/fail status.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RequirementStatus {
    /// Requirement satisfied.
    Pass,
    /// Requirement not satisfied.
    Fail,
    /// Target or metric was missing/unavailable (e.g. unknown block path or zero exited entities).
    MissingData,
}

/// Evaluation result for a single [`Requirement`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RequirementResult {
    /// Requirement identifier.
    pub id: String,
    /// Human-readable description.
    pub description: String,
    /// Requirement severity.
    pub severity: RequirementSeverity,
    /// Evaluation outcome.
    pub status: RequirementStatus,
    /// Target threshold value.
    pub target_value: f64,
    /// Mean observed value across seeds (`None` if data missing).
    pub observed_mean: Option<f64>,
    /// Minimum observed value across seeds.
    pub observed_min: Option<f64>,
    /// Maximum observed value across seeds.
    pub observed_max: Option<f64>,
    /// 95th percentile observed value across seeds.
    pub observed_p95: Option<f64>,
    /// Fraction of seeds (`0.0..=1.0`) that individually passed.
    pub seed_pass_rate: f64,
    /// Signed margin relative to target (positive means headroom, negative means shortfall/overage).
    pub margin: Option<f64>,
    /// Concise human- and agent-readable explanation of the verdict.
    pub explanation: String,
}

/// Summary counts of evaluated requirements.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct VerificationSummary {
    /// Total requirements evaluated.
    pub total: usize,
    /// Hard (`must`) requirements passed.
    pub must_passed: usize,
    /// Hard (`must`) requirements failed or missing data.
    pub must_failed: usize,
    /// Advisory (`should`) requirements passed.
    pub should_passed: usize,
    /// Advisory (`should`) requirements failed or missing data.
    pub should_failed: usize,
}

/// System-wide end-to-end entity lead-time breakdown averaged across seeds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LeadTimeSummary {
    /// Average number of exited entities per seed.
    pub avg_exits_per_seed: f64,
    /// Mean end-to-end lead time in ticks across exited entities.
    pub lead_time_avg: Option<f64>,
    /// Mean p50 lead time in ticks across seeds.
    pub lead_time_p50: Option<f64>,
    /// Mean p95 lead time in ticks across seeds.
    pub lead_time_p95: Option<f64>,
    /// Worst-case maximum lead time observed across all seeds.
    pub lead_time_max: Option<u64>,
    /// Fraction of lead time spent in active value-add processing.
    pub value_add_ratio: Option<f64>,
    /// Fraction of lead time spent waiting in queues/combiners/seize waitlists.
    pub wait_ratio: Option<f64>,
    /// Fraction of lead time spent blocked waiting for downstream capacity.
    pub blocked_ratio: Option<f64>,
    /// Mean makespan (last entity exit tick) across seeds.
    pub makespan_avg: Option<f64>,
}

/// Kind of entity identified as a process bottleneck.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BottleneckKind {
    /// A primitive flow block (e.g. `Processor`, `Queue`, `TaktLine`).
    Block,
    /// A shared `ResourcePool`.
    Pool,
}

/// Ranked diagnostic finding attributing a process constraint or bottleneck.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BottleneckFinding {
    /// Whether this bottleneck is a block or a resource pool.
    pub kind: BottleneckKind,
    /// Hierarchical block path or resolved pool key.
    pub path: String,
    /// Normalized severity score (`0.0..=1.0`, higher = more severe).
    pub severity_score: f64,
    /// Primary observed symptom (e.g. `"high_utilization"`, `"resource_contention"`, `"downstream_blocking"`, `"queue_buildup"`, `"downtime"`).
    pub primary_symptom: String,
    /// Supporting numeric metrics for this bottleneck.
    pub metrics: BTreeMap<String, f64>,
    /// Actionable design recommendation for an agent or process owner.
    pub recommendation: String,
}

/// Complete formal verification report comparing a simulated process against [`RequirementsSpec`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct VerificationReport {
    /// Name of the evaluated `ModelIR`.
    pub model_name: String,
    /// Name of the evaluated `RequirementsSpec`.
    pub spec_name: String,
    /// Overall verification verdict.
    pub overall_status: VerificationStatus,
    /// Whether the model passed static validation (`des-validator`).
    pub static_valid: bool,
    /// Static validation diagnostics (serialized as JSON objects for schema decoupling).
    #[serde(default)]
    pub static_diagnostics: Vec<serde_json::Value>,
    /// Simulation horizon in ticks.
    pub stop_tick: u64,
    /// Optional warm-up reset tick.
    pub warmup_tick: Option<u64>,
    /// Deterministic seeds executed.
    pub seeds: Vec<u64>,
    /// Aggregate pass/fail counts.
    pub summary: VerificationSummary,
    /// Per-requirement evaluation results.
    pub results: Vec<RequirementResult>,
    /// System-wide end-to-end lead-time breakdown (if simulation ran).
    pub lead_time_summary: Option<LeadTimeSummary>,
    /// Ranked top process bottlenecks and actionable improvement levers.
    pub bottlenecks: Vec<BottleneckFinding>,
}

/// Outcome of a single candidate scenario in a side-by-side comparison.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ScenarioOutcome {
    /// Scenario name (e.g. `"baseline"`, `"add_reviewer"`, `"parallel_qa"`).
    pub name: String,
    /// Overall verification status for this scenario.
    pub overall_status: VerificationStatus,
    /// Summary pass/fail counts.
    pub summary: VerificationSummary,
    /// Per-requirement evaluation results.
    pub results: Vec<RequirementResult>,
    /// System-wide lead-time breakdown.
    pub lead_time_summary: Option<LeadTimeSummary>,
    /// Top bottlenecks for this scenario.
    pub bottlenecks: Vec<BottleneckFinding>,
    /// Requirement metric deltas vs. baseline (`candidate_mean - baseline_mean`), keyed by requirement ID.
    pub deltas_vs_baseline: BTreeMap<String, f64>,
}

/// Side-by-side comparison report across a baseline model and one or more candidate redesigns.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ScenarioComparisonReport {
    /// Name of the evaluated `RequirementsSpec`.
    pub spec_name: String,
    /// Simulation horizon in ticks.
    pub stop_tick: u64,
    /// Optional warm-up reset tick.
    pub warmup_tick: Option<u64>,
    /// Deterministic seeds executed for every scenario.
    pub seeds: Vec<u64>,
    /// Baseline scenario outcome.
    pub baseline: ScenarioOutcome,
    /// Candidate scenario outcomes.
    pub candidates: Vec<ScenarioOutcome>,
    /// Recommended scenario name (highest `must_passed`, then `should_passed`, then lowest lead time).
    pub recommended_scenario: String,
}

/// Model parameter mutated across values during a [`ParameterSweepReport`].
#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SweepTarget {
    /// Sweeps `capacity` of a root `ResourcePool` (e.g. staffing/headcount sizing).
    PoolCapacity {
        /// Pool name declared in `model.pools`.
        pool: String,
    },
    /// Sweeps `capacity` of a root `Processor` or `Queue` block (e.g. parallel lanes or buffer size).
    BlockCapacity {
        /// Root block ID declared in `model.blocks`.
        block_id: String,
    },
    /// Sweeps a root `Processor` block's constant duration in ticks (cycle-time sensitivity).
    ProcessorDuration {
        /// Root `Processor` block ID.
        block_id: String,
    },
    /// Sweeps a root `Source` block's constant interarrival in ticks (demand stress testing).
    SourceInterarrival {
        /// Root `Source` block ID.
        block_id: String,
    },
}

/// Outcome for a single tested parameter value in a parameter sweep.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SweepPointOutcome {
    /// Tested integer parameter value.
    pub value: u64,
    /// Overall verification status at this parameter value.
    pub overall_status: VerificationStatus,
    /// Summary pass/fail counts.
    pub summary: VerificationSummary,
    /// Per-requirement evaluation results.
    pub results: Vec<RequirementResult>,
    /// System-wide lead-time breakdown.
    pub lead_time_summary: Option<LeadTimeSummary>,
    /// Top ranked bottlenecks at this parameter value.
    pub bottlenecks: Vec<BottleneckFinding>,
}

/// Complete report of a parameter sweep evaluating a model across candidate parameter values.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ParameterSweepReport {
    /// Name of the evaluated `ModelIR`.
    pub model_name: String,
    /// Name of the evaluated `RequirementsSpec`.
    pub spec_name: String,
    /// Swept parameter target.
    pub target: SweepTarget,
    /// Simulation horizon in ticks.
    pub stop_tick: u64,
    /// Optional warm-up reset tick.
    pub warmup_tick: Option<u64>,
    /// Deterministic seeds executed for each sweep point.
    pub seeds: Vec<u64>,
    /// Outcomes in the order of tested values.
    pub points: Vec<SweepPointOutcome>,
    /// Minimum tested value that satisfied all `must` requirements (`None` if none passed).
    pub min_passing_value: Option<u64>,
    /// First tested value (in input order) that satisfied all `must` requirements.
    pub first_passing_value: Option<u64>,
}

