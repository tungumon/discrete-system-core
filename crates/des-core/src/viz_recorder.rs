//! Keyframe-indexed, scoped Level 2 visualization bundle recorder (`VizBundle`).

use des_ir::{
    CalendarAnchor, KpiTimePoint, ModuleNode, VizBlockSnapshot, VizBundle, VizEntitySummary,
    VizEventDelta, VizKeyframe, VizPoolSnapshot, VizScopeMeta, VizTopology, VizTopologyBlock,
    VIZ_SCHEMA_VERSION,
};
use serde::{Deserialize, Serialize};

/// Configuration controlling Level 2 post-run visualization recording.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VizConfig {
    /// Fixed tick interval between periodic full-state keyframes (`>= 1`).
    pub keyframe_interval: u64,
    /// Optional inclusive start tick restricting detailed keyframes and event deltas.
    #[serde(default)]
    pub start_tick: Option<u64>,
    /// Optional inclusive end tick restricting detailed keyframes and event deltas.
    #[serde(default)]
    pub end_tick: Option<u64>,
    /// Optional composite module subtree prefix restricting detailed capture.
    #[serde(default)]
    pub module_prefix: Option<String>,
}

impl Default for VizConfig {
    fn default() -> Self {
        Self {
            keyframe_interval: 100,
            start_tick: None,
            end_tick: None,
            module_prefix: None,
        }
    }
}

/// Internal recorder accumulating periodic keyframes, scoped event deltas, and full-run KPI series.
#[derive(Clone, Debug)]
pub(crate) struct VizRecorder {
    config: VizConfig,
    model_name: String,
    calendar_anchor: Option<CalendarAnchor>,
    next_sample_tick: u64,
    keyframes: Vec<VizKeyframe>,
    events: Vec<VizEventDelta>,
    kpi_series: Vec<KpiTimePoint>,
}

impl VizRecorder {
    pub(crate) fn new(
        config: VizConfig,
        model_name: String,
        calendar_anchor: Option<CalendarAnchor>,
        initial_tick: u64,
    ) -> Self {
        let mut normalized = config;
        normalized.keyframe_interval = normalized.keyframe_interval.max(1);
        Self {
            config: normalized,
            model_name,
            calendar_anchor,
            next_sample_tick: initial_tick,
            keyframes: Vec::new(),
            events: Vec::new(),
            kpi_series: Vec::new(),
        }
    }

    pub(crate) fn next_sample_tick(&self) -> u64 {
        self.next_sample_tick
    }

    pub(crate) fn advance_sample_tick(&mut self) {
        self.next_sample_tick = self
            .next_sample_tick
            .saturating_add(self.config.keyframe_interval);
    }

    pub(crate) fn in_tick_window(&self, tick: u64) -> bool {
        let start = self.config.start_tick.unwrap_or(0);
        let end = self.config.end_tick.unwrap_or(u64::MAX);
        tick >= start && tick <= end
    }

    pub(crate) fn in_module_scope(&self, path: &str) -> bool {
        match &self.config.module_prefix {
            None => true,
            Some(prefix) if prefix.is_empty() || prefix == "root" => true,
            Some(prefix) => {
                path == prefix || path.starts_with(&format!("{prefix}/"))
            }
        }
    }

    pub(crate) fn record_event(&mut self, tick: u64, delta: VizEventDelta) {
        if !self.in_tick_window(tick) {
            return;
        }
        let in_scope = match &delta {
            VizEventDelta::EntityCreated { block, .. }
            | VizEventDelta::EntityExited { block, .. }
            | VizEventDelta::StateChanged { block, .. }
            | VizEventDelta::ExceptionRaised { block, .. }
            | VizEventDelta::CapacityChanged { block, .. } => self.in_module_scope(block),
            VizEventDelta::EntityTransfer {
                from_block,
                to_block,
                ..
            }
            | VizEventDelta::EdgeToggled {
                from_block,
                to_block,
                ..
            } => self.in_module_scope(from_block) || self.in_module_scope(to_block),
            VizEventDelta::PoolChanged { .. } => true,
        };
        if in_scope {
            self.events.push(delta);
        }
    }

    pub(crate) fn record_kpi_point(&mut self, point: KpiTimePoint) {
        if self
            .kpi_series
            .last()
            .is_some_and(|last| last.tick == point.tick)
        {
            return;
        }
        self.kpi_series.push(point);
    }

    pub(crate) fn record_keyframe(&mut self, keyframe: VizKeyframe) {
        if !self.in_tick_window(keyframe.tick) {
            return;
        }
        if self
            .keyframes
            .last()
            .is_some_and(|last| last.tick == keyframe.tick)
        {
            return;
        }
        self.keyframes.push(keyframe);
    }

    pub(crate) fn build_bundle(
        &self,
        end_tick: u64,
        blocks: Vec<VizTopologyBlock>,
        edges: Vec<des_ir::EdgeSpec>,
        pools: Vec<String>,
        module_tree: Vec<ModuleNode>,
    ) -> VizBundle {
        let scope = VizScopeMeta {
            start_tick: self.config.start_tick.unwrap_or(0),
            end_tick: self.config.end_tick.unwrap_or(end_tick),
            module_prefix: self.config.module_prefix.clone(),
            keyframe_interval: self.config.keyframe_interval,
        };
        VizBundle {
            conformance: None,
            signal_contracts: Default::default(),
            dependencies: Vec::new(),
            schema_version: VIZ_SCHEMA_VERSION.to_string(),
            model_name: self.model_name.clone(),
            end_tick,
            calendar_anchor: self.calendar_anchor.clone(),
            scope,
            topology: VizTopology {
                blocks,
                edges,
                pools,
            },
            module_tree,
            keyframes: self.keyframes.clone(),
            events: self.events.clone(),
            kpi_series: self.kpi_series.clone(),
            verification: None,
        }
    }

    #[allow(dead_code)]
    pub(crate) fn last_kpi_tick(&self) -> Option<u64> {
        self.kpi_series.last().map(|p| p.tick)
    }

    pub(crate) fn make_block_snapshot(
        path: String,
        state: des_ir::BlockStateKind,
        occupancy: u32,
        capacity: Option<u32>,
        kpi: &des_ir::BlockKpiSnapshot,
    ) -> VizBlockSnapshot {
        VizBlockSnapshot {
            path,
            state,
            occupancy,
            capacity,
            entries: kpi.entries,
            exits: kpi.exits,
            utilization: kpi.utilization,
            effective_efficiency: kpi.effective_efficiency,
            availability: kpi.availability,
            oee: kpi.oee,
            blocked_ratio: kpi.blocked_ratio,
            starved_ratio: kpi.starved_ratio,
            down_ratio: kpi.down_ratio,
            latency_avg: kpi.latency_avg,
        }
    }

    pub(crate) fn make_pool_snapshot(
        key: String,
        capacity: u32,
        in_use: u32,
        waiting: usize,
    ) -> VizPoolSnapshot {
        VizPoolSnapshot {
            key,
            capacity,
            in_use,
            waiting,
        }
    }

    pub(crate) fn make_entity_summary(
        entity_id: u64,
        entity_type: &str,
        block: &str,
    ) -> VizEntitySummary {
        VizEntitySummary {
            entity_id,
            entity_type: entity_type.to_string(),
            block: block.to_string(),
        }
    }
}
