//! Encapsulated zero-polling TaktLine runtime state, entity task ledger, and KPI tracking.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use des_ir::{
    CarryoverPolicy, TaktLineKpi, TaktLineSpec, TaktMode, Tick, ViolationPolicy,
};

use crate::entity::Entity;
use crate::fel::EventSeq;

/// Execution status of a single task on an entity traversing a [`TaktLineState`].
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) enum TaskStatus {
    Pending,
    InProgress,
    Completed,
}

/// Per-entity progress record for one task in a TaktLine's task graph.
#[derive(Clone, Debug)]
pub(crate) struct TaskProgress {
    pub task_id: String,
    pub assigned_station_idx: usize,
    pub eligible_station_idxs: BTreeSet<usize>,
    pub can_do_at_eol: bool,
    pub status: TaskStatus,
    pub remaining_ticks: u64,
    pub teardown_penalty_ticks: u64,
}

/// Entity paired with its deterministic task ledger while inside a TaktLine.
#[derive(Clone, Debug)]
pub(crate) struct TaktEntity {
    pub entity: Entity,
    pub tasks: BTreeMap<String, TaskProgress>,
    pub had_traveled_work: bool,
}

impl TaktEntity {
    /// Returns `true` if any task has not yet reached [`TaskStatus::Completed`].
    pub(crate) fn has_open_tasks(&self) -> bool {
        self.tasks.values().any(|t| t.status != TaskStatus::Completed)
    }

    /// Returns `true` if any open task cannot be performed in the End-of-Line rework bay.
    pub(crate) fn has_impossible_eol_task(&self) -> bool {
        self.tasks
            .values()
            .any(|t| t.status != TaskStatus::Completed && !t.can_do_at_eol)
    }

    /// Returns total remaining + teardown penalty ticks across all open tasks.
    pub(crate) fn total_open_rework_ticks(&self) -> u64 {
        self.tasks
            .values()
            .filter(|t| t.status != TaskStatus::Completed)
            .map(|t| t.remaining_ticks.saturating_add(t.teardown_penalty_ticks))
            .sum()
    }
}

/// Single station slot inside an ordered [`TaktLineState`].
#[derive(Clone, Debug)]
pub(crate) struct StationSlot {
    pub occupant: Option<TaktEntity>,
    pub active_task_id: Option<String>,
    pub active_task_ends_at: Option<Tick>,
    pub active_event: Option<EventSeq>,
    pub active_job_id: u64,
}

/// Active End-of-Line rework bay job.
#[derive(Clone, Debug)]
pub(crate) struct EolJob {
    pub job_id: u64,
    pub entity: Entity,
    pub event_seq: EventSeq,
    pub rework_ticks: u64,
}

/// Runtime state of a zero-polling [`des_ir::BlockKind::TaktLine`] block.
#[derive(Clone, Debug)]
pub(crate) struct TaktLineState {
    pub spec: TaktLineSpec,
    pub station_index: BTreeMap<String, usize>,
    pub slots: Vec<StationSlot>,
    pub pulse_event: Option<EventSeq>,
    pub andon_hold_since: Option<Tick>,
    pub blocked_hold_since: Option<Tick>,
    pub eol_waiting: VecDeque<TaktEntity>,
    pub eol_in_flight: Vec<EolJob>,
    pub completed: VecDeque<Entity>,
    pub exception_pending: VecDeque<Entity>,
    pub next_job_id: u64,
    pub takt_cycles: u64,
    pub andon_stop_ticks: u64,
    pub andon_stop_count: u64,
    pub blocked_takt_ticks: u64,
    pub traveled_work_ticks: u64,
    pub traveled_work_entities: u64,
    pub constraint_violations: u64,
    pub eol_rework_ticks: u64,
}

impl TaktLineState {
    /// Initializes runtime state from a validated [`TaktLineSpec`].
    pub(crate) fn new(spec: TaktLineSpec) -> Self {
        let mut station_index = BTreeMap::new();
        let mut slots = Vec::with_capacity(spec.stations.len());
        for (idx, stn) in spec.stations.iter().enumerate() {
            station_index.insert(stn.id.clone(), idx);
            slots.push(StationSlot {
                occupant: None,
                active_task_id: None,
                active_task_ends_at: None,
                active_event: None,
                active_job_id: 0,
            });
        }
        Self {
            spec,
            station_index,
            slots,
            pulse_event: None,
            andon_hold_since: None,
            blocked_hold_since: None,
            eol_waiting: VecDeque::new(),
            eol_in_flight: Vec::new(),
            completed: VecDeque::new(),
            exception_pending: VecDeque::new(),
            next_job_id: 1,
            takt_cycles: 0,
            andon_stop_ticks: 0,
            andon_stop_count: 0,
            blocked_takt_ticks: 0,
            traveled_work_ticks: 0,
            traveled_work_entities: 0,
            constraint_violations: 0,
            eol_rework_ticks: 0,
        }
    }

    /// Returns `true` if any station slot currently holds an entity.
    pub(crate) fn has_any_station_occupant(&self) -> bool {
        self.slots.iter().any(|s| s.occupant.is_some())
    }

    /// Total entity WIP inside the takt line (stations + EOL rework + output buffers).
    pub(crate) fn total_wip(&self) -> u32 {
        let stn_wip = self.slots.iter().filter(|s| s.occupant.is_some()).count();
        (stn_wip
            + self.eol_waiting.len()
            + self.eol_in_flight.len()
            + self.completed.len()
            + self.exception_pending.len()) as u32
    }

