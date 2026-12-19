//! Encapsulated capacity-bounded `ResourcePool` with deterministic priority+FIFO waitlist.

use std::collections::BTreeSet;

use des_ir::{BlockId, PoolId, Tick, TransitionPolicy};

/// Distinguishes a flow `Seize` waiter from a breakdown maintenance repair waiter.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum WaiterTarget {
    /// Flow block awaiting seized resource units.
    Seize(BlockId),
    /// Processor failure controller awaiting maintenance units before MTTR starts.
    Maintenance {
        /// Broken processor block ID.
        block: BlockId,
        /// Index into the processor's failure controller list.
        failure_idx: usize,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct PoolWaiter {
    priority: u32,
    seq: u64,
    target: WaiterTarget,
    units: u32,
    enqueued_at: Tick,
}

/// Encapsulated runtime state for a reusable resource pool.
#[derive(Clone, Debug)]
pub struct ResourcePoolRuntime {
    id: PoolId,
    name: String,
    capacity: u32,
    in_use: u32,
    transition_policy: TransitionPolicy,
    waiters: BTreeSet<PoolWaiter>,
    next_seq: u64,
    last_change: Tick,
    busy_unit_ticks: u128,
    capacity_unit_ticks: u128,
    stats_start: Tick,
    contention_count: u64,
    total_seizes: u64,
    total_wait_ticks: u128,
    wait_samples: u64,
}

impl ResourcePoolRuntime {
    /// Creates a new resource pool at tick `0`.
    pub fn new(
        id: PoolId,
        name: impl Into<String>,
        capacity: u32,
        transition_policy: TransitionPolicy,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            capacity,
            in_use: 0,
            transition_policy,
            waiters: BTreeSet::new(),
            next_seq: 0,
            last_change: Tick(0),
            busy_unit_ticks: 0,
            capacity_unit_ticks: 0,
            stats_start: Tick(0),
            contention_count: 0,
            total_seizes: 0,
            total_wait_ticks: 0,
            wait_samples: 0,
        }
    }

    /// Returns the opaque pool identifier.
    pub fn id(&self) -> PoolId {
        self.id
    }

    /// Returns the pool name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the configured unit capacity.
    pub fn capacity(&self) -> u32 {
        self.capacity
    }

    /// Returns the count of currently seized units.
    pub fn in_use(&self) -> u32 {
        self.in_use
    }

    /// Returns available units (saturates at 0 while draining below capacity).
    pub fn available(&self) -> u32 {
        self.capacity.saturating_sub(self.in_use)
    }

    /// Returns the pool's default transition policy.
    pub fn transition_policy(&self) -> TransitionPolicy {
        self.transition_policy
    }

    /// Attempts to immediately acquire `units` at `now`. Returns `false` if unavailable.
    pub fn try_acquire(&mut self, units: u32, now: Tick) -> bool {
        self.flush_to(now);
        if self.available() >= units {
            self.in_use += units;
            self.total_seizes += 1;
            true
        } else {
            self.contention_count += 1;
            false
        }
    }

    /// Enqueues a waiting `Seize` block ordered by `(priority, FIFO)`.
    pub fn enqueue_waiter(&mut self, block: BlockId, units: u32, priority: u32, now: Tick) {
        self.enqueue_target(WaiterTarget::Seize(block), units, priority, now);
    }

    /// Enqueues a waiting maintenance repair request ordered by `(priority, FIFO)`.
    pub fn enqueue_maintenance_waiter(
        &mut self,
        block: BlockId,
        failure_idx: usize,
        units: u32,
        priority: u32,
        now: Tick,
    ) {
        self.enqueue_target(
            WaiterTarget::Maintenance { block, failure_idx },
            units,
            priority,
            now,
        );
    }

    fn enqueue_target(&mut self, target: WaiterTarget, units: u32, priority: u32, now: Tick) {
        self.flush_to(now);
        if self.waiters.iter().any(|w| w.target == target) {
            return;
        }
        let seq = self.next_seq;
        self.next_seq += 1;
        self.waiters.insert(PoolWaiter {
            priority,
            seq,
            target,
            units,
            enqueued_at: now,
        });
    }

    /// Removes `block` from the waitlist if present.
    pub fn cancel_waiter(&mut self, block: BlockId) {
        self.waiters.retain(|w| w.target != WaiterTarget::Seize(block));
    }

    /// Returns `true` if the waitlist has at least one waiting entry.
    pub fn has_waiters(&self) -> bool {
        !self.waiters.is_empty()
    }

    /// Returns the number of waiting entries.
    pub fn waiter_len(&self) -> usize {
        self.waiters.len()
    }

    /// Releases `units` back to the pool and returns woken `Seize` block IDs in priority+FIFO order.
    pub fn release(&mut self, units: u32, now: Tick) -> Vec<BlockId> {
        self.release_typed(units, now)
            .into_iter()
            .filter_map(|t| match t {
                WaiterTarget::Seize(b) => Some(b),
                WaiterTarget::Maintenance { .. } => None,
            })
            .collect()
    }

    /// Releases `units` back to the pool and returns all woken [`WaiterTarget`]s in priority+FIFO order.
    pub fn release_typed(&mut self, units: u32, now: Tick) -> Vec<WaiterTarget> {
        self.flush_to(now);
        self.in_use = self.in_use.saturating_sub(units);
        self.grant_waiters_typed(now)
    }

    /// Updates capacity using `policy`. Under `Preempt`, returns the unit excess to preempt.
    pub fn set_capacity(&mut self, new_capacity: u32, policy: TransitionPolicy, now: Tick) -> u32 {
        self.flush_to(now);
        self.capacity = new_capacity;
        self.transition_policy = policy;
        match policy {
            TransitionPolicy::Drain => 0,
            TransitionPolicy::Preempt => self.in_use.saturating_sub(new_capacity),
        }
    }

    /// Grants eligible `Seize` waiters in priority+FIFO order.
    pub fn grant_waiters(&mut self, now: Tick) -> Vec<BlockId> {
        self.grant_waiters_typed(now)
            .into_iter()
            .filter_map(|t| match t {
                WaiterTarget::Seize(b) => Some(b),
                WaiterTarget::Maintenance { .. } => None,
            })
            .collect()
    }

    /// Grants eligible waiters (both `Seize` and `Maintenance`) without exceeding capacity.
    pub fn grant_waiters_typed(&mut self, now: Tick) -> Vec<WaiterTarget> {
        let mut woken = Vec::new();
        loop {
            let next = self
                .waiters
                .iter()
                .find(|w| w.units <= self.available())
                .cloned();
            match next {
                Some(w) => {
                    self.waiters.remove(&w);
                    self.in_use += w.units;
                    self.total_seizes += 1;
                    let wait = now.0.saturating_sub(w.enqueued_at.0) as u128;
                    self.total_wait_ticks += wait;
                    self.wait_samples += 1;
                    woken.push(w.target);
                }
                None => break,
            }
        }
        woken
    }

    /// Returns read-only virtual-flushed pool stats at `now` without mutating state.
    pub fn stats_snapshot(&self, now: Tick) -> (u128, u128, u64, u64, u128, u64, u64) {
        let dt = now.0.saturating_sub(self.last_change.0) as u128;
        let busy = self.busy_unit_ticks + dt * (self.in_use as u128);
        let cap = self.capacity_unit_ticks + dt * (self.capacity as u128);
        let elapsed = now.0.saturating_sub(self.stats_start.0);
        (
            busy,
            cap,
            self.total_seizes,
            self.contention_count,
            self.total_wait_ticks,
            self.wait_samples,
            elapsed,
        )
    }

    /// Resets accumulated statistics at `now` without altering active holders or waiters.
    pub fn reset_stats(&mut self, now: Tick) {
        self.last_change = now;
        self.stats_start = now;
        self.busy_unit_ticks = 0;
        self.capacity_unit_ticks = 0;
        self.contention_count = 0;
        self.total_seizes = 0;
        self.total_wait_ticks = 0;
        self.wait_samples = 0;
    }

    fn flush_to(&mut self, now: Tick) {
        let dt = now.0.saturating_sub(self.last_change.0) as u128;
        if dt > 0 {
            self.busy_unit_ticks += dt * (self.in_use as u128);
            self.capacity_unit_ticks += dt * (self.capacity as u128);
            self.last_change = now;
        }
    }
}
