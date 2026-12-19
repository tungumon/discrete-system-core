//! Versioned Level 2 post-run visualization bundle IR types.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::EdgeSpec;
use crate::types::{BlockStateKind, CalendarAnchor, LayoutHint};

/// Current semantic version of the `VizBundle` JSON replay contract.
pub const VIZ_SCHEMA_VERSION: &str = "1.0.0";

/// Scope metadata describing tick bounds, module filter, and keyframe cadence.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct VizScopeMeta {
    /// Inclusive start tick of the recorded event/keyframe window.
    pub start_tick: u64,
    /// Inclusive end tick of the recorded event/keyframe window.
    pub end_tick: u64,
    /// Optional composite module subtree prefix restricting detailed event capture.
    #[serde(default)]
    pub module_prefix: Option<String>,
    /// Fixed tick interval between periodic keyframes.
    pub keyframe_interval: u64,
}

/// Static block metadata entry included in a bundle topology graph.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct VizTopologyBlock {
    /// Effective domain of the block.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<crate::SystemDomain>,
    /// Canonical slash-delimited block path.
    pub path: String,
    /// Block kind string (`source`, `queue`, `processor`, `sink`, `combiner`, `splitter`, `seize`, `release`).
    pub kind: String,
    /// Owning composite module path (`"root"` for top-level blocks).
    pub module: String,
    /// Configured capacity, if bounded.
    #[serde(default)]
    pub capacity: Option<u32>,
    /// Optional authored 2D schematic coordinate hint.
    #[serde(default)]
    pub layout: Option<LayoutHint>,
    /// Declared port names on this block.
    pub ports: Vec<String>,
    /// Optional human-readable description propagated from `BlockSpec`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Optional source-code traceability reference propagated from `BlockSpec`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_ref: Option<crate::CodeRef>,
    /// Binding associated with the modeled block.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reality_binding: Option<crate::RealityBinding>,
    /// Signal channel for a Signal or Await block.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal_channel: Option<String>,
}

/// Static graph topology snapshot exported alongside replay keyframes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct VizTopology {
    /// Primitive blocks included in the recorded scope.
    pub blocks: Vec<VizTopologyBlock>,
    /// Directed edges connecting scoped blocks (with initial active flag).
    pub edges: Vec<EdgeSpec>,
    /// Scoped resource pool keys.
    pub pools: Vec<String>,
}

/// Hierarchical composite module node enabling viewer drill-down and breadcrumbs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ModuleNode {
    /// Effective domain of the module.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<crate::SystemDomain>,
    /// Canonical slash-delimited module path (`"root"` for root).
    pub path: String,
    /// Blueprint name or `"root"`.
    pub blueprint: String,
    /// Parent module path (`None` for `"root"`).
    #[serde(default)]
    pub parent: Option<String>,
    /// Direct child module paths.
    pub child_modules: Vec<String>,
    /// Direct primitive block paths owned by this module.
    pub direct_blocks: Vec<String>,
    /// Optional human-readable description propagated from the composite `BlockSpec`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Optional source-code traceability reference propagated from the composite `BlockSpec`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_ref: Option<crate::CodeRef>,
    /// Binding associated with the modeled module.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reality_binding: Option<crate::RealityBinding>,
}

/// Point-in-time snapshot of a block stored inside a [`VizKeyframe`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct VizBlockSnapshot {
    /// Block path.
    pub path: String,
    /// Operational state at the keyframe tick.
    pub state: BlockStateKind,
    /// Current entity occupancy.
    pub occupancy: u32,
    /// Current configured capacity, if bounded.
    #[serde(default)]
    pub capacity: Option<u32>,
    /// Cumulative entries since stats start/reset.
    pub entries: u64,
    /// Cumulative exits since stats start/reset.
    pub exits: u64,
    /// Cumulative utilization ratio (`busy / elapsed`).
    pub utilization: f64,
    /// Effective efficiency excluding off-shift and disabled ticks.
    pub effective_efficiency: f64,
    /// Availability ratio (`(scheduled - down) / scheduled`).
    pub availability: f64,
    /// Overall Equipment Effectiveness (`availability * effective_efficiency * yield_rate`).
    pub oee: f64,
    /// Cumulative blocked ratio.
    pub blocked_ratio: f64,
    /// Cumulative starved ratio.
    pub starved_ratio: f64,
    /// Cumulative down ratio.
    pub down_ratio: f64,
    /// Mean block sojourn latency in ticks, if any exits completed.
    #[serde(default)]
    pub latency_avg: Option<f64>,
}

/// Point-in-time snapshot of a resource pool stored inside a [`VizKeyframe`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct VizPoolSnapshot {
    /// Resolved pool key.
    pub key: String,
    /// Current unit capacity.
    pub capacity: u32,
    /// Units currently seized.
    pub in_use: u32,
    /// Waitlist queue length.
    pub waiting: usize,
}

/// Minimal live entity summary captured in keyframes for random-access seeking.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct VizEntitySummary {
    /// Opaque entity integer identifier.
    pub entity_id: u64,
    /// Entity type name.
    pub entity_type: String,
    /// Block path currently holding the entity.
    pub block: String,
}

