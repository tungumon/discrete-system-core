//! Declarative pulsed (takt) assembly line and PERT/constraint `TaskGraph` IR specifications.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::availability::FailureModelSpec;
use crate::expr::Expr;

/// Policy controlling where unfinished (traveled) work may be executed under [`TaktMode::PushThrough`].
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CarryoverPolicy {
    /// Unfinished work travels untouched to the End-of-Line rework bay.
    #[default]
    EndOfLineOnly,
    /// Downstream stations may execute carried-over tasks during spare takt slack if listed as eligible.
    DownstreamIfEligible,
}

/// Operating mode of a pulsed [`TaktLineSpec`] when a station has unfinished work at a takt pulse.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum TaktMode {
    /// Reactive Andon barrier: hold all stations until the slowest finishes, then shift synchronously.
    StopAndFix,
    /// Preempt unfinished work at the exact takt tick, attach remaining work to the entity, and shift on time.
    PushThrough {
        /// Policy governing whether downstream stations may absorb carried-over work.
        #[serde(default)]
        carryover: CarryoverPolicy,
    },
}

/// Action taken when a geometric/process constraint is violated or about to be violated.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "policy", rename_all = "snake_case")]
pub enum ViolationPolicy {
    /// Override `PushThrough` and hold the takt line reactively until the prerequisite/target task completes.
    ForceStopAndFix,
    /// Allow execution to continue, but add an extra teardown/redo duration when executing the blocked task later.
    TeardownPenalty {
        /// Compiled expression yielding additional teardown/redo ticks.
        penalty: Expr,
    },
    /// Flag the entity as unrecoverable and route it out of the line's `exception` output port.
    RouteToException,
}

/// Single work package / task within a developer-defined [`TaskGraphSpec`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TaskSpec {
    /// Unique task identifier within the owning [`TaskGraphSpec`].
    pub id: String,
    /// Primary takt station ID assigned to perform this task.
    pub assigned_station: String,
    /// Compiled expression yielding the task's base processing duration in ticks.
    pub duration: Expr,
    /// Additional downstream station IDs permitted to perform this task under `DownstreamIfEligible`.
    #[serde(default)]
    pub eligible_stations: Vec<String>,
    /// Whether this task is physically possible to finish in the End-of-Line rework bay.
    #[serde(default = "default_true")]
    pub can_do_at_eol: bool,
}

/// Hard precedence edge (`prerequisite` must complete before `dependent` may start).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PrecedenceEdge {
    /// Task ID that must be completed first.
    pub prerequisite: String,
    /// Task ID that depends on `prerequisite`.
    pub dependent: String,
    /// Optional violation policy applied when `prerequisite` is still open at `dependent`'s station.
    #[serde(default)]
    pub on_violation: Option<ViolationPolicy>,
}

/// Geometric or process access-lock constraint: completing `closing_task` while `target_task` is open blocks access.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AccessLockConstraint {
    /// Task whose completion closes physical/process access to `target_task`.
    pub closing_task: String,
    /// Task whose access is blocked if still open when `closing_task` runs.
    pub target_task: String,
    /// Policy enforced when this access lock is triggered.
    pub on_violation: ViolationPolicy,
}

/// Declarative PERT / precedence and geometric-lock constraint graph attached to a [`TaktLineSpec`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TaskGraphSpec {
    /// All work packages performed across the takt line.
    #[serde(default)]
    pub tasks: Vec<TaskSpec>,
    /// Directed `HardPrecedence` edges (`prerequisite -> dependent`); must be acyclic.
    #[serde(default)]
    pub precedences: Vec<PrecedenceEdge>,
    /// Geometric/process access locks (`closing_task` locks `target_task`).
    #[serde(default)]
    pub access_locks: Vec<AccessLockConstraint>,
}

/// Single station slot inside an ordered [`TaktLineSpec`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TaktStationSpec {
    /// Unique station identifier within the owning takt line.
    pub id: String,
    /// Optional station-level processing duration used when no [`TaskGraphSpec`] tasks are assigned here.
    #[serde(default)]
    pub duration: Option<Expr>,
    /// Optional availability schedule name in scope.
    #[serde(default)]
    pub schedule: Option<String>,
    /// Optional failure/repair models attached to this station.
    #[serde(default)]
    pub failures: Vec<FailureModelSpec>,
}

/// Optional End-of-Line rework / hospital bay completing outstanding traveled work after the last takt station.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EndOfLineReworkSpec {
    /// Maximum concurrent entities undergoing end-of-line rework.
    #[serde(default = "default_one")]
    pub capacity: u32,
    /// Optional availability schedule name in scope.
    #[serde(default)]
    pub schedule: Option<String>,
}

/// Complete specification of a pulsed (takt) assembly line block.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TaktLineSpec {
    /// Fixed takt interval in integer simulation ticks (must be `> 0`).
    pub takt_time: u64,
    /// Stop-and-Fix or Push-Through operating mode.
    pub mode: TaktMode,
    /// Ordered sequence of stations from entry (`0`) to exit (`N - 1`).
    pub stations: Vec<TaktStationSpec>,
    /// Optional developer-defined PERT precedence and geometric-lock task graph.
    #[serde(default)]
    pub task_graph: Option<TaskGraphSpec>,
    /// Optional End-of-Line rework bay completing outstanding work after the last station.
    #[serde(default)]
    pub eol_rework: Option<EndOfLineReworkSpec>,
}

fn default_true() -> bool {
    true
}

fn default_one() -> u32 {
    1
}
