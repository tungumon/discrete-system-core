//! Read-only Observability Module computing exact KPIs, composite rollups, and filtered event traces.

use std::collections::BTreeMap;

use des_ir::{
    AllKpisSnapshot, BlockKpiSnapshot, ModuleKpiSnapshot, PoolKpiSnapshot, Tick, TraceEvent,
};

use crate::simulation::Simulation;
use crate::stats::BlockStatsSnapshot;

/// Filter applied when querying structured [`TraceEvent`] records.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TraceFilter {
    /// Optional block path prefix filter (matches exact path or subtree prefix).
    pub block_prefix: Option<String>,
    /// Inclusive minimum tick filter.
    pub from_tick: Option<u64>,
    /// Inclusive maximum tick filter.
    pub to_tick: Option<u64>,
}

/// Read-only KPI lens operating over encapsulated simulation snapshots with zero side effects.
#[derive(Copy, Clone, Debug, Default)]
pub struct Observability;

impl Observability {
    /// Computes precalculated KPIs for `block_path` at `sim.now()`.
    pub fn block_kpis(&self, sim: &Simulation, block_path: &str) -> Option<BlockKpiSnapshot> {
        self.block_kpis_at(sim, block_path, sim.now())
    }

    /// Computes precalculated KPIs for `block_path` at arbitrary tick `now` via virtual flush.
    pub fn block_kpis_at(
        &self,
        sim: &Simulation,
        block_path: &str,
        now: Tick,
    ) -> Option<BlockKpiSnapshot> {
        let raw = sim.block_stats_snapshot(block_path, now)?;
        Some(compute_block_kpis(block_path, &raw))
    }

    /// Computes aggregated rollup KPIs across all descendant primitive blocks of `module_path`.
    pub fn module_kpis(&self, sim: &Simulation, module_path: &str) -> Option<ModuleKpiSnapshot> {
        let tree = sim.module_tree();
        if !tree.contains(module_path) {
            return None;
        }
        let children = tree.child_blocks(module_path);
        let now = sim.now();
        let mut total_exits = 0_u64;
        let mut total_exceptions = 0_u64;
        let mut sum_util = 0.0;
        let mut sum_eff = 0.0;
        let mut sum_avail = 0.0;
        let mut max_blocked = 0.0_f64;
        let mut max_starved = 0.0_f64;
        let mut total_wip = 0_u32;

        // For total_exits on a composite module, sum exits of leaf/boundary or last-stage blocks.
        // Here we report the exit count of the last descendant block in topological/creation order
        // when child_blocks is non-empty, while keeping exceptions summed across all descendants.
        let mut count = 0usize;
        let mut last_exits = 0_u64;
        for bpath in &children {
            if let Some(kpi) = self.block_kpis_at(sim, bpath, now) {
                count += 1;
                last_exits = kpi.exits;
                total_exceptions += kpi.exceptions;
                sum_util += kpi.utilization;
                sum_eff += kpi.effective_efficiency;
                sum_avail += kpi.availability;
                max_blocked = max_blocked.max(kpi.blocked_ratio);
                max_starved = max_starved.max(kpi.starved_ratio);
                total_wip += kpi.current_wip;
            }
        }
        total_exits = total_exits.max(last_exits);
        let denom = count.max(1) as f64;
        Some(ModuleKpiSnapshot {
            module_path: module_path.to_string(),
            at_tick: now.0,
            block_count: count,
            total_exits,
            total_exceptions,
            avg_utilization: sum_util / denom,
            avg_effective_efficiency: sum_eff / denom,
            avg_availability: sum_avail / denom,
            max_blocked_ratio: max_blocked,
            max_starved_ratio: max_starved,
            total_wip,
        })
    }

    /// Computes KPIs for a single resource pool at `sim.now()`.
    pub fn pool_kpis(&self, sim: &Simulation, pool_key: &str) -> Option<PoolKpiSnapshot> {
        sim.pool_kpis(pool_key, sim.now())
    }

    /// Computes a full snapshot covering every block, module, and resource pool at `sim.now()`.
    pub fn all_kpis(&self, sim: &Simulation) -> AllKpisSnapshot {
        let now = sim.now();
        let mut blocks = BTreeMap::new();
        for bpath in sim.block_paths() {
            if let Some(k) = self.block_kpis_at(sim, &bpath, now) {
                blocks.insert(bpath, k);
            }
        }
        let mut modules = BTreeMap::new();
        for entry in sim.module_tree().entries() {
            if let Some(mk) = self.module_kpis(sim, &entry.path) {
                modules.insert(entry.path.clone(), mk);
            }
        }
        let mut pools = BTreeMap::new();
        for pkey in sim.pool_keys() {
            if let Some(pk) = sim.pool_kpis(&pkey, now) {
                pools.insert(pkey, pk);
            }
        }
        let takt_lines = sim.takt_line_kpis(now);
        AllKpisSnapshot {
            at_tick: now.0,
            polling_events: sim.polling_events_count(),
            blocks,
            modules,
            pools,
            takt_lines,
        }
    }
}

