//! Canonical serializable KPI snapshots and structured trace records shared by `des-core`, `des-py`, `des-mcp`, and `VizBundle`.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::types::BlockStateKind;

/// Precalculated point-in-time KPIs for a single primitive block.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BlockKpiSnapshot {
    /// Hierarchical block path.
    pub block_path: String,
    /// Query simulation tick.
    pub at_tick: u64,
    /// Elapsed ticks since stats start or last warm-up reset.
    pub elapsed_ticks: u64,
    /// Current operational state.
    pub current_state: BlockStateKind,
    /// `busy_ticks / elapsed_ticks` (`0.0` when `elapsed_ticks == 0`).
    pub utilization: f64,
    /// `busy_ticks / scheduled_ticks` where `scheduled_ticks = elapsed_ticks - off_shift_ticks - disabled_ticks`.
    pub effective_efficiency: f64,
    /// `(scheduled_ticks - down_ticks) / scheduled_ticks` (`1.0` when `scheduled_ticks == 0`).
    pub availability: f64,
    /// `blocked_ticks / elapsed_ticks`.
    pub blocked_ratio: f64,
    /// `starved_ticks / elapsed_ticks`.
    pub starved_ratio: f64,
    /// `down_ticks / elapsed_ticks`.
    pub down_ratio: f64,
    /// `exits / elapsed_ticks`.
    pub throughput: f64,
    /// `exits / (exits + exceptions)` (`1.0` when denominator is `0`).
    pub yield_rate: f64,
    /// Overall Equipment Effectiveness (`availability * effective_efficiency * yield_rate`).
    pub oee: f64,
    /// Current entity occupancy.
    pub current_wip: u32,
    /// Maximum entity occupancy since start/reset.
    pub max_wip: u32,
    /// Time-weighted average occupancy (`occupancy_time_sum / elapsed_ticks`).
    pub avg_wip: f64,
    /// Total entity entries.
    pub entries: u64,
    /// Total normal entity exits.
    pub exits: u64,
    /// Total aborted job attempts.
    pub aborted: u64,
    /// Total exceptions raised.
    pub exceptions: u64,
    /// Minimum recorded block sojourn time in ticks.
    pub latency_min: Option<u64>,
    /// Maximum recorded block sojourn time in ticks.
    pub latency_max: Option<u64>,
    /// Mean recorded block sojourn time in ticks.
    pub latency_avg: Option<f64>,
    /// 50th percentile (median) sojourn time in ticks.
    pub latency_p50: Option<u64>,
    /// 95th percentile sojourn time in ticks.
    pub latency_p95: Option<u64>,
}

/// Aggregated KPI rollup for a `CompositeBlock` module subtree.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ModuleKpiSnapshot {
    /// Hierarchical module path (e.g., `"line_a/ws_1"` or `"root"`).
    pub module_path: String,
    /// Query simulation tick.
    pub at_tick: u64,
    /// Number of descendant primitive blocks included in the rollup.
    pub block_count: usize,
    /// Sum of `exits` across descendant blocks (or sink exits when leaf).
    pub total_exits: u64,
    /// Sum of `exceptions` across descendant blocks.
    pub total_exceptions: u64,
    /// Mean `utilization` across descendant blocks.
    pub avg_utilization: f64,
    /// Mean `effective_efficiency` across descendant blocks.
    pub avg_effective_efficiency: f64,
    /// Mean `availability` across descendant blocks.
    pub avg_availability: f64,
    /// Maximum `blocked_ratio` among descendant blocks (bottleneck indicator).
    pub max_blocked_ratio: f64,
    /// Maximum `starved_ratio` among descendant blocks.
    pub max_starved_ratio: f64,
    /// Sum of current WIP across descendant blocks.
    pub total_wip: u32,
}

/// Precalculated KPIs for a `ResourcePool`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PoolKpiSnapshot {
    /// Resolved pool key (`global::<name>` or `local::<module>::<name>`).
    pub pool_key: String,
    /// Query simulation tick.
    pub at_tick: u64,
    /// Current capacity.
    pub capacity: u32,
    /// Current units in use.
    pub in_use: u32,
    /// Current available units.
    pub available: u32,
    /// Time-weighted utilization (`busy_unit_ticks / capacity_unit_ticks`).
    pub utilization: f64,
    /// Total successful seize grants.
    pub total_seizes: u64,
    /// Total acquire attempts blocked by contention.
    pub contention_count: u64,
    /// Average waitlist duration for queued seizes in ticks.
    pub avg_wait_ticks: f64,
}

/// Precalculated KPIs for a pulsed [`TaktLineSpec`](crate::takt::TaktLineSpec) block.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TaktLineKpi {
    /// Hierarchical block path of the takt line.
    pub line_path: String,
    /// Query simulation tick.
    pub at_tick: u64,
    /// Total completed synchronous takt pulses.
    pub takt_cycles: u64,
    /// Cumulative ticks the takt line was held by Stop-and-Fix / ForceStopAndFix Andon stops.
    pub andon_stop_ticks: u64,
    /// Number of takt cycles delayed by an Andon stop.
    pub andon_stop_count: u64,
    /// Cumulative ticks the takt line was held waiting for a blocked downstream output port.
    pub blocked_takt_ticks: u64,
    /// Cumulative unfinished work ticks pushed across station boundaries as traveled work.
    pub traveled_work_ticks: u64,
    /// Count of entities that experienced at least one traveled-work push-through.
    pub traveled_work_entities: u64,
    /// Total geometric/process constraint violations triggered on this line.
    pub constraint_violations: u64,
    /// Cumulative processing ticks spent in the End-of-Line rework bay (including teardown penalties).
    pub eol_rework_ticks: u64,
}

/// Combined KPI report for an entire simulation snapshot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AllKpisSnapshot {
    /// Simulation tick when the snapshot was read.
    pub at_tick: u64,
    /// Total polling events executed (always `0`).
    pub polling_events: u64,
    /// Per-block KPIs keyed by block path.
    pub blocks: BTreeMap<String, BlockKpiSnapshot>,
    /// Per-module rollup KPIs keyed by module path.
    pub modules: BTreeMap<String, ModuleKpiSnapshot>,
    /// Per-pool KPIs keyed by resolved pool key.
    pub pools: BTreeMap<String, PoolKpiSnapshot>,
    /// Per-takt-line KPIs keyed by block path.
    #[serde(default)]
    pub takt_lines: BTreeMap<String, TaktLineKpi>,
}

/// Category of a structured simulation event trace entry.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TraceEventKind {
    /// Block operational state changed.
    StateChange,
    /// Entity transferred between blocks.
    Transfer,
    /// Failure/breakdown triggered.
    Breakdown,
    /// Maintenance repair completed.
    Repair,
    /// Exception raised or routed.
    Exception,
    /// Dynamic runtime command applied or rejected.
    DynamicMutation,
}

/// Structured trace record emitted by the Observability Module for diagnosis and replay.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TraceEvent {
    /// Simulation tick of the event.
    pub tick: u64,
    /// Event category.
    pub kind: TraceEventKind,
    /// Primary block path associated with the event.
    pub block: String,
    /// Concise structured detail message.
    pub details: String,
}
