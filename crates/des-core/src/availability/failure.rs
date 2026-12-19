//! Composable breakdown and repair controller supporting calendar, busy-time, and cycle triggers.

use des_ir::{FailureModelSpec, FailureTrigger, PoolId, Tick};

use crate::fel::EventSeq;

/// Encapsulated runtime state for a single [`FailureModelSpec`] attached to a block or pool.
#[derive(Clone, Debug)]
pub struct FailureRuntime {
    spec: FailureModelSpec,
    maintenance_pool: Option<PoolId>,
    down: bool,
    awaiting_maintenance: bool,
    held_maintenance: bool,
    busy_remaining: Option<u64>,
    busy_started_at: Option<Tick>,
    busy_event: Option<EventSeq>,
    cal_event: Option<EventSeq>,
    repair_event: Option<EventSeq>,
    cycles_remaining: Option<u64>,
}

impl FailureRuntime {
    /// Creates a new failure controller with no armed timers yet.
    pub fn new(spec: FailureModelSpec, maintenance_pool: Option<PoolId>) -> Self {
        Self {
            spec,
            maintenance_pool,
            down: false,
            awaiting_maintenance: false,
            held_maintenance: false,
            busy_remaining: None,
            busy_started_at: None,
            busy_event: None,
            cal_event: None,
            repair_event: None,
            cycles_remaining: None,
        }
    }

    /// Returns the failure model specification.
    pub fn spec(&self) -> &FailureModelSpec {
        &self.spec
    }

    /// Returns the resolved maintenance pool ID, if configured.
    pub fn maintenance_pool(&self) -> Option<PoolId> {
        self.maintenance_pool
    }

    /// Returns `true` if this failure controller currently holds the owner `Down`.
    pub fn is_down(&self) -> bool {
        self.down
    }

    /// Returns `true` if waiting for a maintenance resource unit before MTTR starts.
    pub fn is_awaiting_maintenance(&self) -> bool {
        self.awaiting_maintenance
    }

    /// Returns `true` if a maintenance resource unit is currently held for repair.
    pub fn holds_maintenance(&self) -> bool {
        self.held_maintenance
    }

    /// Returns the trigger kind reference.
    pub fn trigger(&self) -> &FailureTrigger {
        &self.spec.trigger
    }

    /// Initializes the countdown for a `BusyTime` failure if unset.
    pub fn set_busy_remaining_if_none(&mut self, ticks: u64) {
        if self.busy_remaining.is_none() {
            self.busy_remaining = Some(ticks);
        }
    }

    /// Returns remaining busy ticks until failure, if armed.
    pub fn busy_remaining(&self) -> Option<u64> {
        self.busy_remaining
    }

    /// Marks the busy timer as actively counting down from `now`.
    pub fn mark_busy_armed(&mut self, now: Tick, seq: EventSeq) {
        self.busy_started_at = Some(now);
        self.busy_event = Some(seq);
    }

    /// Pauses the busy countdown at `now`, returning any FEL event handle to cancel.
    pub fn pause_busy(&mut self, now: Tick) -> Option<EventSeq> {
        let seq = self.busy_event.take();
        if let Some(started) = self.busy_started_at.take() {
            let elapsed = now.0.saturating_sub(started.0);
            if let Some(rem) = self.busy_remaining.as_mut() {
                *rem = rem.saturating_sub(elapsed);
            }
        }
        seq
    }

    /// Clears the busy countdown after the failure fires.
    pub fn clear_busy_fired(&mut self) {
        self.busy_event = None;
        self.busy_started_at = None;
        self.busy_remaining = None;
    }

    /// Records the calendar-time failure FEL handle.
    pub fn set_cal_event(&mut self, seq: EventSeq) {
        self.cal_event = Some(seq);
    }

    /// Takes the calendar-time failure FEL handle, if any.
    pub fn take_cal_event(&mut self) -> Option<EventSeq> {
        self.cal_event.take()
    }

    /// Initializes remaining cycles for a `CycleCount` trigger if unset.
    pub fn set_cycles_remaining_if_none(&mut self, cycles: u64) {
        if self.cycles_remaining.is_none() {
            self.cycles_remaining = Some(cycles.max(1));
        }
    }

    /// Records one completed cycle; returns `true` when the failure threshold is reached.
    pub fn record_cycle(&mut self) -> bool {
        if let Some(rem) = self.cycles_remaining.as_mut() {
            *rem = rem.saturating_sub(1);
            if *rem == 0 {
                self.cycles_remaining = None;
                return true;
            }
        }
        false
    }

    /// Marks the failure active and awaiting maintenance (or ready to repair immediately).
    pub fn enter_down(&mut self, awaiting_maint: bool, held_maint: bool) {
        self.down = true;
        self.awaiting_maintenance = awaiting_maint;
        self.held_maintenance = held_maint;
    }

    /// Transitions from awaiting maintenance to actively repairing.
    pub fn start_repair(&mut self, seq: EventSeq, held_maint: bool) {
        self.awaiting_maintenance = false;
        self.held_maintenance = held_maint;
        self.repair_event = Some(seq);
    }

    /// Completes repair and resets failure state.
    pub fn recover(&mut self) -> bool {
        let had_maint = self.held_maintenance;
        self.down = false;
        self.awaiting_maintenance = false;
        self.held_maintenance = false;
        self.repair_event = None;
        had_maint
    }
}