/// Complete replay state checkpoint enabling O(log N) binary-search timeline seeking.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct VizKeyframe {
    /// Tick of this checkpoint.
    pub tick: u64,
    /// Snapshots for all scoped blocks.
    pub blocks: Vec<VizBlockSnapshot>,
    /// Snapshots for all scoped pools.
    pub pools: Vec<VizPoolSnapshot>,
    /// Active edges as `(from_block, from_port, to_block, to_port)` tuples.
    pub active_edges: Vec<(String, String, String, String)>,
    /// Entities present inside scoped blocks at this tick.
    pub entities: Vec<VizEntitySummary>,
}

/// Compact replay event delta applied sequentially from the nearest preceding keyframe.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum VizEventDelta {
    /// Entity created at a `Source` block.
    EntityCreated {
        /// Event tick.
        tick: u64,
        /// Entity identifier.
        entity_id: u64,
        /// Entity type name.
        entity_type: String,
        /// Owning source block path.
        block: String,
    },
    /// Entity transferred across a directed edge.
    EntityTransfer {
        /// Event tick.
        tick: u64,
        /// Entity identifier.
        entity_id: u64,
        /// Entity type name.
        entity_type: String,
        /// Upstream block path.
        from_block: String,
        /// Upstream port name.
        from_port: String,
        /// Downstream block path.
        to_block: String,
        /// Downstream port name.
        to_port: String,
    },
    /// Entity exited the system at a `Sink`.
    EntityExited {
        /// Event tick.
        tick: u64,
        /// Entity identifier.
        entity_id: u64,
        /// Terminal sink block path.
        block: String,
    },
    /// Operational state or occupancy changed on a block.
    StateChanged {
        /// Event tick.
        tick: u64,
        /// Block path.
        block: String,
        /// New operational state.
        state: BlockStateKind,
        /// Updated occupancy.
        occupancy: u32,
    },
    /// Directed edge dynamically activated or deactivated.
    EdgeToggled {
        /// Event tick.
        tick: u64,
        /// Upstream block path.
        from_block: String,
        /// Upstream port name.
        from_port: String,
        /// Downstream block path.
        to_block: String,
        /// Downstream port name.
        to_port: String,
        /// `true` when active/connected, `false` when disconnected.
        active: bool,
    },
    /// Resource pool capacity or usage changed.
    PoolChanged {
        /// Event tick.
        tick: u64,
        /// Pool key.
        key: String,
        /// Updated capacity.
        capacity: u32,
        /// Updated units in use.
        in_use: u32,
        /// Updated waitlist count.
        waiting: usize,
    },
    /// Exception signal emitted on a block.
    ExceptionRaised {
        /// Event tick.
        tick: u64,
        /// Block path.
        block: String,
        /// Exception code.
        code: String,
        /// Human-readable message.
        message: String,
    },
    /// Block capacity dynamically resized.
    CapacityChanged {
        /// Event tick.
        tick: u64,
        /// Block path.
        block: String,
        /// Updated capacity (`None` for unbounded).
        capacity: Option<u32>,
    },
}

/// Full-run KPI trend sample retained even when detailed event recording is scoped.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct KpiTimePoint {
    /// Sample tick.
    pub tick: u64,
    /// Aggregate exit throughput per tick.
    pub throughput_per_tick: f64,
    /// Total live WIP across all blocks.
    pub total_wip: u32,
    /// Mean effective efficiency across blocks at `tick`.
    pub avg_effective_efficiency: f64,
    /// Mean OEE across blocks at `tick`.
    pub avg_oee: f64,
    /// Mean latency across blocks with completed exits at `tick`.
    #[serde(default)]
    pub avg_latency: Option<f64>,
    /// Per-block utilization snapshot at `tick`.
    pub block_utilization: BTreeMap<String, f64>,
}

/// Self-contained post-run Level 2 visualization replay bundle.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct VizBundle {
    /// Optional static, semantic, and human review evidence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conformance: Option<crate::ConformanceReport>,
    /// Optional descriptions of named signal channel boundaries.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub signal_contracts: BTreeMap<String, crate::BoundaryContract>,
    /// Executable prerequisite graph from the recorded model.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<crate::DependencyRule>,
    /// Schema version matching [`VIZ_SCHEMA_VERSION`].
    pub schema_version: String,
    /// Source model name.
    pub model_name: String,
    /// Final simulation tick of the run.
    pub end_tick: u64,
    /// Optional wall-clock calendar anchor.
    #[serde(default)]
    pub calendar_anchor: Option<CalendarAnchor>,
    /// Scoped recording parameters.
    pub scope: VizScopeMeta,
    /// Static topology metadata.
    pub topology: VizTopology,
    /// Hierarchical composite module tree.
    pub module_tree: Vec<ModuleNode>,
    /// Periodic keyframe checkpoints sorted by tick.
    pub keyframes: Vec<VizKeyframe>,
    /// Compact replay event deltas sorted by tick and emission order.
    pub events: Vec<VizEventDelta>,
    /// Full-run KPI trend time-series.
    pub kpi_series: Vec<KpiTimePoint>,
    /// Optional embedded formal verification report for single-file viewer rendering.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification: Option<crate::VerificationReport>,
}