    /// Returns `true` if any station currently has an active in-progress task or EOL job running.
    pub(crate) fn is_actively_working(&self) -> bool {
        self.slots.iter().any(|s| s.active_task_id.is_some()) || !self.eol_in_flight.is_empty()
    }

    /// Returns `true` if `slots[0]` is empty and ready to accept an incoming entity.
    pub(crate) fn can_accept_entry(&self) -> bool {
        self.slots.first().is_some_and(|s| s.occupant.is_none())
    }

    /// Returns `true` if the takt pulse must currently hold due to `StopAndFix` or a `ForceStopAndFix` constraint.
    pub(crate) fn must_hold_for_andon(&self) -> bool {
        match self.spec.mode {
            TaktMode::StopAndFix => self.slots.iter().any(|s| s.active_task_id.is_some()),
            TaktMode::PushThrough { .. } => {
                let Some(tg) = &self.spec.task_graph else {
                    return false;
                };
                for (stn_idx, slot) in self.slots.iter().enumerate() {
                    let Some(occ) = &slot.occupant else {
                        continue;
                    };
                    for task in occ.tasks.values() {
                        if task.status == TaskStatus::Completed
                            || task.assigned_station_idx != stn_idx
                        {
                            continue;
                        }
                        let forced_by_lock = tg.access_locks.iter().any(|l| {
                            l.target_task == task.task_id
                                && matches!(l.on_violation, ViolationPolicy::ForceStopAndFix)
                        });
                        let forced_by_prec = tg.precedences.iter().any(|p| {
                            p.prerequisite == task.task_id
                                && matches!(p.on_violation, Some(ViolationPolicy::ForceStopAndFix))
                        });
                        if forced_by_lock || forced_by_prec {
                            return true;
                        }
                    }
                }
                false
            }
        }
    }

    /// Returns `true` if the last station cannot advance because the output buffer is blocked.
    pub(crate) fn must_hold_for_blocked_output(&self) -> bool {
        let last_occupied = self.slots.last().is_some_and(|s| s.occupant.is_some());
        last_occupied && self.spec.eol_rework.is_none() && !self.completed.is_empty()
    }

    /// Selects the next runnable task ID for `station_idx` (or `Err(true)` if a `RouteToException` precedence violation occurs).
    pub(crate) fn pick_next_runnable_task(&self, station_idx: usize) -> Result<Option<String>, bool> {
        let Some(slot) = self.slots.get(station_idx) else {
            return Ok(None);
        };
        let Some(occ) = &slot.occupant else {
            return Ok(None);
        };

        let allow_downstream = matches!(
            self.spec.mode,
            TaktMode::PushThrough {
                carryover: CarryoverPolicy::DownstreamIfEligible
            }
        );

        let precedences = self
            .spec
            .task_graph
            .as_ref()
            .map(|tg| tg.precedences.as_slice())
            .unwrap_or(&[]);

        let mut candidates: Vec<&TaskProgress> = occ
            .tasks
            .values()
            .filter(|t| {
                if t.status != TaskStatus::Pending {
                    return false;
                }
                if t.assigned_station_idx == station_idx {
                    true
                } else {
                    allow_downstream
                        && t.assigned_station_idx < station_idx
                        && t.eligible_station_idxs.contains(&station_idx)
                }
            })
            .collect();

        // Deterministic order: earlier assigned stations first (prerequisites), then task_id.
        candidates.sort_by(|a, b| {
            a.assigned_station_idx
                .cmp(&b.assigned_station_idx)
                .then_with(|| a.task_id.cmp(&b.task_id))
        });

        for cand in candidates {
            let mut unmet_exception = false;
            let mut prereqs_met = true;
            for edge in precedences {
                if edge.dependent == cand.task_id {
                    let done = occ
                        .tasks
                        .get(&edge.prerequisite)
                        .is_some_and(|p| p.status == TaskStatus::Completed);
                    if !done {
                        prereqs_met = false;
                        if matches!(edge.on_violation, Some(ViolationPolicy::RouteToException)) {
                            unmet_exception = true;
                        }
                    }
                }
            }
            if prereqs_met {
                return Ok(Some(cand.task_id.clone()));
            }
            if unmet_exception {
                return Err(true);
            }
        }

        Ok(None)
    }

    /// Exports a point-in-time [`TaktLineKpi`] snapshot.
    pub(crate) fn kpi_snapshot(&self, line_path: &str, now: Tick) -> TaktLineKpi {
        let live_andon = self
            .andon_hold_since
            .map(|t0| now.0.saturating_sub(t0.0))
            .unwrap_or(0);
        let live_blocked = self
            .blocked_hold_since
            .map(|t0| now.0.saturating_sub(t0.0))
            .unwrap_or(0);
        TaktLineKpi {
            line_path: line_path.to_string(),
            at_tick: now.0,
            takt_cycles: self.takt_cycles,
            andon_stop_ticks: self.andon_stop_ticks.saturating_add(live_andon),
            andon_stop_count: self.andon_stop_count,
            blocked_takt_ticks: self.blocked_takt_ticks.saturating_add(live_blocked),
            traveled_work_ticks: self.traveled_work_ticks,
            traveled_work_entities: self.traveled_work_entities,
            constraint_violations: self.constraint_violations,
            eol_rework_ticks: self.eol_rework_ticks,
        }
    }
}