/// Computes canonical [`BlockKpiSnapshot`] formulas from a virtual-flushed [`BlockStatsSnapshot`].
pub fn compute_block_kpis(block_path: &str, raw: &BlockStatsSnapshot) -> BlockKpiSnapshot {
    let elapsed = raw.elapsed_ticks as f64;
    let scheduled_ticks = raw
        .elapsed_ticks
        .saturating_sub(raw.off_shift_ticks)
        .saturating_sub(raw.disabled_ticks);
    let scheduled = scheduled_ticks as f64;

    let utilization = if elapsed > 0.0 {
        raw.busy_ticks as f64 / elapsed
    } else {
        0.0
    };
    let effective_efficiency = if scheduled > 0.0 {
        raw.busy_ticks as f64 / scheduled
    } else {
        0.0
    };
    let availability = if scheduled > 0.0 {
        scheduled_ticks.saturating_sub(raw.down_ticks) as f64 / scheduled
    } else {
        1.0
    };
    let blocked_ratio = if elapsed > 0.0 {
        raw.blocked_ticks as f64 / elapsed
    } else {
        0.0
    };
    let starved_ratio = if elapsed > 0.0 {
        raw.starved_ticks as f64 / elapsed
    } else {
        0.0
    };
    let down_ratio = if elapsed > 0.0 {
        raw.down_ticks as f64 / elapsed
    } else {
        0.0
    };
    let throughput = if elapsed > 0.0 {
        raw.exits as f64 / elapsed
    } else {
        0.0
    };
    let quality_denom = raw.exits + raw.exceptions;
    let yield_rate = if quality_denom > 0 {
        raw.exits as f64 / quality_denom as f64
    } else {
        1.0
    };
    let oee = (availability * effective_efficiency * yield_rate).clamp(0.0, 1.0);
    let avg_wip = if elapsed > 0.0 {
        raw.occupancy_time_sum as f64 / elapsed
    } else {
        raw.current_occupancy as f64
    };

    let mut samples = raw.sojourn_samples.clone();
    samples.sort_unstable();
    let latency_min = samples.first().copied();
    let latency_max = samples.last().copied();
    let latency_avg = if samples.is_empty() {
        None
    } else {
        Some(samples.iter().copied().sum::<u64>() as f64 / samples.len() as f64)
    };
    let latency_p50 = percentile(&samples, 0.50);
    let latency_p95 = percentile(&samples, 0.95);

    BlockKpiSnapshot {
        block_path: block_path.to_string(),
        at_tick: raw.at_tick.0,
        elapsed_ticks: raw.elapsed_ticks,
        current_state: raw.current_state,
        utilization,
        effective_efficiency,
        availability,
        blocked_ratio,
        starved_ratio,
        down_ratio,
        throughput,
        yield_rate,
        oee,
        current_wip: raw.current_occupancy,
        max_wip: raw.max_occupancy,
        avg_wip,
        entries: raw.entries,
        exits: raw.exits,
        aborted: raw.aborted,
        exceptions: raw.exceptions,
        latency_min,
        latency_max,
        latency_avg,
        latency_p50,
        latency_p95,
    }
}

/// Filters `events` deterministically by block prefix and optional inclusive tick range.
pub fn filter_trace_events(events: &[TraceEvent], filter: &TraceFilter) -> Vec<TraceEvent> {
    events
        .iter()
        .filter(|e| {
            if let Some(from) = filter.from_tick {
                if e.tick < from {
                    return false;
                }
            }
            if let Some(to) = filter.to_tick {
                if e.tick > to {
                    return false;
                }
            }
            if let Some(prefix) = &filter.block_prefix {
                if !e.block.starts_with(prefix) {
                    return false;
                }
            }
            true
        })
        .cloned()
        .collect()
}

fn percentile(sorted: &[u64], q: f64) -> Option<u64> {
    if sorted.is_empty() {
        return None;
    }
    let idx = ((sorted.len() - 1) as f64 * q).round() as usize;
    sorted.get(idx).copied()
}
