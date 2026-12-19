//! Encapsulated per-block statistics with exact-at-any-tick virtual flush on read.

use des_ir::{BlockStateKind, Tick};

/// Read-only point-in-time snapshot of a block's raw statistics at an arbitrary tick.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockStatsSnapshot {
    /// Tick at which this virtual snapshot was computed.
    pub at_tick: Tick,
    /// Elapsed ticks since stats start or last warm-up reset.
    pub elapsed_ticks: u64,
    /// Current operational state.
    pub current_state: BlockStateKind,
    /// Ticks accumulated in `Idle`.
    pub idle_ticks: u64,
    /// Ticks accumulated in `Busy`.
    pub busy_ticks: u64,
    /// Ticks accumulated in `Blocked`.
    pub blocked_ticks: u64,
    /// Ticks accumulated in `Starved`.
    pub starved_ticks: u64,
    /// Ticks accumulated in `Down`.
    pub down_ticks: u64,
    /// Ticks accumulated in `OffShift`.
    pub off_shift_ticks: u64,
    /// Ticks accumulated in `Disabled`.
    pub disabled_ticks: u64,
    /// Total entity entries.
    pub entries: u64,
    /// Total entity exits (normal path).
    pub exits: u64,
    /// Total aborted processing attempts.
    pub aborted: u64,
    /// Total exception outputs raised.
    pub exceptions: u64,
    /// Current occupancy at query tick.
    pub current_occupancy: u32,
    /// Maximum occupancy observed since start/reset.
    pub max_occupancy: u32,
    /// Time-weighted occupancy sum (`entity-ticks`).
    pub occupancy_time_sum: u128,
    /// Raw sojourn-time samples recorded on exit.
    pub sojourn_samples: Vec<u64>,
}

/// Private per-block stats updated solely on state transitions (zero polling).
#[derive(Clone, Debug)]
pub struct BlockStats {
    stats_start: Tick,
    last_state_change: Tick,
    current_state: BlockStateKind,
    idle_ticks: u64,
    busy_ticks: u64,
    blocked_ticks: u64,
    starved_ticks: u64,
    down_ticks: u64,
    off_shift_ticks: u64,
    disabled_ticks: u64,
    entries: u64,
    exits: u64,
    aborted: u64,
    exceptions: u64,
    current_occupancy: u32,
    max_occupancy: u32,
    last_occ_change: Tick,
    occupancy_time_sum: u128,
    sojourn_samples: Vec<u64>,
}

impl BlockStats {
    /// Creates fresh stats initialized at `Tick(0)` in `initial_state`.
    pub fn new(initial_state: BlockStateKind) -> Self {
        Self {
            stats_start: Tick(0),
            last_state_change: Tick(0),
            current_state: initial_state,
            idle_ticks: 0,
            busy_ticks: 0,
            blocked_ticks: 0,
            starved_ticks: 0,
            down_ticks: 0,
            off_shift_ticks: 0,
            disabled_ticks: 0,
            entries: 0,
            exits: 0,
            aborted: 0,
            exceptions: 0,
            current_occupancy: 0,
            max_occupancy: 0,
            last_occ_change: Tick(0),
            occupancy_time_sum: 0,
            sojourn_samples: Vec::new(),
        }
    }

    /// Returns the current operational state.
    pub fn current_state(&self) -> BlockStateKind {
        self.current_state
    }

    /// Transitions operational state at `now`, flushing elapsed time into the previous bucket.
    pub fn transition_state(&mut self, next: BlockStateKind, now: Tick) {
        if next == self.current_state {
            return;
        }
        let dt = now.0.saturating_sub(self.last_state_change.0);
        self.add_state_ticks(self.current_state, dt);
        self.current_state = next;
        self.last_state_change = now;
    }

    pub(crate) fn occupancy(&self) -> u32 {
        self.current_occupancy
    }

    /// Updates current occupancy at `now`, flushing the time-weighted integral.
    pub fn set_occupancy(&mut self, occ: u32, now: Tick) {
        let dt = now.0.saturating_sub(self.last_occ_change.0) as u128;
        self.occupancy_time_sum += dt * (self.current_occupancy as u128);
        self.last_occ_change = now;
        self.current_occupancy = occ;
        if occ > self.max_occupancy {
            self.max_occupancy = occ;
        }
    }

    /// Increments the entry counter.
    pub fn record_entry(&mut self) {
        self.entries += 1;
    }

    /// Increments the exit counter and records sojourn time ticks.
    pub fn record_exit(&mut self, sojourn_ticks: u64) {
        self.exits += 1;
        self.sojourn_samples.push(sojourn_ticks);
    }

    /// Increments the aborted-work counter.
    pub fn record_abort(&mut self) {
        self.aborted += 1;
    }

    /// Increments the exception counter.
    pub fn record_exception(&mut self) {
        self.exceptions += 1;
    }

    /// Computes an exact read-only snapshot at `now` via virtual flush (zero state mutation).
    pub fn snapshot(&self, now: Tick) -> BlockStatsSnapshot {
        let mut snap = BlockStatsSnapshot {
            at_tick: now,
            elapsed_ticks: now.0.saturating_sub(self.stats_start.0),
            current_state: self.current_state,
            idle_ticks: self.idle_ticks,
            busy_ticks: self.busy_ticks,
            blocked_ticks: self.blocked_ticks,
            starved_ticks: self.starved_ticks,
            down_ticks: self.down_ticks,
            off_shift_ticks: self.off_shift_ticks,
            disabled_ticks: self.disabled_ticks,
            entries: self.entries,
            exits: self.exits,
            aborted: self.aborted,
            exceptions: self.exceptions,
            current_occupancy: self.current_occupancy,
            max_occupancy: self.max_occupancy,
            occupancy_time_sum: self.occupancy_time_sum
                + (now.0.saturating_sub(self.last_occ_change.0) as u128)
                    * (self.current_occupancy as u128),
            sojourn_samples: self.sojourn_samples.clone(),
        };
        let dt = now.0.saturating_sub(self.last_state_change.0);
        match self.current_state {
            BlockStateKind::Idle => snap.idle_ticks += dt,
            BlockStateKind::Busy => snap.busy_ticks += dt,
            BlockStateKind::Blocked => snap.blocked_ticks += dt,
            BlockStateKind::Starved => snap.starved_ticks += dt,
            BlockStateKind::Down => snap.down_ticks += dt,
            BlockStateKind::OffShift => snap.off_shift_ticks += dt,
            BlockStateKind::Disabled => snap.disabled_ticks += dt,
        }
        snap
    }

    /// Resets accumulated counters at warm-up tick `now` without changing active state or occupancy.
    pub fn reset(&mut self, now: Tick) {
        self.stats_start = now;
        self.last_state_change = now;
        self.last_occ_change = now;
        self.idle_ticks = 0;
        self.busy_ticks = 0;
        self.blocked_ticks = 0;
        self.starved_ticks = 0;
        self.down_ticks = 0;
        self.off_shift_ticks = 0;
        self.disabled_ticks = 0;
        self.entries = 0;
        self.exits = 0;
        self.aborted = 0;
        self.exceptions = 0;
        self.max_occupancy = self.current_occupancy;
        self.occupancy_time_sum = 0;
        self.sojourn_samples.clear();
    }

    fn add_state_ticks(&mut self, state: BlockStateKind, dt: u64) {
        match state {
            BlockStateKind::Idle => self.idle_ticks += dt,
            BlockStateKind::Busy => self.busy_ticks += dt,
            BlockStateKind::Blocked => self.blocked_ticks += dt,
            BlockStateKind::Starved => self.starved_ticks += dt,
            BlockStateKind::Down => self.down_ticks += dt,
            BlockStateKind::OffShift => self.off_shift_ticks += dt,
            BlockStateKind::Disabled => self.disabled_ticks += dt,
        }
    }
}
